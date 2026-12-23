//! Bot de Telegram do TodoAPP — reescrita em Rust do `apps/bot` (Telegraf).
//!
//! Fala direto com o Postgres do app; só o vínculo híbrido (`/start <passe>`)
//! passa pelo backend. Com `MOABINHOIA_GATEWAY_SECRET` os updates chegam por
//! HTTP do hub; sem ele, o bot faz long-polling com o token do `.env`.

mod ai;
mod api;
mod app;
mod bot;
mod chunk;
mod config;
mod db;
mod db_mail;
mod db_notas;
mod fmt;
mod gateway;
mod handlers;
mod mail;
mod mail_money;
mod money;
mod notas;
mod plano;
mod notify;
mod push;
mod tempo;
mod transcrever;
mod wizard;

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use teloxide::prelude::*;
use teloxide::types::{AllowedUpdate, UpdateKind};
use tracing_subscriber::EnvFilter;

use crate::app::App;
use crate::config::Config;

/// Long-polling (modo sem Moabinho IA). `dropPendingUpdates` como no Telegraf.
async fn polling(app: Arc<App>) -> Result<()> {
    app.bot.delete_webhook().drop_pending_updates(true).await?;

    let mut offset: i32 = 0;
    loop {
        let lote = app
            .bot
            .get_updates()
            .offset(offset)
            .timeout(30)
            .allowed_updates([AllowedUpdate::Message, AllowedUpdate::CallbackQuery])
            .await;
        match lote {
            Ok(updates) => {
                for u in updates {
                    offset = u.id.0.saturating_add(1).try_into().unwrap_or(i32::MAX);
                    if matches!(u.kind, UpdateKind::Message(_) | UpdateKind::CallbackQuery(_)) {
                        tokio::spawn(bot::handle_update(app.clone(), u));
                    }
                }
            }
            Err(e) => {
                tracing::error!("[bot] erro no polling: {e}");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

async fn esperar_encerramento() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut term), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else {
        // Sem handlers de sinal o processo ainda cai pelo comportamento padrão.
        std::future::pending::<()>().await;
        return;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = int.recv() => {}
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();

    let cfg = Config::from_env().inspect_err(|e| tracing::error!("[bot] Ambiente inválido: {e:#}"))?;

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .context("cliente HTTP")?;
    let db = db::Db::connect(&cfg.database_url).await?;
    // O cliente padrão do teloxide desiste em 17 s, menos que o long-polling de 30 s.
    let tg_http = teloxide::net::default_reqwest_settings()
        .timeout(Duration::from_secs(120))
        .build()
        .context("cliente HTTP do Telegram")?;
    let bot = Bot::with_client(cfg.telegram_token.clone(), tg_http);
    let pusher = push::Pusher::new(
        http.clone(),
        cfg.vapid_public.as_deref(),
        cfg.vapid_private.as_deref(),
        &cfg.vapid_subject,
    );
    let app = Arc::new(App::new(cfg, bot, db, http, pusher));

    // `--notificar-agora`: uma rodada dos avisos de vencimento do financeiro e sai (operação e testes).
    if std::env::args().any(|a| a == "--notificar-agora") {
        money::cron::rodar(&app).await;
        return Ok(());
    }

    tokio::spawn(notify::executar(app.clone()));
    money::cron::iniciar(app.clone());
    tracing::info!("🤖 Não Te Esquece Bot (Rust) rodando...");

    let servico = async {
        if app.no_moabinhoia() {
            gateway::servir(app.clone()).await
        } else {
            polling(app.clone()).await
        }
    };

    tokio::select! {
        r = servico => {
            if let Err(e) = &r {
                tracing::error!("[bot] encerrado por erro: {e:#}");
            }
            r
        }
        () = esperar_encerramento() => Ok(()),
    }
}
