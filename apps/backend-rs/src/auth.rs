//! Guarda de sessão do LoginHUB (porte do auth-kit `hubAuthServer.ts` + `middleware/auth.ts`).
//!
//! Todo app cliente valida o JWT do hub com o MESMO `JWT_SECRET`. O hub também
//! emite passes de etapa única (`action: 2fa-challenge | 2fa-setup |
//! setup-password`) assinados com esse segredo: eles passam na assinatura, então
//! esta guarda os recusa explicitamente — senão o 2FA não protegeria a API.

use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use serde_json::Value;

use crate::error::ApiError;
use crate::state::{AppState, CachedFloor};
use crate::util::secure_eq;

const FLOOR_TTL: Duration = Duration::from_secs(60);
const FLOOR_ERROR_TTL: Duration = Duration::from_secs(5);

/// Usuário autenticado desta requisição.
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub login_hub_id: i64,
}

impl AuthUser {
    /// Dono das linhas: o `loginhub_id` como texto (as colunas são varchar).
    pub fn owner_id(&self) -> String {
        self.login_hub_id.to_string()
    }
}

#[derive(Debug, Deserialize)]
pub struct HubSession {
    pub sub: Option<Value>,
    pub email: Option<String>,
    pub app_id: Option<Value>,
    pub action: Option<Value>,
    pub iat: Option<i64>,
}

#[derive(Debug)]
pub struct HubAuthError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: &'static str,
}

impl HubAuthError {
    const fn new(status: StatusCode, code: &'static str, message: &'static str) -> Self {
        Self { status, code, message }
    }
}

fn value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        _ => true,
    }
}

/// Valida assinatura, expiração, `action` e tenant. Local: sem rede.
pub fn verify_hub_token(token: &str, secret: &str, app_id: i64) -> Result<HubSession, HubAuthError> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.leeway = 0;
    validation.required_spec_claims.clear();
    validation.validate_aud = false;

    let data = jsonwebtoken::decode::<HubSession>(token, &DecodingKey::from_secret(secret.as_bytes()), &validation)
        .map_err(|e| match e.kind() {
            ErrorKind::ExpiredSignature => HubAuthError::new(
                StatusCode::UNAUTHORIZED,
                "TOKEN_EXPIRADO",
                "Sessão expirada. Faça login novamente.",
            ),
            _ => HubAuthError::new(StatusCode::UNAUTHORIZED, "TOKEN_INVALIDO", "Token inválido."),
        })?;
    let payload = data.claims;

    if payload.action.as_ref().is_some_and(truthy) {
        return Err(HubAuthError::new(
            StatusCode::UNAUTHORIZED,
            "TOKEN_NAO_E_SESSAO",
            "Este token serve a uma etapa do login, não à sessão. Conclua o login.",
        ));
    }

    if !payload.sub.as_ref().is_some_and(truthy) {
        return Err(HubAuthError::new(
            StatusCode::UNAUTHORIZED,
            "TOKEN_INVALIDO",
            "Token sem identificação de usuário.",
        ));
    }

    let do_token = payload.app_id.as_ref().and_then(value_to_string);
    if do_token.as_deref() != Some(app_id.to_string().as_str()) {
        return Err(HubAuthError::new(
            StatusCode::FORBIDDEN,
            "TENANT_INVALIDO",
            "Este acesso não pertence a este sistema.",
        ));
    }

    Ok(payload)
}

/// Extrai o Bearer do header; `None` se ausente ou malformado.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let header = headers.get(axum::http::header::AUTHORIZATION)?.to_str().ok()?;
    let token = header.strip_prefix("Bearer ")?.trim();
    (!token.is_empty()).then_some(token)
}

/// A chamada chegou pela borda pública (nginx do frontend)? Ele sempre carimba
/// `X-Forwarded-For`/`X-Real-IP`; chamadores internos de serviço não trazem.
pub fn came_from_public_edge(headers: &HeaderMap) -> bool {
    headers.contains_key("x-forwarded-for") || headers.contains_key("x-real-ip")
}

/// A sessão foi revogada depois de emitida (2FA ativado, reset administrativo)?
/// Falha ABERTA se o hub não responder — decisão herdada do auth-kit.
async fn session_revoked(state: &AppState, token: &str, sub: &str, iat: Option<i64>) -> bool {
    let Some(iat) = iat else { return false };

    let cached = {
        let map = state.floors.lock().unwrap_or_else(|p| p.into_inner());
        map.get(sub).copied()
    };
    let floor = match cached {
        Some(c) if c.expires > Instant::now() => c.floor,
        _ => fetch_floor(state, token, sub).await,
    };
    floor.is_some_and(|f| iat < f)
}

async fn fetch_floor(state: &AppState, token: &str, sub: &str) -> Option<i64> {
    let base = state.config.loginhub_api_url.trim_end_matches('/');
    let result = async {
        let res = state
            .http
            .get(format!("{base}/auth/session-floor"))
            .bearer_auth(token)
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            return None;
        }
        let body: Value = res.json().await.ok()?;
        Some(
            body.get("piso")
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.timestamp()),
        )
    }
    .await;

    let (floor, ttl) = match result {
        Some(floor) => (floor, FLOOR_TTL),
        None => (None, FLOOR_ERROR_TTL),
    };
    let mut map = state.floors.lock().unwrap_or_else(|p| p.into_inner());
    if map.len() > 5000 {
        map.retain(|_, c| c.expires > Instant::now());
    }
    map.insert(sub.to_string(), CachedFloor { floor, expires: Instant::now() + ttl });
    floor
}

fn hub_error(e: HubAuthError) -> ApiError {
    ApiError::with_message(e.status, e.code, e.message)
}

/// Autentica a requisição e garante a linha de `user_settings`.
///
/// Duas identidades aceitas: (1) JWT do LoginHub; (2) bot confiável com
/// `x-api-key` + `x-user-id` (LEGADO, atrás de `ALLOW_LEGACY_BOT_DELEGATION`).
pub async fn require_auth(State(state): State<AppState>, mut req: Request, next: Next) -> Result<Response, ApiError> {
    let cfg = &state.config;
    let headers = req.headers();

    let user = 'auth: {
        if cfg.allow_legacy_bot_delegation {
            if let (Some(key), Some(expected)) =
                (headers.get("x-api-key").and_then(|v| v.to_str().ok()), cfg.bot_service_key.as_deref())
            {
                if secure_eq(key, expected) {
                    if came_from_public_edge(headers) && !cfg.trust_edge_service_key {
                        return Err(ApiError::unauthorized());
                    }
                    let id = headers
                        .get("x-user-id")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<i64>().ok())
                        .ok_or_else(ApiError::unauthorized)?;
                    break 'auth AuthUser { login_hub_id: id };
                }
            }
        }

        let token = bearer(headers).ok_or_else(ApiError::unauthorized)?.to_string();
        let payload = verify_hub_token(&token, &cfg.jwt_secret, cfg.loginhub_app_id).map_err(hub_error)?;

        let sub = payload.sub.as_ref().and_then(value_to_string).ok_or_else(ApiError::unauthorized)?;
        if payload.email.as_deref().unwrap_or("").is_empty() {
            return Err(ApiError::unauthorized());
        }
        if session_revoked(&state, &token, &sub, payload.iat).await {
            return Err(ApiError::with_message(
                StatusCode::UNAUTHORIZED,
                "SESSAO_REVOGADA",
                "Sua sessao foi encerrada. Entre novamente.",
            ));
        }
        let login_hub_id = sub.parse::<i64>().map_err(|_| ApiError::unauthorized())?;
        AuthUser { login_hub_id }
    };

    // Cria `user_settings` na primeira vez que a conta aparece.
    sqlx::query("INSERT INTO user_settings (loginhub_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(i32::try_from(user.login_hub_id).map_err(|_| ApiError::unauthorized())?)
        .execute(&state.db)
        .await?;

    req.extensions_mut().insert(user);
    Ok(next.run(req).await)
}

const DONO_2FA_TTL: Duration = Duration::from_secs(60);
const HERMES_LIMITE_POR_MIN: usize = 20;

/// Piso de sessão SEM cache e falhando FECHADO: `None` = o hub não respondeu (quem chama nega).
async fn piso_estrito(state: &AppState, token: &str) -> Option<Option<i64>> {
    let base = state.config.loginhub_api_url.trim_end_matches('/');
    let res = state
        .http
        .get(format!("{base}/auth/session-floor"))
        .bearer_auth(token)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let body: Value = res.json().await.ok()?;
    Some(
        body.get("piso")
            .and_then(Value::as_str)
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.timestamp()),
    )
}

/// O 2FA da conta está ativo? Confirmação positiva vale 60 s; hub fora do ar ou resposta estranha = não.
async fn segundo_fator_ativo(state: &AppState, token: &str) -> bool {
    {
        let ate = state.hermes_2fa_ate.lock().unwrap_or_else(|p| p.into_inner());
        if ate.is_some_and(|t| t > Instant::now()) {
            return true;
        }
    }
    let base = state.config.loginhub_api_url.trim_end_matches('/');
    let ativo = async {
        let res = state
            .http
            .get(format!("{base}/auth/2fa/status"))
            .bearer_auth(token)
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .ok()?;
        if !res.status().is_success() {
            return None;
        }
        let body: Value = res.json().await.ok()?;
        body.get("ativo").and_then(Value::as_bool)
    }
    .await
    .unwrap_or(false);
    let mut ate = state.hermes_2fa_ate.lock().unwrap_or_else(|p| p.into_inner());
    *ate = ativo.then(|| Instant::now() + DONO_2FA_TTL);
    ativo
}

fn limite_hermes_estourado(state: &AppState) -> bool {
    let agora = Instant::now();
    let mut v = state.hermes_chamadas.lock().unwrap_or_else(|p| p.into_inner());
    v.retain(|t| agora.duration_since(*t) < Duration::from_secs(60));
    if v.len() >= HERMES_LIMITE_POR_MIN {
        return true;
    }
    v.push(agora);
    false
}

/// Guarda da rota `/api/hermes/*`: o Hermes tem poder de servidor, então a trava é própria e mais estreita que a
/// `require_auth`. Só JWT do hub (nunca `x-api-key` do bot), só o dono, 2FA ativo, revogação falhando FECHADA.
/// Quem não é o dono recebe 404 (a rota "não existe"); token de outro app ou hub fora do ar, 401.
pub async fn require_dono(State(state): State<AppState>, mut req: Request, next: Next) -> Result<Response, ApiError> {
    let cfg = &state.config;
    let Some(dono) = cfg.hermes_dono_id.filter(|_| cfg.hermes_api_key.is_some()) else {
        return Err(ApiError::not_found());
    };
    let token = bearer(req.headers()).ok_or_else(ApiError::unauthorized)?.to_string();
    let payload = verify_hub_token(&token, &cfg.jwt_secret, cfg.loginhub_app_id)
        .map_err(|e| ApiError::with_message(StatusCode::UNAUTHORIZED, e.code, e.message))?;
    let sub = payload.sub.as_ref().and_then(value_to_string).ok_or_else(ApiError::unauthorized)?;
    let login_hub_id = sub.parse::<i64>().map_err(|_| ApiError::unauthorized())?;
    if login_hub_id != dono {
        return Err(ApiError::not_found());
    }
    let Some(iat) = payload.iat else { return Err(ApiError::unauthorized()) };
    match piso_estrito(&state, &token).await {
        Some(piso) if piso.is_none_or(|f| iat >= f) => {}
        Some(_) => {
            return Err(ApiError::with_message(
                StatusCode::UNAUTHORIZED,
                "SESSAO_REVOGADA",
                "Sua sessao foi encerrada. Entre novamente.",
            ))
        }
        None => {
            return Err(ApiError::with_message(
                StatusCode::UNAUTHORIZED,
                "HUB_INDISPONIVEL",
                "Não foi possível confirmar a sessão. Tente de novo.",
            ))
        }
    }
    if !segundo_fator_ativo(&state, &token).await {
        return Err(ApiError::not_found());
    }
    if limite_hermes_estourado(&state) {
        return Err(ApiError::with_message(StatusCode::TOO_MANY_REQUESTS, "LIMITE", "Muitas mensagens seguidas. Aguarde um minuto."));
    }
    req.extensions_mut().insert(AuthUser { login_hub_id });
    Ok(next.run(req).await)
}

/// Guarda das rotas `/bot/*`: o bot apresenta a chave de serviço compartilhada.
pub async fn require_bot_key(State(state): State<AppState>, req: Request, next: Next) -> Result<Response, ApiError> {
    let cfg = &state.config;
    if came_from_public_edge(req.headers()) && !cfg.trust_edge_service_key {
        return Err(ApiError::unauthorized());
    }
    let ok = match (
        req.headers().get("x-api-key").and_then(|v| v.to_str().ok()),
        cfg.bot_service_key.as_deref(),
    ) {
        (Some(key), Some(expected)) => secure_eq(key, expected),
        _ => false,
    };
    if !ok {
        return Err(ApiError::unauthorized());
    }
    Ok(next.run(req).await)
}

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut axum::http::request::Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<AuthUser>().cloned().ok_or_else(ApiError::unauthorized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{encode, EncodingKey, Header};
    use serde_json::json;

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    fn token(claims: Value) -> String {
        encode(&Header::default(), &claims, &EncodingKey::from_secret(SECRET.as_bytes())).unwrap()
    }

    fn now() -> i64 {
        chrono::Utc::now().timestamp()
    }

    #[test]
    fn accepts_valid_session() {
        let t = token(json!({"sub":"7","email":"a@b.c","app_id":4,"iat":now(),"exp":now()+3600}));
        assert!(verify_hub_token(&t, SECRET, 4).is_ok());
    }

    #[test]
    fn accepts_string_app_id() {
        let t = token(json!({"sub":"7","email":"a@b.c","app_id":"4","exp":now()+3600}));
        assert!(verify_hub_token(&t, SECRET, 4).is_ok());
    }

    #[test]
    fn rejects_step_tokens() {
        let t = token(json!({"sub":"7","email":"a@b.c","app_id":4,"action":"2fa-setup","exp":now()+300}));
        assert_eq!(verify_hub_token(&t, SECRET, 4).unwrap_err().code, "TOKEN_NAO_E_SESSAO");
    }

    #[test]
    fn rejects_other_tenant() {
        let t = token(json!({"sub":"7","email":"a@b.c","app_id":9,"exp":now()+3600}));
        let e = verify_hub_token(&t, SECRET, 4).unwrap_err();
        assert_eq!((e.status, e.code), (StatusCode::FORBIDDEN, "TENANT_INVALIDO"));
    }

    #[test]
    fn rejects_expired_and_forged() {
        let expired = token(json!({"sub":"7","app_id":4,"exp":now()-10}));
        assert_eq!(verify_hub_token(&expired, SECRET, 4).unwrap_err().code, "TOKEN_EXPIRADO");
        let forged = encode(
            &Header::default(),
            &json!({"sub":"7","app_id":4,"exp":now()+3600}),
            &EncodingKey::from_secret(b"outro-segredo-outro-segredo-outro"),
        )
        .unwrap();
        assert_eq!(verify_hub_token(&forged, SECRET, 4).unwrap_err().code, "TOKEN_INVALIDO");
    }

    #[test]
    fn rejects_missing_sub() {
        let t = token(json!({"app_id":4,"exp":now()+3600}));
        assert_eq!(verify_hub_token(&t, SECRET, 4).unwrap_err().code, "TOKEN_INVALIDO");
    }
}
