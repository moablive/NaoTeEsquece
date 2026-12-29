//! Configuração própria do módulo financeiro, lida do ambiente uma única vez.
//!
//! O resto (JWT, chave do bot, Telegram, Ollama) vem do `Config` do TodoAPP; aqui ficam só as
//! variáveis que existiam no MoneyAPP e não têm par no TodoAPP.
use std::env;
use std::sync::OnceLock;

#[derive(Clone, Debug)]
pub struct MoneyConfig {
    /// `consumidor:segredo:escopo1,escopo2;...` (herdado do MoneyAPP). Vazio = só o consumidor `internal`.
    pub consumers: Option<String>,
    /// Chave do agente Conselho Financeiro (escopos de leitura e de lançamento pendente).
    pub conselho_key: Option<String>,
    /// Chave do OmegaShell (escopo `perfil.foto`).
    pub omegashell_key: Option<String>,
    /// Exige o consentimento da conta (`settings.leitoresExternos`) para leitura por consumidor.
    pub enforce_consumer_consent: bool,
    pub ollama_model: String,
    pub ollama_text_model: String,
    /// Chave da API do Gemini (leitura de comprovante na nuvem). Sem ela, vale o Ollama local.
    pub gemini_api_key: Option<String>,
    pub gemini_model: String,
    pub gemini_model_reserva: String,
}

fn opt(nome: &str) -> Option<String> {
    env::var(nome)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn bool_env(nome: &str, padrao: bool) -> bool {
    match opt(nome) {
        Some(v) => matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
        None => padrao,
    }
}

impl MoneyConfig {
    fn from_env() -> Self {
        Self {
            consumers: opt("MONEYAPP_CONSUMERS"),
            conselho_key: opt("MONEYAPP_CONSELHO_KEY").filter(|k| k.len() >= 32),
            omegashell_key: opt("MONEYAPP_OMEGASHELL_KEY").filter(|k| k.len() >= 32),
            enforce_consumer_consent: bool_env("ENFORCE_CONSUMER_CONSENT", false),
            ollama_model: opt("OLLAMA_MODEL").unwrap_or_else(|| "qwen2.5vl:7b".into()),
            ollama_text_model: opt("OLLAMA_TEXT_MODEL").unwrap_or_else(|| "qwen2.5vl:7b".into()),
            gemini_api_key: opt("GEMINI_API_KEY"),
            gemini_model: opt("GEMINI_MODEL").unwrap_or_else(|| "gemini-2.5-flash-lite".into()),
            gemini_model_reserva: opt("GEMINI_MODEL_RESERVA").unwrap_or_else(|| "gemini-2.5-flash".into()),
        }
    }
}

/// Configuração do módulo (lida do ambiente na primeira chamada).
pub fn get() -> &'static MoneyConfig {
    static CFG: OnceLock<MoneyConfig> = OnceLock::new();
    CFG.get_or_init(MoneyConfig::from_env)
}
