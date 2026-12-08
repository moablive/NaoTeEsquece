//! Módulos contratados por conta. Fonte única da trava: a API (middleware `exigir`), o app
//! (`GET /api/user/modulos`) e o bot (lê a mesma tabela `user_modulos`).
//!
//! `tarefas` cobre tarefas, agenda e kanban (um módulo só, como na página de venda).

use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::util::ValidJson;

pub const TODOS: [&str; 4] = ["tarefas", "notas", "email", "dinheiro"];

/// Módulos que valem agora: conta ativa e dentro do prazo. Sem linha = nenhum.
pub async fn do_usuario(db: &PgPool, loginhub_id: i64) -> Result<Vec<String>, sqlx::Error> {
    let linha: Option<(Vec<String>,)> = sqlx::query_as(
        "SELECT modulos FROM user_modulos WHERE loginhub_id = $1 AND ativo AND (ate IS NULL OR ate > now())",
    )
    .bind(i32::try_from(loginhub_id).unwrap_or(i32::MAX))
    .fetch_optional(db)
    .await?;
    Ok(linha.map(|(m,)| m).unwrap_or_default())
}

/// Trava de rota: `from_fn_with_state((state, "notas"), exigir)`. Roda depois da guarda de sessão;
/// requisição sem usuário na sessão (consumidor de serviço do financeiro) segue para o extrator da rota.
pub async fn exigir(
    State((st, modulo)): State<(AppState, &'static str)>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if let Some(u) = req.extensions().get::<AuthUser>() {
        if !do_usuario(&st.db, u.login_hub_id).await?.iter().any(|m| m == modulo) {
            return Err(ApiError::with_message(
                StatusCode::FORBIDDEN,
                "MODULO_NAO_CONTRATADO",
                &format!("O módulo \"{modulo}\" não está no seu plano."),
            ));
        }
    }
    Ok(next.run(req).await)
}

/// `GET /api/user/modulos`: o app esconde as telas que não estão aqui.
pub fn user_router() -> Router<AppState> {
    Router::new().route("/modulos", get(meus))
}

async fn meus(State(st): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "modulos": do_usuario(&st.db, user.login_hub_id).await? })))
}

/// `PUT /api/bot/modulos/{loginhub_id}` (chave de serviço): ponto de entrada para o LoginHUB/venda
/// liberar, trocar ou cancelar o plano de uma conta.
pub fn admin_router() -> Router<AppState> {
    Router::new().route("/modulos/{id}", put(definir).get(consultar))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Definir {
    modulos: Vec<String>,
    #[serde(default = "mais_um")]
    ativo: bool,
    ate: Option<chrono::DateTime<chrono::Utc>>,
    origem: Option<String>,
}

fn mais_um() -> bool {
    true
}

async fn definir(
    State(st): State<AppState>,
    Path(id): Path<i32>,
    ValidJson(b): ValidJson<Definir>,
) -> ApiResult<Json<Value>> {
    if let Some(m) = b.modulos.iter().find(|m| !TODOS.contains(&m.as_str())) {
        return Err(ApiError::bad_request(format!("módulo desconhecido: {m}")));
    }
    sqlx::query(
        "INSERT INTO user_modulos (loginhub_id, modulos, ativo, ate, origem, updated_at) VALUES ($1,$2,$3,$4,$5,now()) \
         ON CONFLICT (loginhub_id) DO UPDATE SET modulos = $2, ativo = $3, ate = $4, origem = $5, updated_at = now()",
    )
    .bind(id)
    .bind(&b.modulos)
    .bind(b.ativo)
    .bind(b.ate)
    .bind(b.origem.as_deref().unwrap_or("hub").chars().take(20).collect::<String>())
    .execute(&st.db)
    .await?;
    consultar(State(st), Path(id)).await
}

async fn consultar(State(st): State<AppState>, Path(id): Path<i32>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "loginhubId": id, "modulos": do_usuario(&st.db, i64::from(id)).await? })))
}
