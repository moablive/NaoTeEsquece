//! Rotas `/api/mail/*` (sessão do LoginHUB) e `/api/bot/mail/*` (chave de serviço do bot).

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgPool, Postgres, QueryBuilder};

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::mail::imap::{self, ImapError, Target};
use crate::mail::{crypto, triage, worker};
use crate::mail_models::*;
use crate::models::Task;
use crate::state::AppState;
use crate::util::{new_id, parse_date, ValidJson};

const MAX_ACCOUNTS: i64 = 10;
const MAX_RULES: i64 = 500;
/// Marca de quem lançou, visível na lista do app (irmã do `PREFIXO_AGENTE` do financeiro).
const PREFIXO_EMAIL: &str = "[E-mail] ";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/accounts", get(list_accounts).post(create_account))
        .route("/accounts/order", put(reorder_accounts))
        .route("/accounts/{id}/settings", get(get_settings).patch(update_settings))
        .route(
            "/accounts/{id}",
            patch(update_account).delete(delete_account),
        )
        .route("/accounts/{id}/sync", post(sync_now))
        .route("/folders", get(list_folders).patch(update_folder))
        .route("/messages", get(list_messages))
        .route("/messages/{id}", get(get_message).delete(delete_message))
        .route("/messages/{id}/move", post(move_message))
        .route("/messages/{id}/triage", post(retriage))
        .route("/messages/{id}/read", post(set_read))
        .route("/contacts", get(super::mail_enviar::list_contacts))
        .route("/send", post(super::mail_enviar::send_mail))
        .route("/suggestions", get(list_suggestions))
        .route("/suggestions/{id}/approve", post(approve))
        .route("/suggestions/{id}/dismiss", post(dismiss))
        .route("/money-suggestions", get(list_money))
        .route("/money-suggestions/{id}/approve", post(approve_money))
        .route("/money-suggestions/{id}/dismiss", post(dismiss_money))
        .route("/money-suggestions/{id}/account", post(set_money_account))
        .route("/rules", get(list_rules).post(create_rule))
        .route("/rules/{id}", delete(delete_rule))
}

/// Rotas do bot, montadas sob `/api/bot`.
pub fn bot_router() -> Router<AppState> {
    Router::new()
        .route("/mail/suggestions", get(bot_list))
        .route("/mail/suggestions/{id}/approve", post(bot_approve))
        .route("/mail/suggestions/{id}/dismiss", post(bot_dismiss))
        .route("/mail/money-suggestions", get(bot_money_list))
        .route(
            "/mail/money-suggestions/{id}/approve",
            post(bot_money_approve),
        )
        .route(
            "/mail/money-suggestions/{id}/dismiss",
            post(bot_money_dismiss),
        )
        // Escolha da conta depois de lançar (botões do aviso no Telegram).
        .route(
            "/mail/money-suggestions/{id}/account",
            post(bot_money_account),
        )
}

fn mail_disabled() -> ApiError {
    ApiError::with_message(
        StatusCode::SERVICE_UNAVAILABLE,
        "mail_disabled",
        "módulo de e-mail desligado neste servidor",
    )
}

pub(super) fn require_key(st: &AppState) -> ApiResult<&[u8; 32]> {
    st.config.mail_secret_key.as_ref().ok_or_else(mail_disabled)
}

// ---------- contas ----------

async fn list_accounts(
    State(st): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<MailAccount>>> {
    let rows = sqlx::query_as::<_, MailAccount>(&format!(
        "SELECT {ACCOUNT_COLS} FROM mail_accounts WHERE user_id = $1 ORDER BY position, created_at"
    ))
    .bind(user.owner_id())
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}

fn valid_host(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 253
        && h.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && h.contains('.')
}

fn valid_email(e: &str) -> bool {
    e.len() <= 254
        && e.matches('@').count() == 1
        && !e.starts_with('@')
        && !e.ends_with('@')
        && !e.chars().any(char::is_whitespace)
}

fn login_error(e: ImapError) -> ApiError {
    match e {
        ImapError::Login(_) => ApiError::with_message(
            StatusCode::BAD_REQUEST,
            "mail_login_failed",
            "O servidor recusou o login. No Gmail use uma senha de app (exige verificação em duas etapas) e confira se o IMAP está ativo.",
        ),
        ImapError::Network(m) => ApiError::with_message(StatusCode::BAD_REQUEST, "mail_connect_failed", &format!("Não consegui conectar: {m}")),
    }
}

async fn create_account(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(b): ValidJson<CreateAccount>,
) -> ApiResult<(StatusCode, Json<MailAccount>)> {
    let key = require_key(&st)?;
    let owner = user.owner_id();
    let label = b.label.trim().to_string();
    let email = b.email.trim().to_lowercase();
    if label.is_empty() || label.chars().count() > 60 {
        return Err(ApiError::bad_request("label deve ter de 1 a 60 caracteres"));
    }
    if !valid_email(&email) {
        return Err(ApiError::bad_request("e-mail inválido"));
    }
    if b.password.is_empty() || b.password.len() > 200 {
        return Err(ApiError::bad_request("senha inválida"));
    }
    let (host, port, imap_user) = match b.provider.as_str() {
        "gmail" => ("imap.gmail.com".to_string(), 993, email.clone()),
        "imap" => {
            let host = b.imap_host.as_deref().unwrap_or("").trim().to_lowercase();
            if !valid_host(&host) {
                return Err(ApiError::bad_request("imapHost inválido"));
            }
            let port = b.imap_port.unwrap_or(993);
            if !(1..=65535).contains(&port) {
                return Err(ApiError::bad_request("imapPort inválido"));
            }
            let iu = b
                .imap_user
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&email)
                .to_string();
            (host, port, iu)
        }
        _ => return Err(ApiError::bad_request("provider deve ser gmail ou imap")),
    };
    let sync_days = b.sync_days.unwrap_or(30).clamp(1, 365);

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_accounts WHERE user_id = $1")
        .bind(&owner)
        .fetch_one(&st.db)
        .await?;
    if count >= MAX_ACCOUNTS {
        return Err(ApiError::bad_request("limite de contas atingido"));
    }

    let target = Target {
        host: host.clone(),
        port: u16::try_from(port).unwrap_or(993),
        user: imap_user.clone(),
        password: b.password.clone(),
        test_plain: st.config.mail_test_plain_imap,
    };
    imap::test_login(&target).await.map_err(login_error)?;

    let secret = crypto::encrypt(key, &b.password).map_err(ApiError::internal)?;
    let row = sqlx::query_as::<_, MailAccount>(&format!(
        "INSERT INTO mail_accounts (id, user_id, label, email, provider, imap_host, imap_port, imap_user, secret_enc, sync_days, position)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,
                 (SELECT COALESCE(MAX(position), 0) + 1 FROM mail_accounts WHERE user_id = $2)) RETURNING {ACCOUNT_COLS}"
    ))
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&owner)
    .bind(&label)
    .bind(&email)
    .bind(&b.provider)
    .bind(&host)
    .bind(port)
    .bind(&imap_user)
    .bind(&secret)
    .bind(sync_days)
    .fetch_one(&st.db)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(d) if d.code().as_deref() == Some("23505") => {
            ApiError::with_message(StatusCode::CONFLICT, "account_exists", "essa caixa já está conectada")
        }
        _ => ApiError::from(e),
    })?;

    queue_sync(&st, &row.id);
    Ok((StatusCode::CREATED, Json(row)))
}

pub(super) fn queue_sync(st: &AppState, account_id: &str) {
    let (st, id) = (st.clone(), account_id.to_string());
    tokio::spawn(async move {
        worker::sync_account(&st, &id).await;
        while worker::triage_pending(&st).await > 0 {}
    });
}

async fn owned_account(db: &PgPool, owner: &str, id: &str) -> ApiResult<MailAccount> {
    sqlx::query_as::<_, MailAccount>(&format!(
        "SELECT {ACCOUNT_COLS} FROM mail_accounts WHERE id = $1 AND user_id = $2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(db)
    .await?
    .ok_or_else(ApiError::not_found)
}

async fn update_account(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    ValidJson(b): ValidJson<UpdateAccount>,
) -> ApiResult<Json<MailAccount>> {
    let owner = user.owner_id();
    let acc = owned_account(&st.db, &owner, &id).await?;
    if let Some(l) = &b.label {
        if l.trim().is_empty() || l.chars().count() > 60 {
            return Err(ApiError::bad_request("label deve ter de 1 a 60 caracteres"));
        }
    }
    let secret = match b.password.as_deref().filter(|p| !p.is_empty()) {
        None => None,
        Some(p) => {
            if p.len() > 200 {
                return Err(ApiError::bad_request("senha inválida"));
            }
            let key = require_key(&st)?;
            let target = Target {
                host: acc.imap_host.clone(),
                port: u16::try_from(acc.imap_port).unwrap_or(993),
                user: acc.imap_user.clone(),
                password: p.to_string(),
                test_plain: st.config.mail_test_plain_imap,
            };
            imap::test_login(&target).await.map_err(login_error)?;
            Some(crypto::encrypt(key, p).map_err(ApiError::internal)?)
        }
    };
    let row = sqlx::query_as::<_, MailAccount>(&format!(
        "UPDATE mail_accounts SET label = COALESCE($3, label), enabled = COALESCE($4, enabled),
                sync_days = COALESCE($5, sync_days), secret_enc = COALESCE($6, secret_enc),
                status = CASE WHEN $6 IS NOT NULL THEN 'pending' ELSE status END
          WHERE id = $1 AND user_id = $2 RETURNING {ACCOUNT_COLS}"
    ))
    .bind(&id)
    .bind(&owner)
    .bind(b.label.as_deref().map(str::trim))
    .bind(b.enabled)
    .bind(b.sync_days.map(|d| d.clamp(1, 365)))
    .bind(secret)
    .fetch_one(&st.db)
    .await?;
    // Religou, trocou a senha ou mudou a janela: sincroniza já, sem esperar o próximo ciclo.
    if row.enabled && (b.enabled == Some(true) || b.password.is_some() || b.sync_days.is_some()) {
        queue_sync(&st, &row.id);
    }
    Ok(Json(row))
}

async fn delete_account(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let res = sqlx::query("DELETE FROM mail_accounts WHERE id = $1 AND user_id = $2")
        .bind(&id)
        .bind(user.owner_id())
        .execute(&st.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    // Propostas e mensagens saem junto (ON DELETE CASCADE); tarefas já criadas ficam.
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
struct ReorderAccounts {
    ids: Vec<String>,
}

/// Grava a ordem das caixas: `ids` é a lista completa, na ordem desejada.
async fn reorder_accounts(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(b): ValidJson<ReorderAccounts>,
) -> ApiResult<StatusCode> {
    let owner = user.owner_id();
    let mut tx = st.db.begin().await?;
    let atuais: Vec<String> = sqlx::query_scalar("SELECT id FROM mail_accounts WHERE user_id = $1")
        .bind(&owner)
        .fetch_all(&mut *tx)
        .await?;
    let mut pedidos = b.ids.clone();
    pedidos.sort();
    pedidos.dedup();
    let mut esperados = atuais;
    esperados.sort();
    if pedidos != esperados || pedidos.len() != b.ids.len() {
        return Err(ApiError::bad_request("ids deve listar todas as caixas, sem repetir"));
    }
    for (i, id) in b.ids.iter().enumerate() {
        sqlx::query("UPDATE mail_accounts SET position = $1 WHERE id = $2 AND user_id = $3")
            .bind(i as i32 + 1)
            .bind(id)
            .bind(&owner)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn sync_now(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require_key(&st)?;
    owned_account(&st.db, &user.owner_id(), &id).await?;
    queue_sync(&st, &id);
    Ok((StatusCode::ACCEPTED, Json(json!({ "queued": true }))))
}

// ---------- pastas ----------

async fn list_folders(
    State(st): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<MailFolder>>> {
    let mut rows = sqlx::query_as::<_, MailFolder>(
        "SELECT f.account_id, f.folder, f.role, f.enabled,
                    COUNT(m.id) AS total, COUNT(m.id) FILTER (WHERE NOT m.is_read) AS unread
               FROM mail_folders f
               JOIN mail_accounts a ON a.id = f.account_id AND a.user_id = $1
               LEFT JOIN mail_messages m ON m.account_id = f.account_id AND m.folder = f.folder
              GROUP BY f.account_id, f.folder, f.role, f.enabled
              ORDER BY f.account_id, (f.role = 'inbox') DESC, (f.role = 'sent') DESC, f.folder",
    )
    .bind(user.owner_id())
    .fetch_all(&st.db)
    .await?;
    for f in &mut rows {
        f.label = crate::mail::imap::decode_utf7(&f.folder);
    }
    Ok(Json(rows))
}

/// Liga ou desliga a sincronização de uma pasta. A Caixa de entrada não desliga.
async fn update_folder(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(b): ValidJson<UpdateFolder>,
) -> ApiResult<Json<Value>> {
    require_key(&st)?;
    owned_account(&st.db, &user.owner_id(), &b.account_id).await?;
    let res = sqlx::query("UPDATE mail_folders SET enabled = $3 WHERE account_id = $1 AND folder = $2 AND role <> 'inbox'")
        .bind(&b.account_id)
        .bind(&b.folder)
        .bind(b.enabled)
        .execute(&st.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    if b.enabled {
        queue_sync(&st, &b.account_id);
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------- mensagens ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessagesQuery {
    account_id: Option<String>,
    folder: Option<String>,
    category: Option<String>,
    unread: Option<bool>,
    q: Option<String>,
    limit: Option<i64>,
    before: Option<String>,
}

const SUMMARY_SELECT: &str = "SELECT m.id, m.account_id, a.label AS account_label, m.from_name, m.from_email, m.subject, m.snippet,
        m.received_at, m.is_read, m.category, s.id AS suggestion_id, m.folder
   FROM mail_messages m
   JOIN mail_accounts a ON a.id = m.account_id
   LEFT JOIN mail_suggestions s ON s.message_id = m.id";

fn like_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

async fn list_messages(
    State(st): State<AppState>,
    user: AuthUser,
    Query(q): Query<MessagesQuery>,
) -> ApiResult<Json<Vec<MailMessageSummary>>> {
    let mut qb = QueryBuilder::<Postgres>::new(SUMMARY_SELECT);
    qb.push(" WHERE m.user_id = ").push_bind(user.owner_id());
    if let Some(a) = q.account_id.filter(|s| !s.is_empty()) {
        qb.push(" AND m.account_id = ").push_bind(a);
    }
    if let Some(f) = q.folder.filter(|s| !s.is_empty()) {
        qb.push(" AND m.folder = ").push_bind(f);
    }
    if let Some(c) = q.category.filter(|s| !s.is_empty()) {
        qb.push(" AND m.category = ").push_bind(c);
    }
    if q.unread == Some(true) {
        qb.push(" AND NOT m.is_read");
    }
    if let Some(text) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!(
            "%{}%",
            like_escape(&text.chars().take(100).collect::<String>())
        );
        qb.push(" AND (m.subject ILIKE ").push_bind(pat.clone());
        qb.push(" OR m.from_email ILIKE ").push_bind(pat.clone());
        qb.push(" OR m.from_name ILIKE ").push_bind(pat.clone());
        qb.push(" OR m.snippet ILIKE ").push_bind(pat).push(")");
    }
    if let Some(b) = q.before.as_deref().filter(|s| !s.is_empty()) {
        let dt = parse_date(b).ok_or_else(|| ApiError::bad_request("before inválido"))?;
        qb.push(" AND m.received_at < ").push_bind(dt);
    }
    qb.push(" ORDER BY m.received_at DESC LIMIT ")
        .push_bind(q.limit.unwrap_or(50).clamp(1, 200));
    Ok(Json(
        qb.build_query_as::<MailMessageSummary>()
            .fetch_all(&st.db)
            .await?,
    ))
}

/// Mensagem guardada antes de existir o HTML: busca no servidor IMAP uma vez e guarda. Falha de rede deixa como está (tenta
/// de novo na próxima abertura); mensagem que sumiu do servidor ou sem corpo vira "" (só texto).
async fn fetch_missing_html(st: &AppState, id: &str) -> Option<String> {
    let raw = fetch_raw(st, id).await?;
    let html = raw.and_then(|r| crate::mail::parse::parse(&r)).map(|p| p.body_html).unwrap_or_default();
    let _ = sqlx::query("UPDATE mail_messages SET body_html = $2 WHERE id = $1").bind(id).bind(&html).execute(&st.db).await;
    Some(html)
}

/// Mensagem guardada antes de existir o link de cancelar inscrição: lê o cabeçalho no servidor IMAP uma vez e guarda.
/// Falha de rede deixa para a próxima abertura; mensagem que sumiu do servidor fica sem link.
async fn fetch_missing_unsubscribe(st: &AppState, id: &str) -> Option<String> {
    let raw = fetch_raw(st, id).await?;
    let url = raw.and_then(|r| crate::mail::parse::parse(&r)).and_then(|p| p.unsubscribe_url);
    let _ = sqlx::query("UPDATE mail_messages SET unsubscribe_url = $2, unsubscribe_checked = true WHERE id = $1")
        .bind(id)
        .bind(&url)
        .execute(&st.db)
        .await;
    url
}

/// Baixa a mensagem original do servidor IMAP. Fora `None` = não deu para falar com o servidor (tenta depois);
/// `Some(None)` = a mensagem não está mais lá.
async fn fetch_raw(st: &AppState, id: &str) -> Option<Option<Vec<u8>>> {
    let key = st.config.mail_secret_key.as_ref()?;
    let row: (String, i64, i64, String, i32, String, String) = sqlx::query_as(
        "SELECT m.folder, m.uidvalidity, m.uid, a.imap_host, a.imap_port, a.imap_user, a.secret_enc
           FROM mail_messages m JOIN mail_accounts a ON a.id = m.account_id WHERE m.id = $1",
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await
    .ok()??;
    let (folder, uidvalidity, uid, host, port, user, secret) = row;
    let target = crate::mail::imap::Target {
        host,
        port: u16::try_from(port).ok()?,
        user,
        password: crate::mail::crypto::decrypt(key, &secret).ok()?,
        test_plain: st.config.mail_test_plain_imap,
    };
    match crate::mail::imap::fetch_one(&target, &folder, u32::try_from(uidvalidity).ok()?, u32::try_from(uid).ok()?).await {
        Ok(raw) => Some(raw),
        Err(e) => {
            tracing::warn!(message = id, erro = %e, "não consegui buscar a mensagem no servidor");
            None
        }
    }
}

async fn get_message(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<MailMessage>> {
    let owner = user.owner_id();
    let mut msg = sqlx::query_as::<_, MailMessage>(
        "SELECT m.id, m.account_id, a.label AS account_label, m.from_name, m.from_email, m.subject, m.snippet,
                m.received_at, m.is_read, m.category, s.id AS suggestion_id, m.folder, m.to_text, m.body_text, m.body_html, m.unsubscribe_url
           FROM mail_messages m
           JOIN mail_accounts a ON a.id = m.account_id
           LEFT JOIN mail_suggestions s ON s.message_id = m.id
          WHERE m.id = $1 AND m.user_id = $2",
    )
    .bind(&id)
    .bind(&owner)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(ApiError::not_found)?;
    if msg.body_html.is_none() {
        msg.body_html = fetch_missing_html(&st, &id).await;
    }
    let conferida: Option<bool> = sqlx::query_scalar("SELECT unsubscribe_checked FROM mail_messages WHERE id = $1")
        .bind(&id)
        .fetch_optional(&st.db)
        .await?;
    if conferida == Some(false) {
        msg.unsubscribe_url = fetch_missing_unsubscribe(&st, &id).await;
    }
    // "Lida" vale só aqui no app: a caixa no servidor IMAP não é alterada.
    sqlx::query("UPDATE mail_messages SET is_read = true WHERE id = $1")
        .bind(&id)
        .execute(&st.db)
        .await?;
    Ok(Json(msg))
}

#[derive(Debug, Deserialize)]
struct MoveBody {
    folder: String,
}

/// Mensagem do usuário com o necessário para falar com o servidor IMAP dela.
struct Remota {
    account_id: String,
    folder: String,
    uidvalidity: u32,
    uid: u32,
    target: Target,
}

async fn remota(st: &AppState, owner: &str, id: &str) -> ApiResult<Remota> {
    let key = require_key(st)?;
    let row: (String, String, i64, i64, String, i32, String, String) = sqlx::query_as(
        "SELECT m.account_id, m.folder, m.uidvalidity, m.uid, a.imap_host, a.imap_port, a.imap_user, a.secret_enc
           FROM mail_messages m JOIN mail_accounts a ON a.id = m.account_id
          WHERE m.id = $1 AND m.user_id = $2",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(ApiError::not_found)?;
    let (account_id, folder, uidvalidity, uid, host, port, user, secret) = row;
    let bad = || ApiError::internal("mensagem com dados inválidos");
    let password = crypto::decrypt(key, &secret).map_err(|_| ApiError::internal("não consegui abrir a senha da conta"))?;
    Ok(Remota {
        account_id,
        folder,
        uidvalidity: u32::try_from(uidvalidity).map_err(|_| bad())?,
        uid: u32::try_from(uid).map_err(|_| bad())?,
        target: Target { host, port: u16::try_from(port).map_err(|_| bad())?, user, password, test_plain: st.config.mail_test_plain_imap },
    })
}

/// Executa no servidor IMAP e, dando certo, tira a linha daqui; a cópia movida volta na sincronização da pasta de destino.
async fn aplicar_movimento(st: &AppState, id: &str, r: &Remota, dest: Option<&str>) -> ApiResult<()> {
    match imap::move_one(&r.target, &r.folder, r.uidvalidity, r.uid, dest).await {
        Ok(true) => {}
        Ok(false) => {
            return Err(ApiError::with_message(
                StatusCode::CONFLICT,
                "mail_folder_changed",
                "A pasta mudou no servidor. Sincronize a conta e tente de novo.",
            ))
        }
        Err(e) => {
            tracing::warn!(message = id, erro = %e, "o servidor IMAP não aceitou mover/apagar");
            return Err(ApiError::with_message(StatusCode::BAD_GATEWAY, "mail_server_error", &format!("O servidor de e-mail não concluiu a operação: {e}")));
        }
    }
    sqlx::query("DELETE FROM mail_messages WHERE id = $1").bind(id).execute(&st.db).await?;
    queue_sync(st, &r.account_id);
    Ok(())
}

/// Apagar = mandar para a lixeira da conta; o que já está na lixeira é apagado de vez.
async fn delete_message(State(st): State<AppState>, user: AuthUser, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let r = remota(&st, &user.owner_id(), &id).await?;
    let lixeira: Option<String> = sqlx::query_scalar("SELECT folder FROM mail_folders WHERE account_id = $1 AND role = 'trash' LIMIT 1")
        .bind(&r.account_id)
        .fetch_optional(&st.db)
        .await?;
    let Some(lixeira) = lixeira else {
        return Err(ApiError::with_message(
            StatusCode::CONFLICT,
            "mail_no_trash",
            "Esta conta não tem pasta de lixeira. Sincronize a conta e tente de novo.",
        ));
    };
    let definitivo = lixeira == r.folder;
    aplicar_movimento(&st, &id, &r, if definitivo { None } else { Some(&lixeira) }).await?;
    Ok(Json(json!({ "ok": true, "permanent": definitivo })))
}

/// Arrastar e soltar numa pasta: só dentro da mesma conta.
async fn move_message(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    ValidJson(b): ValidJson<MoveBody>,
) -> ApiResult<Json<Value>> {
    let r = remota(&st, &user.owner_id(), &id).await?;
    if b.folder == r.folder {
        return Err(ApiError::bad_request("A mensagem já está nesta pasta."));
    }
    let existe: Option<String> = sqlx::query_scalar("SELECT role FROM mail_folders WHERE account_id = $1 AND folder = $2")
        .bind(&r.account_id)
        .bind(&b.folder)
        .fetch_optional(&st.db)
        .await?;
    match existe.as_deref() {
        None => return Err(ApiError::bad_request("Pasta de destino não encontrada nesta conta.")),
        Some("flagged" | "important") => return Err(ApiError::bad_request("Esta pasta é uma visão do servidor: não dá para mover mensagens para ela.")),
        Some(_) => {}
    }
    aplicar_movimento(&st, &id, &r, Some(&b.folder)).await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Debug, Deserialize)]
struct ReadBody {
    read: bool,
}

/// Marca a mensagem como lida ou não lida (só no app; a caixa IMAP não é alterada). Existe para a fila offline
/// do aparelho, que marca pela lista sem abrir a mensagem.
async fn set_read(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    ValidJson(b): ValidJson<ReadBody>,
) -> ApiResult<Json<Value>> {
    let res = sqlx::query("UPDATE mail_messages SET is_read = $3 WHERE id = $1 AND user_id = $2")
        .bind(&id)
        .bind(user.owner_id())
        .bind(b.read)
        .execute(&st.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    Ok(Json(json!({ "ok": true })))
}

async fn retriage(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    ValidJson(b): ValidJson<TriageBody>,
) -> ApiResult<Json<MailMessageSummary>> {
    if ![
        triage::CAT_ACTION,
        triage::CAT_FYI,
        triage::CAT_NEWSLETTER,
        triage::CAT_NOISE,
    ]
    .contains(&b.category.as_str())
    {
        return Err(ApiError::bad_request("category inválida"));
    }
    let res = sqlx::query("UPDATE mail_messages SET category = $3, triage_state = 'done' WHERE id = $1 AND user_id = $2")
        .bind(&id)
        .bind(user.owner_id())
        .bind(&b.category)
        .execute(&st.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    let row = sqlx::query_as::<_, MailMessageSummary>(&format!("{SUMMARY_SELECT} WHERE m.id = $1"))
        .bind(&id)
        .fetch_one(&st.db)
        .await?;
    Ok(Json(row))
}

// ---------- propostas ----------

#[derive(Debug, Deserialize)]
struct SuggestionsQuery {
    status: Option<String>,
}

async fn list_suggestions_for(
    db: &PgPool,
    owner: &str,
    status: &str,
) -> Result<Vec<MailSuggestion>, sqlx::Error> {
    let rows = sqlx::query_as::<_, SuggestionRow>(&format!("{SUGGESTION_SELECT} WHERE s.user_id = $1 AND s.status = $2 ORDER BY s.created_at DESC LIMIT 200"))
        .bind(owner)
        .bind(status)
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

async fn list_suggestions(
    State(st): State<AppState>,
    user: AuthUser,
    Query(q): Query<SuggestionsQuery>,
) -> ApiResult<Json<Vec<MailSuggestion>>> {
    let status = q.status.unwrap_or_else(|| "pending".into());
    if !["pending", "approved", "dismissed"].contains(&status.as_str()) {
        return Err(ApiError::bad_request("status inválido"));
    }
    Ok(Json(
        list_suggestions_for(&st.db, &user.owner_id(), &status).await?,
    ))
}

async fn one_suggestion(db: &PgPool, owner: &str, id: &str) -> ApiResult<MailSuggestion> {
    sqlx::query_as::<_, SuggestionRow>(&format!(
        "{SUGGESTION_SELECT} WHERE s.id = $1 AND s.user_id = $2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(db)
    .await?
    .map(Into::into)
    .ok_or_else(ApiError::not_found)
}

fn already_decided() -> ApiError {
    ApiError::with_message(
        StatusCode::CONFLICT,
        "already_decided",
        "essa proposta já foi decidida",
    )
}

#[derive(Debug, sqlx::FromRow)]
struct ApproveSource {
    title: String,
    due_at: Option<chrono::NaiveDateTime>,
    priority: String,
    summary: String,
    status: String,
    from_name: Option<String>,
    from_email: String,
    subject: String,
}

/// Cria a tarefa e fecha a proposta na mesma transação; só vale se ainda estiver pendente.
async fn approve_for(
    db: &PgPool,
    owner: &str,
    id: &str,
    b: ApproveBody,
) -> ApiResult<(Task, MailSuggestion)> {
    let mut tx = db.begin().await?;
    let src: ApproveSource = sqlx::query_as(
        "SELECT s.title, s.due_at, s.priority, s.summary, s.status, m.from_name, m.from_email, m.subject
           FROM mail_suggestions s JOIN mail_messages m ON m.id = s.message_id
          WHERE s.id = $1 AND s.user_id = $2 FOR UPDATE OF s",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::not_found)?;
    if src.status != "pending" {
        return Err(already_decided());
    }
    let ApproveSource {
        title,
        due_at: due,
        priority,
        summary,
        from_name,
        from_email,
        subject,
        ..
    } = src;

    let title = b
        .title
        .as_deref()
        .map(|t| triage::clean_label(t, 200))
        .filter(|t| !t.is_empty())
        .unwrap_or(title);
    let due = match b.due_at.as_deref() {
        None => due,
        Some("") => None,
        Some(s) => Some(parse_date(s).ok_or_else(|| ApiError::bad_request("dueAt inválido"))?),
    };
    let priority = match b.priority.as_deref() {
        Some(p @ ("low" | "medium" | "high")) => p.to_string(),
        Some(_) => return Err(ApiError::bad_request("priority inválida")),
        None => priority,
    };
    let who = from_name.map_or_else(|| from_email.clone(), |n| format!("{n} <{from_email}>"));
    let details = format!("📧 {who}\n{subject}\n\n{summary}")
        .trim()
        .to_string();

    let task = sqlx::query_as::<_, Task>(
        r#"INSERT INTO tasks (id, user_id, description, scheduled_at, group_id, is_flagged, is_urgent, priority, "order", details)
           VALUES ($1,$2,$3,$4,$5,false,false,$6,0,$7) RETURNING *"#,
    )
    .bind(new_id())
    .bind(owner)
    .bind(&title)
    .bind(due)
    .bind(b.group_id.filter(|g| !g.is_empty()))
    .bind(&priority)
    .bind(&details)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("UPDATE mail_suggestions SET status = 'approved', task_id = $2, decided_at = now() WHERE id = $1")
        .bind(id)
        .bind(&task.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((task, one_suggestion(db, owner, id).await?))
}

async fn dismiss_for(db: &PgPool, owner: &str, id: &str) -> ApiResult<MailSuggestion> {
    let res = sqlx::query("UPDATE mail_suggestions SET status = 'dismissed', decided_at = now() WHERE id = $1 AND user_id = $2 AND status = 'pending'")
        .bind(id)
        .bind(owner)
        .execute(db)
        .await?;
    if res.rows_affected() == 0 {
        one_suggestion(db, owner, id).await?;
        return Err(already_decided());
    }
    one_suggestion(db, owner, id).await
}

async fn approve(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    // Corpo opcional: sem corpo vale a proposta como o modelo a escreveu.
    let b = if body.iter().all(u8::is_ascii_whitespace) {
        ApproveBody {
            title: None,
            due_at: None,
            priority: None,
            group_id: None,
        }
    } else {
        serde_json::from_slice::<ApproveBody>(&body)
            .map_err(|e| ApiError::bad_request(format!("corpo inválido: {e}")))?
    };
    let (task, suggestion) = approve_for(&st.db, &user.owner_id(), &id, b).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "task": task, "suggestion": suggestion })),
    ))
}

async fn dismiss(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<MailSuggestion>> {
    Ok(Json(dismiss_for(&st.db, &user.owner_id(), &id).await?))
}

// ---------- propostas de lançamento financeiro ----------

/// Converte centavos em texto numérico com 2 casas, sem passar por float ("4580" → "45.80").
fn reais_de_centavos(centavos: i64) -> String {
    let sinal = if centavos < 0 { "-" } else { "" };
    let abs = centavos.unsigned_abs();
    format!("{sinal}{}.{:02}", abs / 100, abs % 100)
}

/// " · Mercado Pago" para a descrição: quem está do outro lado do dinheiro. Vazio quando a
/// descrição do e-mail já diz o nome (senão viraria "Pix para a Loja X · Loja X") ou quando não
/// há contraparte. Com conta/cartão casado vale o nome da conta, que é o nome que o dono deu.
fn parte_da_contraparte(base: &str, contraparte: &str, conta: Option<&str>) -> String {
    use crate::money::services::vinculo::normalizar;
    let quem = conta.unwrap_or(contraparte).trim();
    if quem.is_empty() {
        return String::new();
    }
    let (b, q) = (normalizar(base), normalizar(quem));
    if q.len() < 3 || b.contains(&q) {
        return String::new();
    }
    format!(" · {quem}")
}

async fn list_money_for(
    db: &PgPool,
    owner: &str,
    status: &str,
) -> Result<Vec<MailMoneySuggestion>, sqlx::Error> {
    let rows = sqlx::query_as::<_, MoneySuggestionRow>(&format!(
        "{MONEY_SUGGESTION_SELECT} WHERE s.user_id = $1 AND s.status = $2 ORDER BY s.created_at DESC LIMIT 200"
    ))
    .bind(owner)
    .bind(status)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

async fn list_money(
    State(st): State<AppState>,
    user: AuthUser,
    Query(q): Query<SuggestionsQuery>,
) -> ApiResult<Json<Vec<MailMoneySuggestion>>> {
    let status = q.status.unwrap_or_else(|| "pending".into());
    if !["pending", "approved", "dismissed"].contains(&status.as_str()) {
        return Err(ApiError::bad_request("status inválido"));
    }
    Ok(Json(list_money_for(&st.db, &user.owner_id(), &status).await?))
}

async fn one_money(db: &PgPool, owner: &str, id: &str) -> ApiResult<MailMoneySuggestion> {
    sqlx::query_as::<_, MoneySuggestionRow>(&format!(
        "{MONEY_SUGGESTION_SELECT} WHERE s.id = $1 AND s.user_id = $2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(db)
    .await?
    .map(Into::into)
    .ok_or_else(ApiError::not_found)
}

#[derive(Debug, sqlx::FromRow)]
struct ApproveMoneySource {
    direcao: String,
    meio: String,
    valor_centavos: i64,
    contraparte: String,
    data: Option<chrono::NaiveDate>,
    ja_ocorreu: bool,
    descricao: String,
    status: String,
    from_name: Option<String>,
    from_email: String,
    subject: String,
}

/// Erro do financeiro (outro enum) virando erro desta camada: o status e o código de negócio são
/// preservados (`ja_tem_conta`, `receipt_required_for_fatura_payment`); falha inesperada vira 500
/// com o detalhe só no log.
fn erro_do_financeiro(e: crate::money::error::AppError) -> ApiError {
    use crate::money::error::AppError as Fin;
    match e {
        Fin::Json(status, corpo) => {
            let codigo = corpo
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("erro_no_financeiro")
                .to_string();
            let mensagem = match codigo.as_str() {
                "ja_tem_conta" => "Este lançamento já está em uma conta. Edite na aba Dinheiro.",
                "receipt_required_for_fatura_payment" => {
                    "Pagamento de fatura precisa de comprovante: faça pela aba Dinheiro."
                }
                "transaction_not_found" => "Lançamento não encontrado.",
                _ => "Não deu para concluir no financeiro.",
            };
            ApiError::with_message(status, &codigo, mensagem)
        }
        Fin::Internal(e) => {
            tracing::error!("erro no financeiro: {e:#}");
            ApiError::Internal("financeiro".into())
        }
    }
}

/// Exige os módulos no plano do dono (a rota do bot não passa por `trava()`).
async fn exigir_modulos(st: &AppState, loginhub_id: i32, quais: &[&str]) -> ApiResult<()> {
    let contratados = crate::modulos::do_usuario(&st.db, i64::from(loginhub_id)).await?;
    for m in quais {
        if !contratados.iter().any(|c| c == m) {
            return Err(ApiError::with_message(
                StatusCode::FORBIDDEN,
                "MODULO_NAO_CONTRATADO",
                &format!("O módulo \"{m}\" não está no seu plano."),
            ));
        }
    }
    Ok(())
}

/// Cria o lançamento no financeiro e fecha a proposta na mesma transação; só vale se ainda
/// estiver pendente. O saldo é mexido pelo mesmo `inserir` das rotas de transação.
async fn approve_money_for(
    st: &AppState,
    owner: &str,
    id: &str,
    pedido: Option<&str>,
) -> ApiResult<(crate::money::services::transacoes::TxRow, MailMoneySuggestion)> {
    let loginhub_id: i32 = owner
        .parse()
        .map_err(|_| ApiError::bad_request("usuário inválido"))?;
    // A proposta nasce do módulo de e-mail e o lançamento é do financeiro: exige os dois.
    // A rota do bot não passa por `trava()`, então a trava de verdade mora aqui.
    exigir_modulos(st, loginhub_id, &["email", "dinheiro"]).await?;
    let status_pedido = match pedido {
        None => None,
        Some(s @ ("paid" | "pending")) => Some(s),
        Some(_) => return Err(ApiError::bad_request("status deve ser paid ou pending")),
    };

    let mut tx = st.db.begin().await?;
    // Sem JOIN com a mensagem: a proposta carrega o retrato do e-mail e continua válida mesmo
    // depois que o dono apaga o e-mail de origem.
    let src: ApproveMoneySource = sqlx::query_as(
        "SELECT direcao, meio, valor_centavos, contraparte, data, ja_ocorreu, descricao, status,
                from_name, from_email, subject
           FROM mail_money_suggestions
          WHERE id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::not_found)?;
    if src.status != "pending" {
        return Err(already_decided());
    }
    // Defesa em profundidade: o CHECK do banco já garante isto, mas a rota não confia na linha.
    if src.valor_centavos <= 0 || src.valor_centavos > crate::mail::money::MAX_CENTAVOS {
        return Err(ApiError::bad_request("valor da proposta inválido"));
    }
    let tipo = match src.direcao.as_str() {
        crate::mail::money::DIR_ENTRADA => "income",
        crate::mail::money::DIR_SAIDA => "expense",
        _ => return Err(ApiError::bad_request("direção da proposta inválida")),
    };
    let status = status_pedido.unwrap_or(if src.ja_ocorreu { "paid" } else { "pending" });

    // Conta/cartão: só quando a correspondência é inequívoca (ver `services/vinculo.rs`).
    let contas = crate::money::services::vinculo::contas_do_dono(&mut *tx, loginhub_id).await?;
    let vinculo = crate::money::services::vinculo::decidir(
        &contas,
        &src.meio,
        &src.contraparte,
        &src.from_email,
        &src.subject,
        &src.descricao,
    );
    // Fatura de cartão é PAGAMENTO DE FATURA, não compra: o financeiro reconhece esse par
    // (conta de cartão + categoria com FATURA no nome) e, ao liquidar, derruba a dívida do
    // cartão em vez de aumentá-la.
    //
    // A CATEGORIA de fatura vale sempre que o e-mail é de fatura — mesmo sem cartão casado e
    // mesmo já paga. Se a classificação ficasse presa à aprovação, a fatura nasceria em
    // `E-mail 📧` e, quando o dono escolhesse o cartão depois (no bot ou na aba Dinheiro), a
    // baixa viraria COMPRA e somaria a dívida em vez de abatê-la.
    let fatura = vinculo.fatura_de_cartao && tipo == "expense";
    // A CONTA do cartão só entra na fatura ainda a pagar: o módulo exige comprovante para
    // pagamento de fatura já pago (`receipt_required_for_fatura_payment`) e um clique no Telegram
    // não tem como anexar um — aí o lançamento nasce sem conta e o dono fecha na aba Dinheiro.
    let fatura_a_pagar = fatura && vinculo.account_id.is_some() && status == "pending";
    let conta_final = if fatura && !fatura_a_pagar {
        None
    } else {
        vinculo.account_id
    };
    let categoria = if fatura {
        crate::money::services::categories::garantir_categoria_fatura(&mut tx, loginhub_id).await?
    } else {
        crate::money::services::categories::garantir_categoria_email(&mut *tx, loginhub_id, tipo)
            .await?
    };
    // Meio-dia UTC = 09:00 em São Paulo: a data não escorrega um dia na tela.
    // A data é a do e-mail: VENCIMENTO quando é conta a pagar, data do movimento quando já
    // aconteceu (é o que o calendário mostra, e é o dia que o dono procura).
    let quando = src
        .data
        .unwrap_or_else(|| chrono::Utc::now().date_naive())
        .and_hms_opt(12, 0, 0)
        .map(|d| d.and_utc())
        .ok_or_else(|| ApiError::bad_request("data da proposta inválida"))?;
    let base = if src.descricao.trim().is_empty() {
        src.contraparte.trim().to_string()
    } else {
        src.descricao.trim().to_string()
    };
    let base = if base.is_empty() {
        "Lançamento do e-mail".to_string()
    } else {
        base
    };
    let descricao: String = format!(
        "{PREFIXO_EMAIL}{base}{} · {}",
        parte_da_contraparte(&base, &src.contraparte, vinculo.nome.as_deref()),
        crate::mail::money::meio_legivel(&src.meio)
    )
    .chars()
    .take(200)
    .collect();
    let valor: f64 = reais_de_centavos(src.valor_centavos)
        .parse::<f64>()
        .map_err(|_| ApiError::bad_request("valor da proposta inválido"))?;

    let entrada = crate::money::services::transacoes::EntradaTx {
        description: Some(descricao),
        amount: Some(if tipo == "expense" { -valor } else { valor }),
        occurred_at: Some(quando),
        tipo: Some(tipo.to_string()),
        status: Some(status.to_string()),
        category_id: Some(categoria),
        // Conta só quando o casamento é inequívoco (`services/vinculo.rs`); sem isso fica em
        // branco — saldo não se mexe por adivinhação, e o dono escolhe a conta pelo bot ou no app.
        account_id: Some(conta_final),
        subscription_id: None,
        empresa_id: None,
        empresa_pessoal: None,
        receipt: None,
    };
    let row = crate::money::routes::transactions::inserir(&mut tx, &st.db, loginhub_id, &entrada)
        .await
        .map_err(|e| {
            tracing::error!(proposta = id, erro = ?e, "falha ao lançar a proposta de e-mail");
            ApiError::bad_request("não consegui criar o lançamento")
        })?;

    sqlx::query("UPDATE mail_money_suggestions SET status = 'approved', transaction_id = $2, decided_at = now() WHERE id = $1")
        .bind(id)
        .bind(row.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    // O lançamento está gravado: nada daqui para baixo pode devolver erro, ou o dono acha
    // que não lançou. Assunto e remetente são dado de terceiro: ficam em `debug`.
    tracing::info!(
        proposta = id, transacao = %row.id, tipo, status,
        conta = ?row.account_id, fatura = fatura_a_pagar,
        "lançamento criado a partir de e-mail"
    );
    tracing::debug!(
        proposta = id, centavos = src.valor_centavos,
        assunto = %triage::clean_label(&src.subject, 120),
        de = %triage::clean_label(&src.from_email, 120),
        "origem do lançamento"
    );
    let proposta = match one_money(&st.db, owner, id).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(proposta = id, erro = ?e, "lançamento feito, mas não reli a proposta");
            MailMoneySuggestion {
                id: id.to_string(),
                message_id: None,
                meio_label: crate::mail::money::meio_legivel(&src.meio).to_string(),
                direcao: src.direcao,
                meio: src.meio,
                valor_centavos: src.valor_centavos,
                contraparte: src.contraparte,
                data: src.data,
                ja_ocorreu: src.ja_ocorreu,
                descricao: src.descricao,
                confidence: 0.0,
                possivel_duplicata: false,
                status: "approved".into(),
                transaction_id: Some(row.id),
                created_at: row.created_at.naive_utc(),
                decided_at: Some(chrono::Utc::now().naive_utc()),
                message: SuggestionMessage {
                    from_name: src.from_name,
                    from_email: src.from_email,
                    subject: src.subject,
                    received_at: row.created_at.naive_utc(),
                    account_label: String::new(),
                },
            }
        }
    };
    Ok((row, proposta))
}

/// Vincula uma conta/cartão ao lançamento que nasceu da proposta — o "escolher a conta" do bot.
/// Só mexe em lançamento que ainda está **sem conta**: nada de trocar conta por clique repetido.
/// O saldo segue a mesma regra do resto do financeiro (só lançamento pago mexe em saldo, e
/// pagamento de fatura entra com o sinal invertido).
async fn escolher_conta_for(
    st: &AppState,
    owner: &str,
    id: &str,
    conta_ref: &str,
) -> ApiResult<(crate::money::services::transacoes::TxRow, String)> {
    let loginhub_id: i32 = owner
        .parse()
        .map_err(|_| ApiError::bad_request("usuário inválido"))?;
    exigir_modulos(st, loginhub_id, &["email", "dinheiro"]).await?;
    let prefixo = prefixo_de_conta(conta_ref)?;

    let mut tx = st.db.begin().await?;
    let proposta: Option<(String, Option<uuid::Uuid>)> = sqlx::query_as(
        "SELECT status, transaction_id FROM mail_money_suggestions WHERE id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((status_prop, Some(tx_id))) = proposta else {
        return Err(ApiError::not_found());
    };
    if status_prop != "approved" {
        return Err(already_decided());
    }
    // A conta tem de ser do próprio dono, e o prefixo tem de casar com UMA conta só — o
    // `callback_data` do Telegram cabe em 64 bytes e não leva dois uuids inteiros.
    let achadas: Vec<(uuid::Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM money_accounts
          WHERE loginhub_id = $1 AND replace(id::text, '-', '') LIKE $2 || '%'
          ORDER BY id LIMIT 2",
    )
    .bind(loginhub_id)
    .bind(&prefixo)
    .fetch_all(&mut *tx)
    .await?;
    let [(conta, nome_conta)] = achadas.as_slice() else {
        return Err(ApiError::bad_request("conta inválida"));
    };
    let (conta, nome_conta) = (*conta, nome_conta.clone());
    // Conta/saldo/fatura seguem a regra única do financeiro (mesmo serviço das rotas de transação).
    let depois = crate::money::services::transacoes::definir_conta(&mut tx, loginhub_id, tx_id, conta)
        .await
        .map_err(erro_do_financeiro)?;
    tx.commit().await?;
    tracing::info!(proposta = id, transacao = %depois.id, conta = %conta, "conta escolhida no bot");
    Ok((depois, nome_conta))
}

async fn dismiss_money_for(db: &PgPool, owner: &str, id: &str) -> ApiResult<MailMoneySuggestion> {
    let res = sqlx::query("UPDATE mail_money_suggestions SET status = 'dismissed', decided_at = now() WHERE id = $1 AND user_id = $2 AND status = 'pending'")
        .bind(id)
        .bind(owner)
        .execute(db)
        .await?;
    if res.rows_affected() == 0 {
        one_money(db, owner, id).await?;
        return Err(already_decided());
    }
    one_money(db, owner, id).await
}

async fn approve_money(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let b = corpo_de_aprovacao(&body)?;
    let (tx, suggestion) =
        approve_money_for(&st, &user.owner_id(), &id, b.status.as_deref()).await?;
    let contas = contas_para_escolha(&st, tx.loginhub_id).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "transaction": tx, "suggestion": suggestion, "accounts": contas })),
    ))
}

async fn dismiss_money(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<MailMoneySuggestion>> {
    Ok(Json(dismiss_money_for(&st.db, &user.owner_id(), &id).await?))
}

/// Corpo opcional (o bot manda `{}`): sem corpo vale o que a proposta disser.
fn corpo_de_aprovacao(body: &axum::body::Bytes) -> ApiResult<ApproveMoneyBody> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(ApproveMoneyBody { status: None });
    }
    serde_json::from_slice::<ApproveMoneyBody>(body)
        .map_err(|e| ApiError::bad_request(format!("corpo inválido: {e}")))
}

/// `accountId` do corpo: uuid inteiro ou o prefixo hexadecimal que coube no botão do Telegram.
fn conta_do_corpo(body: &axum::body::Bytes) -> ApiResult<String> {
    let v: Value = serde_json::from_slice(body)
        .map_err(|e| ApiError::bad_request(format!("corpo inválido: {e}")))?;
    v.get("accountId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ApiError::bad_request("accountId inválido"))
}

/// Prefixo hexadecimal (sem hífen, minúsculo) de um id de conta. Recusa texto que não seja
/// hexadecimal e prefixo curto demais para distinguir contas.
fn prefixo_de_conta(bruto: &str) -> ApiResult<String> {
    let limpo: String = bruto
        .trim()
        .chars()
        .filter(|c| *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if !(8..=32).contains(&limpo.len()) || !limpo.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(ApiError::bad_request("accountId inválido"));
    }
    Ok(limpo)
}

/// Contas do dono para o bot montar os botões de escolha (id, nome e tipo).
async fn contas_para_escolha(st: &AppState, loginhub_id: i32) -> Vec<Value> {
    match crate::money::services::vinculo::contas_do_dono(&st.db, loginhub_id).await {
        Ok(cs) => cs
            .into_iter()
            .map(|c| json!({ "id": c.id, "name": c.name, "type": c.tipo }))
            .collect(),
        Err(e) => {
            tracing::warn!(erro = ?e, "não consegui listar as contas para a escolha no bot");
            Vec::new()
        }
    }
}

async fn set_money_account(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    let conta = conta_do_corpo(&body)?;
    let (tx, nome) = escolher_conta_for(&st, &user.owner_id(), &id, &conta).await?;
    Ok(Json(json!({ "transaction": tx, "accountName": nome })))
}

async fn bot_money_account(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BotQuery>,
    body: axum::body::Bytes,
) -> ApiResult<Json<Value>> {
    let owner = bot_owner(&st, q).await?;
    let conta = conta_do_corpo(&body)?;
    let (tx, nome) = escolher_conta_for(&st, &owner, &id, &conta).await?;
    Ok(Json(json!({ "transaction": tx, "accountName": nome })))
}

// ---------- regras e ajustes ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RulesQuery {
    account_id: Option<String>,
}

/// Confere que a caixa é do usuário (404 se não for).
async fn own_account(db: &PgPool, owner: &str, id: &str) -> ApiResult<()> {
    let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM mail_accounts WHERE id = $1 AND user_id = $2)")
        .bind(id)
        .bind(owner)
        .fetch_one(db)
        .await?;
    if ok { Ok(()) } else { Err(ApiError::not_found()) }
}

async fn list_rules(
    State(st): State<AppState>,
    user: AuthUser,
    Query(q): Query<RulesQuery>,
) -> ApiResult<Json<Vec<MailRule>>> {
    let rows = sqlx::query_as::<_, MailRule>(
        "SELECT id, account_id, kind, match_type, pattern, created_at FROM mail_rules
          WHERE user_id = $1 AND ($2::text IS NULL OR account_id = $2) ORDER BY created_at DESC",
    )
    .bind(user.owner_id())
    .bind(q.account_id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}

async fn create_rule(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(b): ValidJson<CreateRule>,
) -> ApiResult<(StatusCode, Json<MailRule>)> {
    if !["vip", "ignore"].contains(&b.kind.as_str()) {
        return Err(ApiError::bad_request("kind deve ser vip ou ignore"));
    }
    let pattern = b.pattern.trim().to_lowercase();
    let ok = match b.match_type.as_str() {
        "email" => valid_email(&pattern),
        "domain" => valid_host(pattern.trim_start_matches('@')),
        _ => return Err(ApiError::bad_request("matchType deve ser email ou domain")),
    };
    if !ok {
        return Err(ApiError::bad_request("pattern inválido"));
    }
    let pattern = pattern.trim_start_matches('@').to_string();
    let owner = user.owner_id();
    own_account(&st.db, &owner, &b.account_id).await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_rules WHERE user_id = $1")
        .bind(&owner)
        .fetch_one(&st.db)
        .await?;
    if count >= MAX_RULES {
        return Err(ApiError::bad_request("limite de regras atingido"));
    }
    let row = sqlx::query_as::<_, MailRule>(
        "INSERT INTO mail_rules (id, user_id, account_id, kind, match_type, pattern) VALUES ($1,$2,$3,$4,$5,$6)
         ON CONFLICT (account_id, kind, match_type, pattern) DO UPDATE SET kind = EXCLUDED.kind
         RETURNING id, account_id, kind, match_type, pattern, created_at",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&owner)
    .bind(&b.account_id)
    .bind(&b.kind)
    .bind(&b.match_type)
    .bind(&pattern)
    .fetch_one(&st.db)
    .await?;
    Ok((StatusCode::CREATED, Json(row)))
}

async fn delete_rule(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let res = sqlx::query("DELETE FROM mail_rules WHERE id = $1 AND user_id = $2")
        .bind(&id)
        .bind(user.owner_id())
        .execute(&st.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn settings_for(db: &PgPool, account_id: &str) -> Result<MailSettings, sqlx::Error> {
    Ok(sqlx::query_as::<_, MailSettings>(
        "SELECT llm_enabled, digest_enabled, digest_time FROM mail_account_settings WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_optional(db)
    .await?
    .unwrap_or_default())
}

async fn get_settings(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<MailSettings>> {
    own_account(&st.db, &user.owner_id(), &id).await?;
    Ok(Json(settings_for(&st.db, &id).await?))
}

fn valid_hhmm(s: &str) -> bool {
    chrono::NaiveTime::parse_from_str(s, "%H:%M").is_ok() && s.len() == 5
}

async fn update_settings(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    ValidJson(b): ValidJson<UpdateSettings>,
) -> ApiResult<Json<MailSettings>> {
    if b.digest_time.as_deref().is_some_and(|t| !valid_hhmm(t)) {
        return Err(ApiError::bad_request("digestTime deve ser HH:MM"));
    }
    own_account(&st.db, &user.owner_id(), &id).await?;
    let cur = settings_for(&st.db, &id).await?;
    let next = MailSettings {
        llm_enabled: b.llm_enabled.unwrap_or(cur.llm_enabled),
        digest_enabled: b.digest_enabled.unwrap_or(cur.digest_enabled),
        digest_time: b.digest_time.unwrap_or(cur.digest_time),
    };
    sqlx::query(
        "INSERT INTO mail_account_settings (account_id, llm_enabled, digest_enabled, digest_time) VALUES ($1,$2,$3,$4)
         ON CONFLICT (account_id) DO UPDATE SET llm_enabled = EXCLUDED.llm_enabled,
            digest_enabled = EXCLUDED.digest_enabled, digest_time = EXCLUDED.digest_time",
    )
    .bind(&id)
    .bind(next.llm_enabled)
    .bind(next.digest_enabled)
    .bind(&next.digest_time)
    .execute(&st.db)
    .await?;
    Ok(Json(next))
}

// ---------- bot ----------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BotQuery {
    telegram_id: Option<String>,
}

async fn bot_owner(st: &AppState, q: BotQuery) -> ApiResult<String> {
    let Some(tg) = q.telegram_id.filter(|t| !t.is_empty()) else {
        return Err(ApiError::Body(
            StatusCode::BAD_REQUEST,
            json!({ "error": "telegramId is required" }),
        ));
    };
    sqlx::query_scalar::<_, String>(
        "SELECT loginhub_id::text FROM user_settings WHERE telegram_id = $1 LIMIT 1",
    )
    .bind(tg)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(ApiError::not_found)
}

async fn bot_list(
    State(st): State<AppState>,
    Query(q): Query<BotQuery>,
) -> ApiResult<Json<Vec<MailSuggestion>>> {
    let owner = bot_owner(&st, q).await?;
    Ok(Json(list_suggestions_for(&st.db, &owner, "pending").await?))
}

async fn bot_approve(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BotQuery>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let owner = bot_owner(&st, q).await?;
    let (task, suggestion) = approve_for(
        &st.db,
        &owner,
        &id,
        ApproveBody {
            title: None,
            due_at: None,
            priority: None,
            group_id: None,
        },
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "task": task, "suggestion": suggestion })),
    ))
}

async fn bot_dismiss(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BotQuery>,
) -> ApiResult<Json<MailSuggestion>> {
    let owner = bot_owner(&st, q).await?;
    Ok(Json(dismiss_for(&st.db, &owner, &id).await?))
}

async fn bot_money_list(
    State(st): State<AppState>,
    Query(q): Query<BotQuery>,
) -> ApiResult<Json<Vec<MailMoneySuggestion>>> {
    let owner = bot_owner(&st, q).await?;
    Ok(Json(list_money_for(&st.db, &owner, "pending").await?))
}

/// O bot só repassa o clique: quem confere dono, módulo e estado é esta rota.
async fn bot_money_approve(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BotQuery>,
    body: axum::body::Bytes,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let owner = bot_owner(&st, q).await?;
    let b = corpo_de_aprovacao(&body)?;
    let (tx, suggestion) = approve_money_for(&st, &owner, &id, b.status.as_deref()).await?;
    // `accounts` são as contas do dono: o bot usa para oferecer os botões de escolher a conta
    // (quando o lançamento ficou sem conta) e para dizer o nome da que foi casada.
    let contas = contas_para_escolha(&st, tx.loginhub_id).await;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "transaction": tx, "suggestion": suggestion, "accounts": contas })),
    ))
}

async fn bot_money_dismiss(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<BotQuery>,
) -> ApiResult<Json<MailMoneySuggestion>> {
    let owner = bot_owner(&st, q).await?;
    Ok(Json(dismiss_money_for(&st.db, &owner, &id).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validators() {
        assert!(valid_host("imap.gmail.com"));
        assert!(!valid_host("localhost"));
        assert!(!valid_host("a b.com"));
        assert!(!valid_host("evil.com/../x"));
        assert!(valid_email("a@b.com"));
        assert!(
            !valid_email("a@@b.com") && !valid_email("sem-arroba") && !valid_email("a b@c.com")
        );
        assert!(valid_hhmm("08:30") && !valid_hhmm("8:30") && !valid_hhmm("25:00"));
        assert_eq!(like_escape("50%_x\\"), "50\\%\\_x\\\\");
    }

    /// O prefixo que vem do botão do Telegram é hexadecimal puro: curinga de LIKE (`%`, `_`),
    /// hífen a mais, aspas e texto nunca chegam ao banco.
    #[test]
    fn prefixo_de_conta_so_aceita_hexadecimal() {
        assert_eq!(prefixo_de_conta("EC51EA3E").unwrap(), "ec51ea3e");
        assert_eq!(
            prefixo_de_conta("ec51ea3e-771d-4596-9236-d096bda9dc7b").unwrap(),
            "ec51ea3e771d45969236d096bda9dc7b"
        );
        for lixo in [
            "%", "ec51ea%", "ec51ea3_", "ec51ea3", "", "   ", "'; drop table money_accounts--",
            "ec51ea3e771d45969236d096bda9dc7bff", "zzzzzzzz", "ec51ea3e%",
        ] {
            assert!(prefixo_de_conta(lixo).is_err(), "deveria recusar {lixo:?}");
        }
    }

    #[test]
    fn contraparte_entra_na_descricao_sem_repetir() {
        assert_eq!(
            parte_da_contraparte("Fatura de cartão de crédito vencida", "Mercado Pago", None),
            " · Mercado Pago"
        );
        // o nome da conta casada manda (é o nome que o dono deu)
        assert_eq!(
            parte_da_contraparte("Fatura vencida", "mercadopago", Some("Mercado Pago")),
            " · Mercado Pago"
        );
        // já está na descrição: não repete
        assert_eq!(parte_da_contraparte("Pix para Loja X", "Loja X", None), "");
        assert_eq!(parte_da_contraparte("Pix", "  ", None), "");
        assert_eq!(parte_da_contraparte("Pix", "ab", None), "");
    }

    #[test]
    fn centavos_viram_reais_sem_float() {
        assert_eq!(reais_de_centavos(4580), "45.80");
        assert_eq!(reais_de_centavos(1), "0.01");
        assert_eq!(reais_de_centavos(100), "1.00");
        assert_eq!(reais_de_centavos(123_456), "1234.56");
        assert_eq!(reais_de_centavos(1_000_000_000), "10000000.00");
        assert_eq!(reais_de_centavos(-4580), "-45.80");
    }

    #[test]
    fn corpo_de_aprovacao_aceita_vazio_e_recusa_lixo() {
        assert!(corpo_de_aprovacao(&axum::body::Bytes::new())
            .expect("vazio")
            .status
            .is_none());
        assert!(
            corpo_de_aprovacao(&axum::body::Bytes::from_static(b"  \n "))
                .expect("branco")
                .status
                .is_none()
        );
        assert_eq!(
            corpo_de_aprovacao(&axum::body::Bytes::from_static(br#"{"status":"paid"}"#))
                .expect("json")
                .status
                .as_deref(),
            Some("paid")
        );
        assert!(corpo_de_aprovacao(&axum::body::Bytes::from_static(b"nao e json")).is_err());
    }

    // ---- rota de aprovação (precisa de Postgres) ----

    const DONO: &str = "7";

    /// Caixa de e-mail + mensagem + proposta pendente. Devolve o id da proposta.
    async fn semear(db: &PgPool, direcao: &str, ja_ocorreu: bool, modulos: &[&str]) -> String {
        sqlx::query("INSERT INTO user_modulos (loginhub_id, modulos) VALUES ($1, $2) ON CONFLICT (loginhub_id) DO UPDATE SET modulos = excluded.modulos")
            .bind(DONO.parse::<i32>().unwrap())
            .bind(modulos.iter().map(|s| (*s).to_string()).collect::<Vec<_>>())
            .execute(db).await.unwrap();
        let conta = crate::util::new_id();
        sqlx::query("INSERT INTO mail_accounts (id, user_id, label, email, imap_host, imap_port, imap_user, secret_enc) VALUES ($1,$2,'Pessoal',$3,'imap.b.com',993,$3,'x')")
            .bind(&conta).bind(DONO).bind(format!("{conta}@b.com")).execute(db).await.unwrap();
        let msg = crate::util::new_id();
        sqlx::query("INSERT INTO mail_messages (id, account_id, user_id, folder, uidvalidity, uid, message_id, from_email, subject, received_at) VALUES ($1,$2,$3,'INBOX',1,$4,$5,'no-reply@picpay.com','Pagamento via Pix', now())")
            .bind(&msg).bind(&conta).bind(DONO).bind(rand_uid()).bind(crate::util::new_id())
            .execute(db).await.unwrap();
        let id = crate::util::new_id();
        // Mesmas colunas que o worker grava, incluindo o retrato do e-mail.
        sqlx::query("INSERT INTO mail_money_suggestions (id, user_id, message_id, from_email, subject, account_label, received_at, direcao, meio, valor_centavos, contraparte, data, ja_ocorreu, descricao, confidence) \
             VALUES ($1,$2,$3,'no-reply@picpay.com','Pagamento via Pix','Pessoal', now(), $4,'pix',4580,'Loja X','2026-12-14',$5,'Pix enviado',0.9) ON CONFLICT DO NOTHING")
            .bind(&id).bind(DONO).bind(&msg).bind(direcao).bind(ja_ocorreu)
            .execute(db).await.unwrap();
        id
    }

    /// Proposta com meio/contraparte/assunto próprios (fatura de cartão, Pix de banco…).
    struct Cfg<'a> {
        direcao: &'a str,
        meio: &'a str,
        ja_ocorreu: bool,
        contraparte: &'a str,
        from_email: &'a str,
        subject: &'a str,
        descricao: &'a str,
    }

    async fn semear_cfg(db: &PgPool, c: &Cfg<'_>) -> String {
        sqlx::query("INSERT INTO user_modulos (loginhub_id, modulos) VALUES ($1, ARRAY['email','dinheiro']) ON CONFLICT (loginhub_id) DO UPDATE SET modulos = excluded.modulos")
            .bind(DONO.parse::<i32>().unwrap())
            .execute(db).await.unwrap();
        let id = crate::util::new_id();
        sqlx::query("INSERT INTO mail_money_suggestions (id, user_id, message_id, from_email, subject, account_label, received_at, direcao, meio, valor_centavos, contraparte, data, ja_ocorreu, descricao, confidence) \
             VALUES ($1,$2,NULL,$3,$4,'Pessoal', now(), $5,$6,19990,$7,'2026-12-21',$8,$9,0.9)")
            .bind(&id).bind(DONO).bind(c.from_email).bind(c.subject).bind(c.direcao).bind(c.meio)
            .bind(c.contraparte).bind(c.ja_ocorreu).bind(c.descricao)
            .execute(db).await.unwrap();
        id
    }

    /// Carteira do dono: conta corrente e cartão com o mesmo nome, como na vida real.
    async fn contas(db: &PgPool) -> (uuid::Uuid, uuid::Uuid) {
        let corrente: (uuid::Uuid,) = sqlx::query_as("insert into money_accounts (loginhub_id, name, type, current_balance) values ($1,'Mercado Pago','checking',1000) returning id")
            .bind(DONO.parse::<i32>().unwrap()).fetch_one(db).await.unwrap();
        let cartao: (uuid::Uuid,) = sqlx::query_as("insert into money_accounts (loginhub_id, name, type, current_balance, closing_day, due_day) values ($1,'Mercado Pago','credit_card',500,15,22) returning id")
            .bind(DONO.parse::<i32>().unwrap()).fetch_one(db).await.unwrap();
        (corrente.0, cartao.0)
    }

    /// Status HTTP de um `ApiError` (que é enum, não struct).
    fn http(e: ApiError) -> StatusCode {
        match e {
            ApiError::Body(s, _) => s,
            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    fn rand_uid() -> i64 {
        i64::from(std::process::id()) + chrono::Utc::now().timestamp_subsec_nanos() as i64
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn aprovar_cria_despesa_paga_e_fecha_a_proposta(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let id = semear(&db, "saida", true, &["email", "dinheiro"]).await;

        let (tx, prop) = approve_money_for(&st, DONO, &id, None).await.expect("aprovar");
        assert_eq!(tx.tipo, "expense");
        assert_eq!(tx.amount, "-45.80");
        assert_eq!(tx.status, "paid");
        assert!(tx.description.starts_with(PREFIXO_EMAIL));
        assert!(tx.description.contains("Pix enviado") && tx.description.contains("Pix"));
        // Sem conta: nenhum saldo é mexido por adivinhação.
        assert!(tx.account_id.is_none());
        assert_eq!(prop.status, "approved");
        assert_eq!(prop.transaction_id, Some(tx.id));

        // Categoria criada sob demanda, do tipo certo.
        let (nome, tipo): (String, String) = sqlx::query_as(
            "select name, type::text from money_categories where id = $1",
        )
        .bind(tx.category_id)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            (nome.as_str(), tipo.as_str()),
            (crate::money::services::categories::CATEGORIA_EMAIL, "expense")
        );

        // Segundo clique não lança de novo.
        let erro = approve_money_for(&st, DONO, &id, None).await.unwrap_err();
        assert_eq!(http(erro), StatusCode::CONFLICT);
        let total: i64 = sqlx::query_scalar("select count(*) from money_transactions")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(total, 1, "o lançamento não pode duplicar");
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn aprovar_entrada_futura_nasce_pendente_e_positiva(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let id = semear(&db, "entrada", false, &["email", "dinheiro"]).await;
        let (tx, _) = approve_money_for(&st, DONO, &id, None).await.expect("aprovar");
        assert_eq!((tx.tipo.as_str(), tx.amount.as_str(), tx.status.as_str()), ("income", "45.80", "pending"));
        // 12:00 UTC = 09:00 em São Paulo: a data não escorrega um dia na tela.
        assert_eq!(tx.occurred_at.to_rfc3339(), "2026-12-14T12:00:00+00:00");
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn botao_ja_paguei_manda_o_status(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let id = semear(&db, "saida", false, &["email", "dinheiro"]).await;
        let (tx, _) = approve_money_for(&st, DONO, &id, Some("paid")).await.expect("aprovar");
        assert_eq!(tx.status, "paid");
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn aprovar_recusa_status_estranho_outro_dono_e_sem_modulo(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let id = semear(&db, "saida", true, &["email", "dinheiro"]).await;

        let erro = approve_money_for(&st, DONO, &id, Some("apagado")).await.unwrap_err();
        assert_eq!(http(erro), StatusCode::BAD_REQUEST);
        // Proposta de outro usuário não existe para este dono (mesmo com o módulo contratado).
        sqlx::query("INSERT INTO user_modulos (loginhub_id, modulos) VALUES (8, ARRAY['email','dinheiro'])")
            .execute(&db).await.unwrap();
        let erro = approve_money_for(&st, "8", &id, None).await.unwrap_err();
        assert_eq!(http(erro), StatusCode::NOT_FOUND);
        assert_eq!(
            http(approve_money_for(&st, "nao-numero", &id, None).await.unwrap_err()),
            StatusCode::BAD_REQUEST
        );
        // Nada foi lançado por nenhuma dessas tentativas.
        let total: i64 = sqlx::query_scalar("select count(*) from money_transactions").fetch_one(&db).await.unwrap();
        assert_eq!(total, 0);
    }

    /// A rota do bot não passa por `trava()`: a API tem de exigir os dois módulos sozinha.
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn sem_os_dois_modulos_nao_lanca(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        for modulos in [vec!["email"], vec!["dinheiro"], vec!["tarefas"]] {
            let id = semear(&db, "saida", true, &modulos).await;
            let erro = approve_money_for(&st, DONO, &id, None).await.unwrap_err();
            assert_eq!(http(erro), StatusCode::FORBIDDEN, "módulos {modulos:?}");
            let (status,): (String,) = sqlx::query_as("select status from mail_money_suggestions where id = $1")
                .bind(&id).fetch_one(&db).await.unwrap();
            assert_eq!(status, "pending", "a proposta continua à espera do dono");
            sqlx::query("DELETE FROM mail_money_suggestions WHERE id = $1").bind(&id).execute(&db).await.unwrap();
        }
        let total: i64 = sqlx::query_scalar("select count(*) from money_transactions").fetch_one(&db).await.unwrap();
        assert_eq!(total, 0);
    }

    /// Fatura de cartão: nasce no cartão certo e na categoria de FATURA — assim, quando for paga,
    /// a dívida do cartão CAI em vez de subir (que é o que aconteceria como compra).
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn fatura_de_cartao_nasce_no_cartao_como_pagamento_de_fatura(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let (corrente, cartao) = contas(&db).await;
        let id = semear_cfg(&db, &Cfg {
            direcao: "saida", meio: "cartao_credito", ja_ocorreu: false,
            contraparte: "Mercado Pago", from_email: "nao-responder@mercadopago.com.br",
            subject: "A fatura de dezembro do seu cartão de crédito venceu dia 21/dezembro",
            descricao: "Fatura de cartão de crédito vencida",
        }).await;

        let (tx, _) = approve_money_for(&st, DONO, &id, None).await.expect("aprovar");
        assert_eq!(tx.account_id, Some(cartao), "vai no cartão, não na conta corrente");
        assert_ne!(tx.account_id, Some(corrente));
        assert_eq!((tx.status.as_str(), tx.amount.as_str()), ("pending", "-199.90"));
        assert!(tx.description.contains("Mercado Pago"), "contraparte na descrição: {}", tx.description);
        let (cat,): (String,) = sqlx::query_as("select name from money_categories where id = $1")
            .bind(tx.category_id).fetch_one(&db).await.unwrap();
        assert!(cat.to_uppercase().contains("FATURA"), "categoria {cat}");
        // Pendente não mexe em saldo nenhum.
        let (saldo,): (String,) = sqlx::query_as("select current_balance::text from money_accounts where id = $1")
            .bind(cartao).fetch_one(&db).await.unwrap();
        assert_eq!(saldo, "500.00");
    }

    /// Pix avisado pelo banco: casa com a conta corrente daquele banco e já mexe no saldo.
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn pix_do_banco_casa_com_a_conta_corrente(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let (corrente, _cartao) = contas(&db).await;
        let id = semear_cfg(&db, &Cfg {
            direcao: "saida", meio: "pix", ja_ocorreu: true,
            contraparte: "Guilherme Ferraz Bonato", from_email: "nao-responder@mercadopago.com.br",
            subject: "Você fez um Pix", descricao: "Pix enviado",
        }).await;
        let (tx, _) = approve_money_for(&st, DONO, &id, None).await.expect("aprovar");
        assert_eq!(tx.account_id, Some(corrente));
        assert_eq!(tx.status, "paid");
        let (saldo,): (String,) = sqlx::query_as("select current_balance::text from money_accounts where id = $1")
            .bind(corrente).fetch_one(&db).await.unwrap();
        assert_eq!(saldo, "800.10", "saldo da conta corrente baixou o Pix");
    }

    /// Fatura que chega JÁ PAGA: nasce sem conta (o módulo exige comprovante), mas já na categoria
    /// de FATURA — e escolher o cartão depois é recusado pedindo o comprovante, em vez de somar a
    /// dívida do cartão (que seria o dobro do erro: compra em vez de pagamento).
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn fatura_ja_paga_nasce_sem_conta_e_nao_vira_compra(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let (_corrente, cartao) = contas(&db).await;
        let id = semear_cfg(&db, &Cfg {
            direcao: "saida", meio: "cartao_credito", ja_ocorreu: true,
            contraparte: "Mercado Pago", from_email: "nao-responder@mercadopago.com.br",
            subject: "Pagamento da fatura confirmado", descricao: "Fatura de cartão paga",
        }).await;
        let (tx, _) = approve_money_for(&st, DONO, &id, Some("paid")).await.expect("aprovar");
        assert_eq!(tx.status, "paid");
        assert!(tx.account_id.is_none(), "fatura paga não entra no cartão sem comprovante");
        let (cat,): (String,) = sqlx::query_as("select name from money_categories where id = $1")
            .bind(tx.category_id).fetch_one(&db).await.unwrap();
        assert!(cat.to_uppercase().contains("FATURA"), "categoria {cat} — a marca de fatura não pode se perder");

        // Clicar no cartão agora: recusa pedindo comprovante (e não mexe em saldo).
        let e = escolher_conta_for(&st, DONO, &id, &cartao.to_string()).await.unwrap_err();
        assert_eq!(http(e), StatusCode::BAD_REQUEST);
        let (saldo, conta): (String, Option<uuid::Uuid>) = sqlx::query_as(
            "select a.current_balance::text, t.account_id from money_accounts a, money_transactions t where a.id = $1 and t.id = $2")
            .bind(cartao).bind(tx.id).fetch_one(&db).await.unwrap();
        assert_eq!((saldo.as_str(), conta), ("500.00", None), "nada mudou");
    }

    /// Boleto é meio ambíguo (quem cobra não é o banco que paga): fica sem conta.
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn boleto_fica_sem_conta_e_o_dono_escolhe_pelo_bot(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let (corrente, _) = contas(&db).await;
        let id = semear_cfg(&db, &Cfg {
            direcao: "saida", meio: "boleto", ja_ocorreu: false,
            contraparte: "Enel", from_email: "cobranca@enel.com.br",
            subject: "Sua conta de luz venceu", descricao: "Boleto de energia",
        }).await;
        let (tx, _) = approve_money_for(&st, DONO, &id, None).await.expect("aprovar");
        assert!(tx.account_id.is_none(), "sem casamento claro não inventa conta");

        // …e o clique no bot vincula a conta escolhida.
        // O botão do Telegram manda só os 8 primeiros do uuid: o backend resolve o prefixo.
        let curto = corrente.to_string()[..8].to_string();
        let (depois, nome) = escolher_conta_for(&st, DONO, &id, &curto).await.expect("escolher");
        assert_eq!(depois.account_id, Some(corrente));
        assert_eq!(nome, "Mercado Pago");
        // Pendente: a escolha da conta não mexe em saldo.
        let (saldo,): (String,) = sqlx::query_as("select current_balance::text from money_accounts where id = $1")
            .bind(corrente).fetch_one(&db).await.unwrap();
        assert_eq!(saldo, "1000.00");
        // Segundo clique não troca a conta.
        assert_eq!(
            http(escolher_conta_for(&st, DONO, &id, &corrente.to_string()).await.unwrap_err()),
            StatusCode::CONFLICT
        );
    }

    /// A conta tem de ser do próprio dono, e lançamento pago mexe no saldo ao ganhar conta.
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn escolher_conta_confere_dono_e_aplica_saldo_do_pago(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let (corrente, _) = contas(&db).await;
        let id = semear_cfg(&db, &Cfg {
            direcao: "saida", meio: "boleto", ja_ocorreu: true,
            contraparte: "Enel", from_email: "cobranca@enel.com.br",
            subject: "Pagamento confirmado", descricao: "Boleto de energia pago",
        }).await;
        let (tx, _) = approve_money_for(&st, DONO, &id, None).await.expect("aprovar");
        assert_eq!(tx.status, "paid");

        // Conta de outro usuário: 400, e nada muda.
        let alheia: (uuid::Uuid,) = sqlx::query_as("insert into money_accounts (loginhub_id, name, type) values (999,'De Outro','checking') returning id")
            .fetch_one(&db).await.unwrap();
        assert_eq!(
            http(escolher_conta_for(&st, DONO, &id, &alheia.0.to_string()).await.unwrap_err()),
            StatusCode::BAD_REQUEST
        );
        // Lixo no lugar do id também não passa.
        assert_eq!(
            http(escolher_conta_for(&st, DONO, &id, "'; drop table money_accounts--").await.unwrap_err()),
            StatusCode::BAD_REQUEST
        );
        let (depois, _) = escolher_conta_for(&st, DONO, &id, &corrente.to_string()).await.expect("escolher");
        assert_eq!(depois.account_id, Some(corrente));
        let (saldo,): (String,) = sqlx::query_as("select current_balance::text from money_accounts where id = $1")
            .bind(corrente).fetch_one(&db).await.unwrap();
        assert_eq!(saldo, "800.10");
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn ignorar_fecha_a_proposta_e_nao_lanca(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let id = semear(&db, "saida", true, &["email", "dinheiro"]).await;
        let p = dismiss_money_for(&db, DONO, &id).await.expect("ignorar");
        assert_eq!(p.status, "dismissed");
        assert!(p.transaction_id.is_none());
        assert_eq!(
            http(dismiss_money_for(&db, DONO, &id).await.unwrap_err()),
            StatusCode::CONFLICT
        );
        // Depois de ignorada, não dá para lançar.
        assert_eq!(
            http(approve_money_for(&st, DONO, &id, None).await.unwrap_err()),
            StatusCode::CONFLICT
        );
        let total: i64 = sqlx::query_scalar("select count(*) from money_transactions").fetch_one(&db).await.unwrap();
        assert_eq!(total, 0);
    }

    /// A proposta aprovada é a prova de origem de uma transação: apagar o e-mail não pode levá-la.
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn proposta_aprovada_sobrevive_ao_apagar_do_email(db: PgPool) {
        let st = crate::sync::tests::estado(db.clone());
        let id = semear(&db, "saida", true, &["email", "dinheiro"]).await;
        let (tx, _) = approve_money_for(&st, DONO, &id, None).await.expect("aprovar");

        sqlx::query("DELETE FROM mail_messages").execute(&db).await.unwrap();
        let p = one_money(&db, DONO, &id).await.expect("a proposta continua lá");
        assert_eq!(p.status, "approved");
        assert_eq!(p.transaction_id, Some(tx.id));
        assert!(p.message_id.is_none(), "o vínculo cai, a proposta não");
        // O retrato do e-mail ficou na própria proposta.
        assert_eq!(p.message.from_email, "no-reply@picpay.com");
        assert_eq!(p.message.subject, "Pagamento via Pix");
        assert_eq!(p.message.account_label, "Pessoal");
        let total: i64 = sqlx::query_scalar("select count(*) from money_transactions").fetch_one(&db).await.unwrap();
        assert_eq!(total, 1);
    }

    /// O CHECK do banco e a lista do Rust têm de contar a mesma história.
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn check_do_banco_bate_com_a_lista_de_meios(db: PgPool) {
        let msg = {
            let conta = crate::util::new_id();
            sqlx::query("INSERT INTO mail_accounts (id, user_id, label, email, imap_host, imap_port, imap_user, secret_enc) VALUES ($1,'7','P','a@b.com','h',993,'u','x')")
                .bind(&conta).execute(&db).await.unwrap();
            let m = crate::util::new_id();
            sqlx::query("INSERT INTO mail_messages (id, account_id, user_id, folder, uidvalidity, uid, received_at) VALUES ($1,$2,'7','INBOX',1,1, now())")
                .bind(&m).bind(&conta).execute(&db).await.unwrap();
            m
        };
        // Valor diferente por meio: o índice de dedupe recusaria linhas idênticas.
        for (i, meio) in crate::mail::money::MEIOS.iter().enumerate() {
            let r = sqlx::query("INSERT INTO mail_money_suggestions (id, user_id, message_id, direcao, meio, valor_centavos) VALUES ($1,'7',NULL,'saida',$2,$3)")
                .bind(crate::util::new_id()).bind(meio).bind(100 + i as i64).execute(&db).await;
            assert!(r.is_ok(), "o banco recusou o meio {meio}: {r:?}");
        }
        let proibido = sqlx::query("INSERT INTO mail_money_suggestions (id, user_id, message_id, direcao, meio, valor_centavos) VALUES ($1,'7',$2,'saida','cripto',100)")
            .bind(crate::util::new_id()).bind(&msg).execute(&db).await;
        assert!(proibido.is_err(), "meio fora da lista tinha de ser recusado");
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn mesma_movimentacao_em_duas_mensagens_so_vira_um_aviso(db: PgPool) {
        semear(&db, "saida", true, &["email", "dinheiro"]).await;
        // Outra mensagem, mesma movimentação (valor + contraparte + data): a UNIQUE barra o 2º aviso.
        let segunda = semear(&db, "saida", true, &["email", "dinheiro"]).await;
        let total: i64 = sqlx::query_scalar("select count(*) from mail_money_suggestions")
            .fetch_one(&db).await.unwrap();
        assert_eq!(total, 1, "a segunda proposta idêntica não entra");
        // A segunda chamada devolveu um id que não foi gravado.
        let existe: bool = sqlx::query_scalar("select exists(select 1 from mail_money_suggestions where id = $1)")
            .bind(&segunda).fetch_one(&db).await.unwrap();
        assert!(!existe);
    }
}
