//! TodoAPP backend: Axum + SQLx + PostgreSQL.

pub mod auth;
pub mod calendar;
pub mod config;
pub mod error;
pub mod ics;
pub mod mail;
pub mod mail_models;
pub mod models;
pub mod modulos;
pub mod money;
pub mod notes_models;
pub mod notes_reminders;
pub mod push;
pub mod routes;
pub mod state;
pub mod sync;
pub mod util;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderName, HeaderValue, Method};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

use crate::config::CorsOrigin;
use crate::state::AppState;

/// Versão do build, injetada pelo docker-compose a partir do arquivo VERSION. O
/// front compara este par com o que ficou congelado no bundle dele para saber que
/// saiu deploy novo.
async fn health(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "ok": true, "version": st.config.app_version, "buildDate": st.config.app_build_date }))
}

fn cors(state: &AppState) -> CorsLayer {
    let layer = CorsLayer::new()
        .allow_methods([Method::GET, Method::HEAD, Method::PUT, Method::PATCH, Method::POST, Method::DELETE])
        .allow_headers(tower_http::cors::AllowHeaders::mirror_request());
    match &state.config.cors_origin {
        CorsOrigin::Any => layer.allow_origin(AllowOrigin::any()),
        CorsOrigin::List(list) => layer
            .allow_origin(list.iter().filter_map(|o| HeaderValue::from_str(o).ok()).collect::<Vec<_>>())
            .allow_credentials(true),
    }
}

fn security_header(name: &'static str, value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::overriding(HeaderName::from_static(name), HeaderValue::from_static(value))
}

pub fn build_app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .nest("/api", routes::api_router(&state))
        .layer(DefaultBodyLimit::max(10 * 1024 * 1024))
        .layer(cors(&state))
        .layer(security_header("x-content-type-options", "nosniff"))
        .layer(security_header("x-frame-options", "SAMEORIGIN"))
        .layer(security_header("referrer-policy", "no-referrer"))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
