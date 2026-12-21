//! Conversa com o Hermes do app (perfil `naoteesquece`), só para o dono. O navegador nunca fala com o gateway: este
//! módulo é o único cliente, pela rede `hermes_naoteesquece`, com a chave que mora só no `.env` do backend. A guarda
//! `auth::require_dono` cobre tudo (dono, 2FA, sessão não revogada, limite por minuto). Histórico e memória ficam no
//! Hermes; aqui só se registra a contagem de tokens em `hermes_uso`.

use std::time::Duration;

use axum::extract::{Path, State};
use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const TIMEOUT_CONVERSA: Duration = Duration::from_secs(300);
const TIMEOUT_CURTO: Duration = Duration::from_secs(10);
const MENSAGEM_MAX: usize = 8000;
const CORPO_MAX: usize = 64 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/ping", get(ping))
        .route("/conversa", post(conversa))
        .route("/sessoes", get(sessoes))
        .route("/sessoes/{id}", delete(apagar_sessao))
        .layer(DefaultBodyLimit::max(CORPO_MAX))
}

#[derive(Deserialize)]
struct Conversa {
    mensagem: String,
    #[serde(default)]
    sessao: Option<String>,
}

/// Id de sessão do Hermes: curto e sem nada que vire caminho ou cabeçalho estranho.
fn sessao_valida(s: &str) -> bool {
    (1..=80).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn chave(st: &AppState) -> ApiResult<&str> {
    st.config.hermes_api_key.as_deref().ok_or_else(ApiError::not_found)
}

/// A API de sessões fica na raiz do gateway; a de chat, sob `/v1`.
fn raiz(st: &AppState) -> &str {
    st.config.hermes_base_url.trim_end_matches("/v1")
}

fn indisponivel(e: impl std::fmt::Display) -> ApiError {
    tracing::warn!(erro = %e, "hermes indisponível");
    ApiError::with_message(axum::http::StatusCode::BAD_GATEWAY, "HERMES_INDISPONIVEL", "O Hermes não respondeu. Tente de novo.")
}

async fn ping() -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn conversa(
    State(st): State<AppState>,
    Extension(user): Extension<AuthUser>,
    Json(b): Json<Conversa>,
) -> ApiResult<Json<Value>> {
    let mensagem = b.mensagem.trim();
    if mensagem.is_empty() || mensagem.chars().count() > MENSAGEM_MAX {
        return Err(ApiError::bad_request(format!("a mensagem deve ter de 1 a {MENSAGEM_MAX} caracteres")));
    }
    if b.sessao.as_deref().is_some_and(|s| !sessao_valida(s)) {
        return Err(ApiError::bad_request("sessão inválida"));
    }
    let mut req = st
        .http
        .post(format!("{}/chat/completions", st.config.hermes_base_url))
        .bearer_auth(chave(&st)?)
        .timeout(TIMEOUT_CONVERSA)
        .json(&json!({
            "model": st.config.hermes_model,
            "stream": false,
            "messages": [{ "role": "user", "content": mensagem }],
        }));
    if let Some(s) = &b.sessao {
        req = req.header("X-Hermes-Session-Id", s);
    }
    let res = req.send().await.map_err(indisponivel)?;
    if !res.status().is_success() {
        return Err(indisponivel(format!("status {}", res.status())));
    }
    let sessao = res
        .headers()
        .get("X-Hermes-Session-Id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| sessao_valida(s))
        .map(str::to_string)
        .or(b.sessao);
    let corpo: Value = res.json().await.map_err(indisponivel)?;
    let resposta = corpo["choices"][0]["message"]["content"].as_str().unwrap_or_default().to_string();
    let tokens = |k: &str| i32::try_from(corpo["usage"][k].as_i64().unwrap_or(0)).unwrap_or(0);
    // O registro de uso não pode derrubar uma resposta que já foi paga.
    if let Err(e) = sqlx::query(
        "INSERT INTO hermes_uso (user_id, sessao, prompt_tokens, completion_tokens) VALUES ($1, $2, $3, $4)",
    )
    .bind(user.owner_id())
    .bind(&sessao)
    .bind(tokens("prompt_tokens"))
    .bind(tokens("completion_tokens"))
    .execute(&st.db)
    .await
    {
        tracing::warn!(erro = %e, "falha ao registrar hermes_uso");
    }
    Ok(Json(json!({ "sessao": sessao, "resposta": resposta })))
}

async fn sessoes(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    let res = st
        .http
        .get(format!("{}/api/sessions", raiz(&st)))
        .bearer_auth(chave(&st)?)
        .timeout(TIMEOUT_CURTO)
        .send()
        .await
        .map_err(indisponivel)?;
    if !res.status().is_success() {
        return Err(indisponivel(format!("status {}", res.status())));
    }
    Ok(Json(res.json().await.map_err(indisponivel)?))
}

async fn apagar_sessao(State(st): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    if !sessao_valida(&id) {
        return Err(ApiError::bad_request("sessão inválida"));
    }
    let res = st
        .http
        .delete(format!("{}/api/sessions/{id}", raiz(&st)))
        .bearer_auth(chave(&st)?)
        .timeout(TIMEOUT_CURTO)
        .send()
        .await
        .map_err(indisponivel)?;
    if !res.status().is_success() {
        return Err(indisponivel(format!("status {}", res.status())));
    }
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    //! Precisam de Postgres: `DATABASE_URL=postgres://… cargo test hermes -- --ignored`. O hub e o Hermes são
    //! servidores falsos em portas locais; a rota é montada pelo `api_router` de verdade (inclui o registro condicional).
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::response::IntoResponse;
    use axum::routing::{get, post};
    use axum::Router;
    use jsonwebtoken::{encode, EncodingKey, Header};
    use sqlx::PgPool;
    use tower::ServiceExt;

    use super::*;
    use crate::sync::tests::estado;

    const SEGREDO: &str = "0123456789abcdef0123456789abcdef";
    const DONO: i64 = 95;
    const CHAVE: &str = "chave-de-teste-do-hermes";

    async fn servir(app: Router) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        url
    }

    /// Hub falso: piso sem revogação e 2FA conforme a bandeira.
    async fn hub(dois_fatores: Arc<AtomicBool>) -> String {
        servir(
            Router::new()
                .route("/auth/session-floor", get(|| async { Json(json!({ "piso": null })) }))
                .route(
                    "/auth/2fa/status",
                    get(move || {
                        let a = dois_fatores.load(Ordering::SeqCst);
                        async move { Json(json!({ "ativo": a })) }
                    }),
                ),
        )
        .await
    }

    /// Hermes falso: só responde com a chave certa.
    async fn hermes() -> String {
        servir(Router::new().route(
            "/v1/chat/completions",
            post(|h: axum::http::HeaderMap| async move {
                let ok = h.get("authorization").and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {CHAVE}"));
                if !ok {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                (
                    [("X-Hermes-Session-Id", "sessao-1")],
                    Json(json!({ "choices": [{ "message": { "content": "oi" } }], "usage": { "prompt_tokens": 3, "completion_tokens": 2 } })),
                )
                    .into_response()
            }),
        ))
        .await
    }

    fn token(sub: i64, app_id: i64) -> String {
        let agora = chrono::Utc::now().timestamp();
        let claims = json!({ "sub": sub.to_string(), "email": "a@b.c", "app_id": app_id, "iat": agora, "exp": agora + 3600 });
        encode(&Header::default(), &claims, &EncodingKey::from_secret(SEGREDO.as_bytes())).unwrap()
    }

    async fn montar(db: PgPool, hub_url: String, hermes_url: String, dono: Option<i64>) -> Router {
        let base = estado(db);
        let mut cfg = (*base.config).clone();
        cfg.loginhub_api_url = hub_url;
        cfg.hermes_base_url = format!("{hermes_url}/v1");
        cfg.hermes_api_key = Some(CHAVE.into());
        cfg.hermes_dono_id = dono;
        let st = AppState { config: Arc::new(cfg), ..base };
        crate::routes::api_router(&st).with_state(st)
    }

    async fn chamar(app: &Router, metodo: &str, caminho: &str, bearer: Option<String>, extra: &[(&str, &str)]) -> StatusCode {
        let mut b = Request::builder().method(metodo).uri(caminho).header("content-type", "application/json");
        if let Some(t) = bearer {
            b = b.header("authorization", format!("Bearer {t}"));
        }
        for (k, v) in extra {
            b = b.header(*k, *v);
        }
        let corpo = if metodo == "POST" { Body::from(r#"{"mensagem":"oi"}"#) } else { Body::empty() };
        app.clone().oneshot(b.body(corpo).unwrap()).await.unwrap().status()
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore]
    async fn dono_com_2fa_conversa_e_o_uso_e_registrado(db: PgPool) {
        let app = montar(db.clone(), hub(Arc::new(AtomicBool::new(true))).await, hermes().await, Some(DONO)).await;
        assert_eq!(chamar(&app, "GET", "/hermes/ping", Some(token(DONO, 4)), &[]).await, StatusCode::OK);
        let req = Request::builder()
            .method("POST")
            .uri("/hermes/conversa")
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {}", token(DONO, 4)))
            .body(Body::from(r#"{"mensagem":"oi"}"#))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        let v: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["resposta"], "oi");
        assert_eq!(v["sessao"], "sessao-1");
        let (p, c): (i32, i32) = sqlx::query_as("SELECT prompt_tokens, completion_tokens FROM hermes_uso WHERE user_id = '95'")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!((p, c), (3, 2));
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore]
    async fn outro_usuario_do_app_recebe_404(db: PgPool) {
        let app = montar(db, hub(Arc::new(AtomicBool::new(true))).await, hermes().await, Some(DONO)).await;
        assert_eq!(chamar(&app, "GET", "/hermes/ping", Some(token(7, 4)), &[]).await, StatusCode::NOT_FOUND);
        assert_eq!(chamar(&app, "POST", "/hermes/conversa", Some(token(7, 4)), &[]).await, StatusCode::NOT_FOUND);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore]
    async fn token_de_outro_app_recebe_401(db: PgPool) {
        let app = montar(db, hub(Arc::new(AtomicBool::new(true))).await, hermes().await, Some(DONO)).await;
        assert_eq!(chamar(&app, "GET", "/hermes/ping", Some(token(DONO, 9)), &[]).await, StatusCode::UNAUTHORIZED);
        assert_eq!(chamar(&app, "GET", "/hermes/ping", None, &[]).await, StatusCode::UNAUTHORIZED);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore]
    async fn sem_2fa_recebe_404(db: PgPool) {
        let app = montar(db, hub(Arc::new(AtomicBool::new(false))).await, hermes().await, Some(DONO)).await;
        assert_eq!(chamar(&app, "GET", "/hermes/ping", Some(token(DONO, 4)), &[]).await, StatusCode::NOT_FOUND);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore]
    async fn chave_do_bot_com_id_do_dono_nao_entra(db: PgPool) {
        let app = montar(db, hub(Arc::new(AtomicBool::new(true))).await, hermes().await, Some(DONO)).await;
        let st = chamar(&app, "GET", "/hermes/ping", None, &[("x-api-key", "qualquer-chave"), ("x-user-id", "95")]).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore]
    async fn hub_fora_do_ar_recebe_401(db: PgPool) {
        // Porta sem ninguém ouvindo: o hub "caiu". A sessão não pode valer por falta de resposta.
        let morta = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", l.local_addr().unwrap())
        };
        let app = montar(db, morta, hermes().await, Some(DONO)).await;
        assert_eq!(chamar(&app, "GET", "/hermes/ping", Some(token(DONO, 4)), &[]).await, StatusCode::UNAUTHORIZED);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore]
    async fn sem_dono_configurado_a_rota_nao_existe(db: PgPool) {
        let app = montar(db, hub(Arc::new(AtomicBool::new(true))).await, hermes().await, None).await;
        // A rota não está registrada: o pedido cai nas guardas comuns do app, que nunca servem o Hermes.
        let st = chamar(&app, "GET", "/hermes/ping", Some(token(DONO, 4)), &[]).await;
        assert!(matches!(st, StatusCode::NOT_FOUND | StatusCode::FORBIDDEN), "status {st}");
    }
}
