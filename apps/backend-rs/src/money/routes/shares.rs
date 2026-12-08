//! Porta de `routes/shares.ts`: links de compartilhamento (senha argon2 + sessão JWT de 24 h).
use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{engine::general_purpose::STANDARD_NO_PAD, Engine};
use chrono::{DateTime, Duration, Utc};
use jsonwebtoken::{
    decode, encode, Algorithm as JwtAlg, DecodingKey, EncodingKey, Header, Validation,
};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    money::auth::AuthUser,
    money::error::{AppError, AppResult},
    money::services::corpo::tipado_ou_vazio,
    money::validate::ValidJson,
    state::AppState,
};

/// Rota autenticada: cria o link (`POST /api/money/shares`).
pub fn router() -> Router<AppState> {
    Router::new().route("/", post(criar))
}

/// Rotas públicas do link compartilhado (`/api/money/public/shares/...`): o segredo é o token + senha.
pub fn public_router() -> Router<AppState> {
    Router::new()
        .route("/{token}/verify", post(verificar))
        .route("/{token}/transactions", get(transacoes))
        .route("/{token}/transactions/{id}/receipt", get(comprovante))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CriarBody {
    #[serde(default)]
    category_id: Option<Uuid>,
    /// Validade do link em horas (1 a 720); sem o campo, 24 h.
    #[serde(default)]
    expires_in_hours: Option<i64>,
}

const HORAS_PADRAO: i64 = 24;
const HORAS_MAXIMO: i64 = 24 * 30;

fn hex_aleatorio<const N: usize>() -> String {
    let mut b = [0u8; N];
    rand::thread_rng().fill_bytes(&mut b);
    hex::encode(b)
}

/// Mesmos parâmetros padrão do pacote `argon2` do Node (argon2id, m=64 MiB, t=3, p=4).
fn argon() -> Result<Argon2<'static>, argon2::Error> {
    Ok(Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(65536, 3, 4, None)?,
    ))
}

async fn criar(
    State(st): State<AppState>,
    user: AuthUser,
    body: Bytes,
) -> AppResult<(StatusCode, Json<Value>)> {
    let b: CriarBody = tipado_ou_vazio(&body)?;
    let horas = b.expires_in_hours.unwrap_or(HORAS_PADRAO);
    if !(1..=HORAS_MAXIMO).contains(&horas) {
        return Err(AppError::code(StatusCode::BAD_REQUEST, "invalid_expiration"));
    }
    let token = hex_aleatorio::<32>();
    let senha = hex_aleatorio::<6>();
    let senha_hash = {
        let s = senha.clone();
        tokio::task::spawn_blocking(move || -> anyhow::Result<String> {
            let sal = SaltString::generate(&mut OsRng);
            let h = argon()
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .hash_password(s.as_bytes(), &sal)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(h.to_string())
        })
        .await??
    };
    let expira = Utc::now() + Duration::hours(horas);
    sqlx::query("insert into money_shared_links (loginhub_id, category_id, token, password_hash, expires_at) values ($1, $2, $3, $4, $5)")
        .bind(user.loginhub_id)
        .bind(b.category_id)
        .bind(&token)
        .bind(senha_hash)
        .bind(expira)
        .execute(&st.db)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "token": token, "password": senha, "expiresAt": iso(expira) })),
    ))
}

#[derive(Deserialize)]
struct VerificarBody {
    password: String,
}

#[derive(FromRow)]
struct Link {
    loginhub_id: i32,
    category_id: Option<Uuid>,
    password_hash: String,
}

async fn link_valido(st: &AppState, token: &str) -> AppResult<Option<Link>> {
    Ok(sqlx::query_as("select loginhub_id, category_id, password_hash from money_shared_links where token = $1 and expires_at > now()")
        .bind(token)
        .fetch_optional(&st.db)
        .await?)
}

fn nao_achado_ou_expirado() -> AppError {
    AppError::code(StatusCode::NOT_FOUND, "not_found_or_expired")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sessao<'a> {
    sub: i32,
    share_token: &'a str,
    category_id: Option<Uuid>,
    iat: i64,
    exp: i64,
}

async fn verificar(
    State(st): State<AppState>,
    Path(token): Path<String>,
    ValidJson(b): ValidJson<VerificarBody>,
) -> AppResult<Json<Value>> {
    let link = link_valido(&st, &token)
        .await?
        .ok_or_else(nao_achado_ou_expirado)?;
    let hash = link.password_hash.clone();
    let senha = b.password;
    let ok = tokio::task::spawn_blocking(move || {
        PasswordHash::new(&hash)
            .ok()
            .map(|h| {
                Argon2::default()
                    .verify_password(senha.as_bytes(), &h)
                    .is_ok()
            })
            .unwrap_or(false)
    })
    .await?;
    if !ok {
        return Err(AppError::code(StatusCode::UNAUTHORIZED, "invalid_password"));
    }
    let agora = Utc::now().timestamp();
    let claims = Sessao {
        sub: link.loginhub_id,
        share_token: &token,
        category_id: link.category_id,
        iat: agora,
        exp: agora + 24 * 3600,
    };
    let jwt = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(st.config.jwt_secret.as_bytes()),
    )?;
    Ok(Json(json!({ "token": jwt })))
}

/// Confere o `Bearer` da sessão do link: 401 sem/ruim, 403 se o link do token for outro.
fn checar_sessao(st: &AppState, headers: &HeaderMap, token: &str) -> AppResult<()> {
    let nao = || AppError::code(StatusCode::UNAUTHORIZED, "unauthorized");
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(nao)?;
    if !auth.starts_with("Bearer ") {
        return Err(nao());
    }
    let jwt = auth
        .split(' ')
        .nth(1)
        .filter(|s| !s.is_empty())
        .ok_or_else(nao)?;
    let mut v = Validation::new(JwtAlg::HS256);
    v.leeway = 0;
    v.required_spec_claims.clear();
    v.validate_aud = false;
    let payload = decode::<Value>(
        jwt,
        &DecodingKey::from_secret(st.config.jwt_secret.as_bytes()),
        &v,
    )
    .map_err(|_| nao())?
    .claims;
    if payload.get("shareToken").and_then(Value::as_str) != Some(token) {
        return Err(AppError::forbidden("forbidden"));
    }
    Ok(())
}

#[derive(FromRow)]
struct LinhaTx {
    id: Uuid,
    description: String,
    amount: String,
    r#type: String,
    status: String,
    occurred_at: DateTime<Utc>,
    category_id: Uuid,
    account_id: Option<Uuid>,
    created_at: DateTime<Utc>,
    has_receipt: bool,
    cat_name: Option<String>,
    cat_color: Option<String>,
    cat_type: Option<String>,
    acc_name: Option<String>,
    acc_type: Option<String>,
    acc_icon: Option<String>,
    acc_bank: Option<String>,
}

fn iso(d: DateTime<Utc>) -> String {
    d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

impl LinhaTx {
    fn json(self) -> Value {
        let categoria = self
            .cat_name
            .map(|n| json!({ "name": n, "color": self.cat_color, "type": self.cat_type }));
        let conta = self.acc_name.map(|n| json!({ "name": n, "type": self.acc_type, "customIconUrl": self.acc_icon, "bankCode": self.acc_bank }));
        json!({
            "id": self.id, "description": self.description, "amount": self.amount, "type": self.r#type, "status": self.status,
            "occurredAt": iso(self.occurred_at), "categoryId": self.category_id, "accountId": self.account_id,
            "createdAt": iso(self.created_at), "category": categoria, "account": conta, "hasReceipt": self.has_receipt,
        })
    }
}

async fn transacoes(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(token): Path<String>,
) -> AppResult<Json<Vec<Value>>> {
    checar_sessao(&st, &headers, &token)?;
    let link = link_valido(&st, &token)
        .await?
        .ok_or_else(nao_achado_ou_expirado)?;
    let rows: Vec<LinhaTx> = sqlx::query_as(
        "select t.id, t.description, t.amount::text as amount, t.type::text as type, t.status::text as status, t.occurred_at,
                t.category_id, t.account_id, t.created_at, coalesce(t.receipt_base64 <> '', false) as has_receipt,
                c.name as cat_name, c.color as cat_color, c.type::text as cat_type,
                a.name as acc_name, a.type::text as acc_type, a.custom_icon_url as acc_icon, a.bank_code as acc_bank
         from money_transactions t
         left join money_categories c on c.id = t.category_id
         left join money_accounts a on a.id = t.account_id
         where t.loginhub_id = $1 and ($2::uuid is null or t.category_id = $2)
         order by t.occurred_at desc",
    )
    .bind(link.loginhub_id)
    .bind(link.category_id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows.into_iter().map(LinhaTx::json).collect()))
}

/// `Buffer.from(s, 'base64')`: ignora o que não é do alfabeto e aceita sem/com `=`.
fn base64_leniente(s: &str) -> Vec<u8> {
    let limpo: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/'))
        .collect();
    let util = limpo.len() - limpo.len() % 4
        + if limpo.len() % 4 >= 2 {
            limpo.len() % 4
        } else {
            0
        };
    STANDARD_NO_PAD.decode(&limpo[..util]).unwrap_or_default()
}

async fn comprovante(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((token, id)): Path<(String, String)>,
) -> AppResult<Response> {
    checar_sessao(&st, &headers, &token)?;
    let link = link_valido(&st, &token)
        .await?
        .ok_or_else(nao_achado_ou_expirado)?;
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "select receipt_base64, receipt_mime_type from money_transactions
         where id = $1::uuid and loginhub_id = $2 and ($3::uuid is null or category_id = $3)",
    )
    .bind(&id)
    .bind(link.loginhub_id)
    .bind(link.category_id)
    .fetch_optional(&st.db)
    .await?;
    let Some((b64, mime)) =
        row.and_then(|(b, m)| Some((b.filter(|b| !b.is_empty())?, m.filter(|m| !m.is_empty())?)))
    else {
        return Err(AppError::code(StatusCode::NOT_FOUND, "no_receipt"));
    };
    let mut r = base64_leniente(&b64).into_response();
    let ct = HeaderValue::from_str(&mime)?;
    r.headers_mut().insert(header::CONTENT_TYPE, ct);
    r.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    Ok(r)
}
