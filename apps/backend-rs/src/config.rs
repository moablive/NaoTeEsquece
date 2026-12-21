//! Configuração lida do ambiente — mesmos nomes de variável do backend em Node.

use std::env;

#[derive(Debug, Clone)]
pub enum CorsOrigin {
    Any,
    List(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub database_url: String,
    pub jwt_secret: String,
    pub loginhub_app_id: i64,
    pub loginhub_api_url: String,
    pub bot_service_key: Option<String>,
    pub allow_legacy_bot_delegation: bool,
    pub trust_edge_service_key: bool,
    pub telegram_bot_username: Option<String>,
    pub telegram_start_prefix: String,
    pub cors_origin: CorsOrigin,
    pub calendar_sync_minutes: u64,
    pub calendar_tz: String,
    pub calendar_past_days: i64,
    pub calendar_future_days: i64,
    pub calendar_max_bytes: usize,
    pub calendar_allow_private_hosts: bool,
    pub vapid_public_key: Option<String>,
    pub vapid_private_key: Option<String>,
    pub vapid_subject: String,
    pub app_version: String,
    pub app_build_date: Option<String>,
    /// Chave AES-256 (base64, 32 bytes) que cifra as senhas das caixas; sem ela o módulo de e-mail fica desligado.
    pub mail_secret_key: Option<[u8; 32]>,
    pub mail_sync_minutes: u64,
    pub mail_max_per_sync: usize,
    pub ollama_url: String,
    pub mail_llm_model: String,
    /// Só para teste local: aceita IMAP sem TLS e em endereço privado.
    pub mail_test_plain_imap: bool,
    /// LoginHUB id do único usuário que fala com o Hermes. Ausente = a rota `/api/hermes` nem é registrada.
    pub hermes_dono_id: Option<i64>,
    /// Base OpenAI-compatível do gateway do perfil `naoteesquece` (pelo proxy da rede `hermes_naoteesquece`).
    pub hermes_base_url: String,
    pub hermes_api_key: Option<String>,
    pub hermes_model: String,
}

fn opt(name: &str) -> Option<String> {
    env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// Só 1/true/yes/on contam como verdadeiro; ausência cai no padrão.
fn bool_env(name: &str, default: bool) -> bool {
    match opt(name) {
        None => default,
        Some(v) => matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
    }
}

fn num<T: std::str::FromStr>(name: &str, default: T) -> Result<T, String> {
    match opt(name) {
        None => Ok(default),
        Some(v) => v.parse::<T>().map_err(|_| format!("{name} inválido: {v:?}")),
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let database_url = opt("DATABASE_URL").ok_or("DATABASE_URL ausente")?;

        let jwt_secret = opt("JWT_SECRET").ok_or("JWT_SECRET ausente")?;
        if jwt_secret.chars().count() < 32 {
            return Err("JWT_SECRET deve ter ao menos 32 caracteres".into());
        }

        let loginhub_app_id: i64 = opt("LOGINHUB_APP_ID")
            .ok_or("LOGINHUB_APP_ID ausente")?
            .parse()
            .map_err(|_| "LOGINHUB_APP_ID inválido".to_string())?;
        if loginhub_app_id <= 0 {
            return Err("LOGINHUB_APP_ID deve ser positivo".into());
        }

        let bot_service_key = opt("BOT_SERVICE_KEY");
        if bot_service_key.as_deref().is_some_and(|k| k.chars().count() < 32) {
            return Err("BOT_SERVICE_KEY deve ter ao menos 32 caracteres".into());
        }

        let telegram_start_prefix = opt("TELEGRAM_START_PREFIX").unwrap_or_default();
        if !telegram_start_prefix.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
            return Err("TELEGRAM_START_PREFIX inválido".into());
        }

        let cors_origin = match opt("CORS_ORIGIN").as_deref() {
            None | Some("*") => CorsOrigin::Any,
            Some(list) => CorsOrigin::List(
                list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            ),
        };

        let mail_secret_key = match opt("MAIL_SECRET_KEY") {
            None => None,
            Some(v) => {
                use base64::Engine as _;
                let raw = base64::engine::general_purpose::STANDARD
                    .decode(v.as_bytes())
                    .map_err(|_| "MAIL_SECRET_KEY deve ser base64".to_string())?;
                Some(<[u8; 32]>::try_from(raw.as_slice()).map_err(|_| "MAIL_SECRET_KEY deve ter 32 bytes".to_string())?)
            }
        };

        Ok(Self {
            port: num("PORT", 3000u16)?,
            database_url,
            jwt_secret,
            loginhub_app_id,
            loginhub_api_url: opt("LOGINHUB_API_URL")
                .unwrap_or_else(|| "http://server_loginhub_backend:3000/api".into()),
            bot_service_key,
            allow_legacy_bot_delegation: bool_env("ALLOW_LEGACY_BOT_DELEGATION", false),
            trust_edge_service_key: bool_env("TRUST_EDGE_SERVICE_KEY", false),
            telegram_bot_username: opt("TELEGRAM_BOT_USERNAME"),
            telegram_start_prefix,
            cors_origin,
            calendar_sync_minutes: num("CALENDAR_SYNC_MINUTES", 15u64)?,
            calendar_tz: opt("CALENDAR_TZ").unwrap_or_else(|| "America/Sao_Paulo".into()),
            calendar_past_days: num("CALENDAR_PAST_DAYS", 30i64)?,
            calendar_future_days: num("CALENDAR_FUTURE_DAYS", 365i64)?.max(1),
            calendar_max_bytes: num("CALENDAR_MAX_BYTES", 8usize * 1024 * 1024)?,
            calendar_allow_private_hosts: opt("CALENDAR_ALLOW_PRIVATE_HOSTS").as_deref() == Some("true"),
            vapid_public_key: opt("VAPID_PUBLIC_KEY"),
            vapid_private_key: opt("VAPID_PRIVATE_KEY"),
            vapid_subject: opt("VAPID_SUBJECT").unwrap_or_else(|| "mailto:admin@astralwavelabel.com".into()),
            app_version: opt("APP_VERSION").unwrap_or_else(|| "0.0.0".into()),
            app_build_date: opt("APP_BUILD_DATE"),
            mail_secret_key,
            mail_sync_minutes: num("MAIL_SYNC_MINUTES", 3u64)?.max(1),
            mail_max_per_sync: num("MAIL_MAX_PER_SYNC", 200usize)?.clamp(1, 1000),
            ollama_url: opt("OLLAMA_URL").unwrap_or_else(|| "http://server_ollama:11434".into()),
            mail_llm_model: opt("MAIL_LLM_MODEL").unwrap_or_else(|| "qwen3:8b".into()),
            mail_test_plain_imap: bool_env("MAIL_TEST_PLAIN_IMAP", false),
            hermes_dono_id: match opt("HERMES_DONO_ID") {
                None => None,
                Some(v) => Some(v.parse::<i64>().map_err(|_| "HERMES_DONO_ID inválido".to_string())?),
            },
            hermes_base_url: opt("HERMES_BASE_URL")
                .unwrap_or_else(|| "http://hermes_proxy:8000/v1".into())
                .trim_end_matches('/')
                .to_string(),
            hermes_api_key: opt("HERMES_API_KEY"),
            hermes_model: opt("HERMES_MODEL").unwrap_or_else(|| "naoteesquece".into()),
        })
    }

    /// A rota do Hermes só existe com dono e chave definidos.
    pub fn hermes_ligado(&self) -> bool {
        self.hermes_dono_id.is_some() && self.hermes_api_key.is_some()
    }

    pub fn push_configured(&self) -> bool {
        self.vapid_public_key.is_some() && self.vapid_private_key.is_some()
    }
}
