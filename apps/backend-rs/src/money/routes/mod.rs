//! Monta as rotas do módulo financeiro. Cada arquivo exporta `router()`.
//!
//! Três grupos, montados em `crate::routes::api_router`:
//! - [`user_router`]: `/api/money/*`, sob a guarda `money::auth::guarda` (sessão do TodoAPP ou consumidor de serviço);
//! - [`public_router`]: `/api/money/public/*`, sem autenticação (link compartilhado e cadastro de cliente);
//! - [`bot_router`]: `/api/bot/money/*`, sob a chave de serviço do bot.
use axum::extract::DefaultBodyLimit;
use axum::middleware::from_fn_with_state;
use axum::Router;

use crate::state::AppState;

pub mod accounts;
pub mod agente;
pub mod auth;
pub mod bot;
pub mod calendar;
pub mod categories;
pub mod clientes;
pub mod dashboard;
pub mod empresas;
pub mod investments;
pub mod loans;
pub mod perfil;
pub mod shares;
pub mod subscriptions;
pub mod transactions;
pub mod users;
pub mod voice_entries;

/// Rotas autenticadas, para aninhar em `/money`.
pub fn user_router(state: &AppState) -> Router<AppState> {
    Router::new()
        .nest("/auth", auth::router())
        .nest("/users", users::router())
        .nest("/categories", categories::router())
        .nest("/accounts", accounts::router())
        .nest("/empresas", empresas::router())
        .nest("/transactions", transactions::router())
        .nest("/subscriptions", subscriptions::router())
        .nest("/investments", investments::router())
        .nest("/loans", loans::router())
        .nest("/dashboard", dashboard::router())
        .nest("/shares", shares::router())
        .nest("/calendar", calendar::router())
        .nest("/agente", agente::router())
        .nest("/perfil", perfil::router())
        .nest("/voice-entries", voice_entries::router())
        // O MoneyAPP aceitava até 30 MB (comprovantes e extratos em base64); o limite global do TodoAPP é 10 MB.
        .layer(DefaultBodyLimit::max(30 * 1024 * 1024))
        .layer(from_fn_with_state((state.clone(), "dinheiro"), crate::modulos::exigir))
        .layer(from_fn_with_state(
            state.clone(),
            crate::money::auth::guarda,
        ))
}

/// Rotas sem sessão: o segredo é o token do link ou o formulário público de assinatura.
pub fn public_router() -> Router<AppState> {
    Router::new()
        .nest("/public/shares", shares::public_router())
        .nest("/public/clientes", clientes::router())
}

/// Rotas do bot do Telegram (a guarda `require_bot_key` do TodoAPP é aplicada por quem monta).
pub fn bot_router() -> Router<AppState> {
    bot::router()
}
