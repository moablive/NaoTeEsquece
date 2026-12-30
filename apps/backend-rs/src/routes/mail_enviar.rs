//! `GET /api/mail/contacts` e `POST /api/mail/send`: a lista de contatos e o envio pela caixa da pessoa.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::mail::{queue_sync, require_key};
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::mail::contacts::{self, Contact};
use crate::mail::imap::{self, Target};
use crate::mail::smtp::{self, Carta, SmtpError};
use crate::mail::crypto;
use crate::state::AppState;
use crate::util::ValidJson;

const MAX_DESTINOS: usize = 50;
const MAX_TEXTO: usize = 100_000;

pub(super) async fn list_contacts(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<Contact>>> {
    Ok(Json(contacts::listar(&st.db, &user.owner_id()).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SendMail {
    account_id: String,
    #[serde(default)]
    to: Vec<String>,
    #[serde(default)]
    cc: Vec<String>,
    #[serde(default)]
    bcc: Vec<String>,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    text: String,
}

fn limpar(lista: Vec<String>) -> ApiResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for e in lista {
        let e = e.trim().to_lowercase();
        if !contacts::valido(&e) {
            return Err(ApiError::bad_request(&format!("Confira o endereço: {}", e.chars().take(80).collect::<String>())));
        }
        if !out.contains(&e) {
            out.push(e);
        }
    }
    Ok(out)
}

fn erro_de_envio(e: SmtpError) -> ApiError {
    let (codigo, texto) = match e {
        SmtpError::Login => ("mail_login_failed", "O servidor recusou a senha da caixa para enviar. Confira a senha (no Gmail, a senha de app) em Ajustes.".to_string()),
        SmtpError::Recusado(m) => ("mail_send_refused", format!("O servidor não aceitou o e-mail: {}", m.chars().take(300).collect::<String>())),
        SmtpError::Conexao(m) => ("mail_connect_failed", format!("Não consegui conectar ao servidor de envio: {m}")),
        SmtpError::Incerto(_) => ("mail_send_unknown", "A conexão caiu durante o envio. Confira na pasta Enviados antes de tentar de novo.".to_string()),
    };
    ApiError::with_message(StatusCode::BAD_GATEWAY, codigo, &texto)
}

pub(super) async fn send_mail(State(st): State<AppState>, user: AuthUser, ValidJson(b): ValidJson<SendMail>) -> ApiResult<Json<Value>> {
    let key = require_key(&st)?;
    let (para, cc, cco) = (limpar(b.to)?, limpar(b.cc)?, limpar(b.bcc)?);
    let total = para.len() + cc.len() + cco.len();
    if total == 0 {
        return Err(ApiError::bad_request("Diga para quem vai o e-mail."));
    }
    if total > MAX_DESTINOS {
        return Err(ApiError::bad_request(&format!("Cada e-mail vai para até {MAX_DESTINOS} endereços.")));
    }
    if b.subject.chars().count() > 300 || b.text.chars().count() > MAX_TEXTO {
        return Err(ApiError::bad_request("O assunto ou o texto passou do tamanho permitido."));
    }
    let row: Option<(String, String, i32, String, String, bool)> =
        sqlx::query_as("SELECT email, imap_host, imap_port, imap_user, secret_enc, enabled FROM mail_accounts WHERE id = $1 AND user_id = $2")
            .bind(&b.account_id)
            .bind(user.owner_id())
            .fetch_optional(&st.db)
            .await?;
    let (email, imap_host, imap_port, imap_user, secret, enabled) = row.ok_or_else(ApiError::not_found)?;
    if !enabled {
        return Err(ApiError::with_message(StatusCode::CONFLICT, "mail_account_paused", "Essa caixa está desligada em Ajustes."));
    }
    let password = crypto::decrypt(key, &secret).map_err(|_| ApiError::internal("não consegui abrir a senha da conta"))?;
    let leitura = Target {
        host: imap_host.clone(),
        port: u16::try_from(imap_port).unwrap_or(993),
        user: imap_user,
        password,
        test_plain: st.config.mail_test_plain_imap,
    };
    let msg = smtp::montar(&Carta { de: email, para, cc, cco, assunto: b.subject, texto: b.text }).map_err(|m| ApiError::bad_request(&m))?;

    // Em tarefa própria: se a pessoa fechar a tela no meio, o envio e a cópia terminam do mesmo jeito.
    let id = b.account_id;
    let copia = tokio::spawn(async move {
        let bruto = msg.formatted();
        let envio = Target { host: smtp::servidor(&imap_host), ..leitura.clone() };
        smtp::enviar(&envio, msg).await?;
        let copia = smtp::guarda_copia_sozinho(&imap_host) || guardar_copia(&st, &id, &leitura, &bruto).await;
        queue_sync(&st, &id);
        Ok::<bool, SmtpError>(copia)
    })
    .await
    .map_err(|e| ApiError::internal(&e.to_string()))?
    .map_err(erro_de_envio)?;
    Ok(Json(json!({ "ok": true, "copied": copia })))
}

/// Põe a mensagem na pasta Enviados da caixa. O e-mail já saiu: falhar aqui só vira aviso.
async fn guardar_copia(st: &AppState, account_id: &str, t: &Target, bruto: &[u8]) -> bool {
    let pasta: Option<String> = sqlx::query_scalar("SELECT folder FROM mail_folders WHERE account_id = $1 AND role = 'sent' LIMIT 1")
        .bind(account_id)
        .fetch_optional(&st.db)
        .await
        .unwrap_or(None);
    let Some(pasta) = pasta else { return false };
    match imap::append(t, &pasta, bruto).await {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(account = account_id, erro = %e, "e-mail enviado, mas a cópia não ficou em Enviados");
            false
        }
    }
}
