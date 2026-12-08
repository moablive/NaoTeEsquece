//! Linhas e DTOs do módulo de e-mail, serializados em camelCase (contrato em NaoTeEsquece/README.md).
//! Nenhum tipo aqui carrega a senha da caixa: ela só existe cifrada na coluna `secret_enc`.

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::util::{ser_iso, ser_iso_opt};

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MailAccount {
    pub id: String,
    pub label: String,
    pub email: String,
    pub provider: String,
    pub imap_host: String,
    pub imap_port: i32,
    pub imap_user: String,
    pub sync_days: i32,
    pub enabled: bool,
    pub status: String,
    pub last_error: Option<String>,
    #[serde(serialize_with = "ser_iso_opt")]
    pub last_sync_at: Option<NaiveDateTime>,
    #[serde(serialize_with = "ser_iso")]
    pub created_at: NaiveDateTime,
}

pub const ACCOUNT_COLS: &str = "id, label, email, provider, imap_host, imap_port, imap_user, sync_days, enabled, status, last_error, last_sync_at, created_at";

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MailMessageSummary {
    pub id: String,
    pub account_id: String,
    pub account_label: String,
    pub from_name: Option<String>,
    pub from_email: String,
    pub subject: String,
    pub snippet: String,
    #[serde(serialize_with = "ser_iso")]
    pub received_at: NaiveDateTime,
    pub is_read: bool,
    pub category: String,
    pub suggestion_id: Option<String>,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MailMessage {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub summary: MailMessageSummary,
    pub to_text: Option<String>,
    pub body_text: String,
    /// HTML limpo para exibir como no original; vazio/ausente = mostrar só o texto.
    pub body_html: Option<String>,
    /// Link para cancelar a inscrição (newsletters e listas); o app abre no navegador de quem lê.
    pub unsubscribe_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SuggestionMessage {
    pub from_name: Option<String>,
    pub from_email: String,
    pub subject: String,
    #[serde(serialize_with = "ser_iso")]
    pub received_at: NaiveDateTime,
    pub account_label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailSuggestion {
    pub id: String,
    pub message_id: String,
    pub title: String,
    #[serde(serialize_with = "ser_iso_opt")]
    pub due_at: Option<NaiveDateTime>,
    pub priority: String,
    pub summary: String,
    pub confidence: f32,
    pub status: String,
    pub task_id: Option<String>,
    #[serde(serialize_with = "ser_iso")]
    pub created_at: NaiveDateTime,
    #[serde(serialize_with = "ser_iso_opt")]
    pub decided_at: Option<NaiveDateTime>,
    pub message: SuggestionMessage,
}

/// Linha achatada de `mail_suggestions` + a mensagem de origem.
#[derive(Debug, FromRow)]
pub struct SuggestionRow {
    pub id: String,
    pub message_id: String,
    pub title: String,
    pub due_at: Option<NaiveDateTime>,
    pub priority: String,
    pub summary: String,
    pub confidence: f32,
    pub status: String,
    pub task_id: Option<String>,
    pub created_at: NaiveDateTime,
    pub decided_at: Option<NaiveDateTime>,
    pub m_from_name: Option<String>,
    pub m_from_email: String,
    pub m_subject: String,
    pub m_received_at: NaiveDateTime,
    pub m_account_label: String,
}

pub const SUGGESTION_SELECT: &str = "SELECT s.id, s.message_id, s.title, s.due_at, s.priority, s.summary, s.confidence, s.status, s.task_id, s.created_at, s.decided_at,
        m.from_name AS m_from_name, m.from_email AS m_from_email, m.subject AS m_subject, m.received_at AS m_received_at, a.label AS m_account_label
   FROM mail_suggestions s
   JOIN mail_messages m ON m.id = s.message_id
   JOIN mail_accounts a ON a.id = m.account_id";

impl From<SuggestionRow> for MailSuggestion {
    fn from(r: SuggestionRow) -> Self {
        Self {
            id: r.id,
            message_id: r.message_id,
            title: r.title,
            due_at: r.due_at,
            priority: r.priority,
            summary: r.summary,
            confidence: r.confidence,
            status: r.status,
            task_id: r.task_id,
            created_at: r.created_at,
            decided_at: r.decided_at,
            message: SuggestionMessage {
                from_name: r.m_from_name,
                from_email: r.m_from_email,
                subject: r.m_subject,
                received_at: r.m_received_at,
                account_label: r.m_account_label,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MailRule {
    pub id: String,
    pub kind: String,
    pub match_type: String,
    pub pattern: String,
    #[serde(serialize_with = "ser_iso")]
    pub created_at: NaiveDateTime,
}

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MailSettings {
    pub llm_enabled: bool,
    pub digest_enabled: bool,
    pub digest_time: String,
}

impl Default for MailSettings {
    fn default() -> Self {
        Self {
            llm_enabled: true,
            digest_enabled: true,
            digest_time: "08:30".into(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAccount {
    pub label: String,
    pub email: String,
    pub provider: String,
    pub password: String,
    pub imap_host: Option<String>,
    pub imap_port: Option<i32>,
    pub imap_user: Option<String>,
    pub sync_days: Option<i32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAccount {
    pub label: Option<String>,
    pub enabled: Option<bool>,
    pub password: Option<String>,
    pub sync_days: Option<i32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApproveBody {
    pub title: Option<String>,
    pub due_at: Option<String>,
    pub priority: Option<String>,
    pub group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct CreateRule {
    pub kind: String,
    #[serde(rename = "matchType")]
    pub match_type: String,
    pub pattern: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettings {
    pub llm_enabled: Option<bool>,
    pub digest_enabled: Option<bool>,
    pub digest_time: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TriageBody {
    pub category: String,
}

#[derive(Debug, Clone, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MailFolder {
    pub account_id: String,
    pub folder: String,
    pub role: String,
    pub enabled: bool,
    pub total: i64,
    pub unread: i64,
    /// Nome decodificado (UTF-7 do IMAP), com o caminho inteiro; é o que a tela mostra.
    #[sqlx(skip)]
    pub label: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFolder {
    pub account_id: String,
    pub folder: String,
    pub enabled: bool,
}
