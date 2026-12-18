use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use todoapp_backend::calendar::sync::start_scheduler;
use todoapp_backend::config::Config;
use todoapp_backend::state::AppState;
use todoapp_backend::build_app;
use tower::Layer;
use tower_http::normalize_path::NormalizePathLayer;
use tracing_subscriber::EnvFilter;

/// `todoapp-backend --healthcheck`: usado pelo HEALTHCHECK do Docker (a imagem não tem curl).
async fn healthcheck() -> i32 {
    let port = std::env::var("PORT").ok().and_then(|p| p.parse::<u16>().ok()).unwrap_or(3000);
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(4)).build() {
        Ok(c) => c,
        Err(_) => return 1,
    };
    match client.get(format!("http://127.0.0.1:{port}/health")).send().await {
        Ok(r) if r.status().is_success() => 0,
        _ => 1,
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! { () = ctrl_c => {}, () = terminate => {} }
}

#[tokio::main]
async fn main() {
    if std::env::args().any(|a| a == "--healthcheck") {
        std::process::exit(healthcheck().await);
    }

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,tower_http=info")))
        .init();

    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Ambiente inválido: {e}");
            std::process::exit(1);
        }
    };
    let port = config.port;

    let pool = match PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&config.database_url)
        .await
    {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Falha ao conectar no banco: {e}");
            std::process::exit(1);
        }
    };

    // As migrações são idempotentes (IF NOT EXISTS): aplicam num banco novo e
    // não mudam nada num banco que já veio do backend em Node.
    if let Err(e) = sqlx::migrate!("./migrations").run(&pool).await {
        eprintln!("Falha nas migrações: {e}");
        std::process::exit(1);
    }

    let state = AppState::new(pool, config);
    start_scheduler(state.clone());
    todoapp_backend::notes_reminders::start(state.clone());
    todoapp_backend::sync::start_listener(state.clone());
    todoapp_backend::mail::worker::start(state.clone());

    // Express aceitava `/api/tasks/` igual a `/api/tasks`; o Axum não. Normaliza.
    let app = NormalizePathLayer::trim_trailing_slash().layer(build_app(state));
    let listener = match tokio::net::TcpListener::bind(("0.0.0.0", port)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Não consegui abrir a porta {port}: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!(port, "TodoAPP backend (Rust) no ar");

    let service = axum::ServiceExt::<axum::extract::Request>::into_make_service(app);
    if let Err(e) = axum::serve(listener, service).with_graceful_shutdown(shutdown_signal()).await {
        eprintln!("Servidor encerrou com erro: {e}");
        std::process::exit(1);
    }
}
