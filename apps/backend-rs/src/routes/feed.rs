use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

use crate::calendar::export::generate_user_ics_feed;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/{file}", get(feed))
}

fn text(status: StatusCode, body: &'static str) -> Response {
    (status, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], body).into_response()
}

/// `GET /api/feed/<token>.ics` — público por design: o token é o segredo.
async fn feed(State(st): State<AppState>, Path(file): Path<String>) -> Response {
    let token = file.strip_suffix(".ics").unwrap_or(&file);
    if token.is_empty() {
        return text(StatusCode::BAD_REQUEST, "Token inválido");
    }

    let user_id = match sqlx::query_scalar::<_, String>("SELECT user_id FROM user_prefs WHERE ics_export_token = $1")
        .bind(token)
        .fetch_optional(&st.db)
        .await
    {
        Ok(Some(id)) => id,
        Ok(None) => return text(StatusCode::NOT_FOUND, "Calendário não encontrado ou token inválido"),
        Err(e) => {
            tracing::error!(error = %e, "erro ao buscar token do feed");
            return text(StatusCode::INTERNAL_SERVER_ERROR, "Erro interno ao gerar o feed");
        }
    };

    match generate_user_ics_feed(&st.db, &user_id).await {
        // `private, no-store`: o feed pode levar lançamento financeiro (quando o dono liga
        // `ics_export_money`) e o token viaja na URL — nada disso fica em cache de proxy.
        Ok(ics) => (
            [
                (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
                (header::CONTENT_DISPOSITION, "attachment; filename=\"todoapp.ics\""),
                (header::CACHE_CONTROL, "private, no-store, max-age=0"),
                (header::REFERRER_POLICY, "no-referrer"),
            ],
            ics,
        )
            .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "erro ao exportar feed ICS");
            text(StatusCode::INTERNAL_SERVER_ERROR, "Erro interno ao gerar o feed")
        }
    }
}
