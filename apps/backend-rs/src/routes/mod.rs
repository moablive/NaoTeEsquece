use axum::middleware::from_fn_with_state;
use axum::Router;

use crate::auth::{require_auth, require_bot_key, require_dono};
use crate::modulos;
use crate::state::AppState;
use crate::sync;

mod bot;
mod calendars;
mod feed;
mod groups;
mod hermes;
mod integrations;
mod mail;
mod mail_enviar;
mod note_folders;
mod note_reminders;
pub mod note_workspaces;
mod notes;
mod prefs;
mod push;
mod reminders;
mod tasks;
mod telegram;
mod user;

/// Rotas sob `/api`.
///
///  - `/feed/<token>.ics`: pública por design (o token é o segredo);
///  - `/bot/*`: serviço-a-serviço, com a chave de serviço;
///  - o resto: sessão do LoginHUB.
pub fn api_router(state: &AppState) -> Router<AppState> {
    // Cada grupo de rotas só abre para quem contratou o módulo (tarefas inclui agenda e kanban).
    let trava = |m: &'static str| from_fn_with_state((state.clone(), m), modulos::exigir);
    let tarefas = Router::new()
        .nest("/tasks", tasks::router())
        .nest("/groups", groups::router())
        .nest("/reminders", reminders::router())
        .nest("/calendars", calendars::router())
        .layer(trava("tarefas"));
    let notas = Router::new()
        .nest("/notes", notes::router())
        .nest("/note-folders", note_folders::router())
        .nest("/note-workspaces", note_workspaces::router())
        .nest("/note-reminders", note_reminders::router())
        .layer(trava("notas"));
    let email = Router::new().nest("/mail", mail::router()).layer(trava("email"));

    let authed = Router::new()
        .nest("/user", user::router().merge(modulos::user_router()))
        .nest("/telegram", telegram::router())
        .nest("/push", push::router(state.clone()))
        .nest("/prefs", prefs::router())
        .nest("/integrations", integrations::router())
        .merge(tarefas)
        .merge(notas)
        .merge(email)
        .nest("/sync", sync::router())
        // Depois da guarda de sessão (que roda primeiro): escrita com X-Op-Id não se repete.
        .layer(from_fn_with_state(state.clone(), sync::idempotente))
        .layer(from_fn_with_state(state.clone(), require_auth));

    let bot = bot::router()
        .merge(telegram::bot_router())
        .merge(mail::bot_router())
        .merge(modulos::admin_router())
        .nest("/money", crate::money::routes::bot_router())
        .layer(from_fn_with_state(state.clone(), require_bot_key));

    // Financeiro (ex-MoneyAPP): autenticado pela guarda do próprio módulo, mais as rotas públicas.
    let money = crate::money::routes::user_router(state).merge(crate::money::routes::public_router());

    let api = Router::new().nest("/feed", feed::router()).nest("/bot", bot).nest("/money", money).merge(authed);

    // Hermes: fora do bloco `authed` (trava própria, sem a guarda comum nem a idempotência) e só registrada com dono e
    // chave configurados; sem eles `/api/hermes/*` é um 404 qualquer.
    if state.config.hermes_ligado() {
        api.nest("/hermes", hermes::router().layer(from_fn_with_state(state.clone(), require_dono)))
    } else {
        api
    }
}
