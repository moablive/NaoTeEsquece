//! Rotas `/api/mail/*` (sessão do LoginHUB) e `/api/bot/mail/*` (chave de serviço do bot).

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, patch, post};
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

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/accounts", get(list_accounts).post(create_account))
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
        .route("/suggestions", get(list_suggestions))
        .route("/suggestions/{id}/approve", post(approve))
        .route("/suggestions/{id}/dismiss", post(dismiss))
        .route("/rules", get(list_rules).post(create_rule))
        .route("/rules/{id}", delete(delete_rule))
        .route("/settings", get(get_settings).patch(update_settings))
}

/// Rotas do bot, montadas sob `/api/bot`.
pub fn bot_router() -> Router<AppState> {
    Router::new()
        .route("/mail/suggestions", get(bot_list))
        .route("/mail/suggestions/{id}/approve", post(bot_approve))
        .route("/mail/suggestions/{id}/dismiss", post(bot_dismiss))
}

fn mail_disabled() -> ApiError {
    ApiError::with_message(
        StatusCode::SERVICE_UNAVAILABLE,
        "mail_disabled",
        "módulo de e-mail desligado neste servidor",
    )
}

fn require_key(st: &AppState) -> ApiResult<&[u8; 32]> {
    st.config.mail_secret_key.as_ref().ok_or_else(mail_disabled)
}

// ---------- contas ----------

async fn list_accounts(
    State(st): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Vec<MailAccount>>> {
    let rows = sqlx::query_as::<_, MailAccount>(&format!(
        "SELECT {ACCOUNT_COLS} FROM mail_accounts WHERE user_id = $1 ORDER BY created_at"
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
        "INSERT INTO mail_accounts (id, user_id, label, email, provider, imap_host, imap_port, imap_user, secret_enc, sync_days)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) RETURNING {ACCOUNT_COLS}"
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

fn queue_sync(st: &AppState, account_id: &str) {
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

// ---------- regras e ajustes ----------

async fn list_rules(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<MailRule>>> {
    let rows = sqlx::query_as::<_, MailRule>("SELECT id, kind, match_type, pattern, created_at FROM mail_rules WHERE user_id = $1 ORDER BY created_at DESC")
        .bind(user.owner_id())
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
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_rules WHERE user_id = $1")
        .bind(&owner)
        .fetch_one(&st.db)
        .await?;
    if count >= MAX_RULES {
        return Err(ApiError::bad_request("limite de regras atingido"));
    }
    let row = sqlx::query_as::<_, MailRule>(
        "INSERT INTO mail_rules (id, user_id, kind, match_type, pattern) VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (user_id, kind, match_type, pattern) DO UPDATE SET kind = EXCLUDED.kind
         RETURNING id, kind, match_type, pattern, created_at",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&owner)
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

async fn settings_for(db: &PgPool, owner: &str) -> Result<MailSettings, sqlx::Error> {
    Ok(sqlx::query_as::<_, MailSettings>(
        "SELECT llm_enabled, digest_enabled, digest_time FROM mail_settings WHERE user_id = $1",
    )
    .bind(owner)
    .fetch_optional(db)
    .await?
    .unwrap_or_default())
}

async fn get_settings(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<MailSettings>> {
    Ok(Json(settings_for(&st.db, &user.owner_id()).await?))
}

fn valid_hhmm(s: &str) -> bool {
    chrono::NaiveTime::parse_from_str(s, "%H:%M").is_ok() && s.len() == 5
}

async fn update_settings(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(b): ValidJson<UpdateSettings>,
) -> ApiResult<Json<MailSettings>> {
    if b.digest_time.as_deref().is_some_and(|t| !valid_hhmm(t)) {
        return Err(ApiError::bad_request("digestTime deve ser HH:MM"));
    }
    let owner = user.owner_id();
    let cur = settings_for(&st.db, &owner).await?;
    let next = MailSettings {
        llm_enabled: b.llm_enabled.unwrap_or(cur.llm_enabled),
        digest_enabled: b.digest_enabled.unwrap_or(cur.digest_enabled),
        digest_time: b.digest_time.unwrap_or(cur.digest_time),
    };
    sqlx::query(
        "INSERT INTO mail_settings (user_id, llm_enabled, digest_enabled, digest_time) VALUES ($1,$2,$3,$4)
         ON CONFLICT (user_id) DO UPDATE SET llm_enabled = EXCLUDED.llm_enabled,
            digest_enabled = EXCLUDED.digest_enabled, digest_time = EXCLUDED.digest_time",
    )
    .bind(&owner)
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
}
