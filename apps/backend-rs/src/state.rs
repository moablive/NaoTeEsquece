use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::broadcast;

use sqlx::PgPool;

use crate::config::Config;

/// Piso de sessão conhecido de um usuário (segundos desde epoch) e até quando vale.
#[derive(Debug, Clone, Copy)]
pub struct CachedFloor {
    pub floor: Option<i64>,
    pub expires: Instant,
}

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<Config>,
    pub http: reqwest::Client,
    pub floors: Arc<Mutex<HashMap<String, CachedFloor>>>,
    /// Contas de e-mail com sincronização em andamento (evita duas ao mesmo tempo).
    pub mail_busy: Arc<Mutex<HashSet<String>>>,
    /// Dono de cada mudança sincronizável (vem do NOTIFY do Postgres); os `/sync/stream` abertos filtram por usuário.
    pub sync_tx: broadcast::Sender<String>,
    /// Até quando o 2FA do dono já foi confirmado no hub (a rota do Hermes consulta de novo depois disso).
    pub hermes_2fa_ate: Arc<Mutex<Option<Instant>>>,
    /// Instantes das últimas chamadas à rota do Hermes (janela de 1 minuto).
    pub hermes_chamadas: Arc<Mutex<Vec<Instant>>>,
}

impl AppState {
    pub fn new(db: PgPool, config: Config) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .user_agent("TodoAPP-backend/1.0")
            .build()
            .expect("cliente HTTP");
        Self {
            db,
            config: Arc::new(config),
            http,
            floors: Arc::new(Mutex::new(HashMap::new())),
            mail_busy: Arc::new(Mutex::new(HashSet::new())),
            sync_tx: broadcast::channel(256).0,
            hermes_2fa_ate: Arc::new(Mutex::new(None)),
            hermes_chamadas: Arc::new(Mutex::new(Vec::new())),
        }
    }
}
