//! Consultas do módulo de e-mail (tabelas `mail_*`). O schema é do backend
//! (migração 0006); o bot só lê, carimba o aviso e reivindica o resumo do dia.
//! Aprovar/ignorar passa pelo backend (`api.rs`), que é o dono da regra.

use anyhow::Result;
use chrono::{NaiveDate, NaiveDateTime};
use sqlx::Row;

use crate::db::Db;

/// Proposta de tarefa pendente, já com o e-mail de origem.
#[derive(Debug, Clone)]
pub struct PropostaMail {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub priority: String,
    pub confidence: f32,
    /// Carimbo UTC sem fuso, como a coluna guarda.
    pub due_at: Option<NaiveDateTime>,
    pub from_name: Option<String>,
    pub from_email: String,
    pub subject: String,
    pub account_label: String,
}

/// E-mail não lido na caixa de entrada, para o `/novos`.
#[derive(Debug, Clone)]
pub struct EmailNovo {
    pub from_name: Option<String>,
    pub from_email: String,
    pub subject: String,
    pub account_label: String,
    pub category: String,
    /// Carimbo UTC sem fuso, como a coluna guarda.
    pub received_at: NaiveDateTime,
}

/// Quem tem proposta ainda não avisada, com as preferências de resumo
/// (padrões da migração quando o usuário nunca abriu as configurações).
#[derive(Debug, Clone)]
pub struct DestinoResumoMail {
    pub user_id: String,
    pub telegram_id: String,
    pub digest_enabled: bool,
    pub digest_time: String,
    pub last_digest_on: Option<NaiveDate>,
}

fn proposta_de(r: &sqlx::postgres::PgRow) -> Result<PropostaMail> {
    Ok(PropostaMail {
        id: r.try_get("id")?,
        title: r.try_get("title")?,
        summary: r.try_get("summary")?,
        priority: r.try_get("priority")?,
        confidence: r.try_get("confidence")?,
        due_at: r.try_get("due_at")?,
        from_name: r.try_get("from_name")?,
        from_email: r.try_get("from_email")?,
        subject: r.try_get("subject")?,
        account_label: r.try_get("account_label")?,
    })
}

impl Db {
    pub async fn destinos_de_resumo_de_email(&self) -> Result<Vec<DestinoResumoMail>> {
        let rows = sqlx::query(
            "SELECT s.loginhub_id::text AS user_id, s.telegram_id, \
                    COALESCE(ms.digest_enabled, true) AS digest_enabled, \
                    COALESCE(ms.digest_time, '08:30') AS digest_time, \
                    ms.last_digest_on \
               FROM user_settings s \
               LEFT JOIN mail_settings ms ON ms.user_id = s.loginhub_id::text \
              WHERE s.telegram_id IS NOT NULL AND s.telegram_id <> '' \
                AND EXISTS (SELECT 1 FROM user_modulos um WHERE um.loginhub_id = s.loginhub_id AND um.ativo \
                            AND (um.ate IS NULL OR um.ate > now()) AND 'email' = ANY(um.modulos)) \
                AND EXISTS (SELECT 1 FROM mail_suggestions g \
                             WHERE g.user_id = s.loginhub_id::text AND g.status = 'pending' AND g.notified_at IS NULL)",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(DestinoResumoMail {
                    user_id: r.try_get("user_id")?,
                    telegram_id: r.try_get("telegram_id")?,
                    digest_enabled: r.try_get("digest_enabled")?,
                    digest_time: r.try_get("digest_time")?,
                    last_digest_on: r.try_get("last_digest_on")?,
                })
            })
            .collect()
    }

    /// Reivindica o resumo do dia antes de enviar (no máximo um por dia).
    /// `false` = já foi reivindicado hoje.
    pub async fn reivindicar_resumo_de_email(&self, user_id: &str, hoje: NaiveDate) -> Result<bool> {
        let r = sqlx::query(
            "INSERT INTO mail_settings (user_id, last_digest_on) VALUES ($1, $2) \
             ON CONFLICT (user_id) DO UPDATE SET last_digest_on = EXCLUDED.last_digest_on \
              WHERE mail_settings.last_digest_on IS DISTINCT FROM EXCLUDED.last_digest_on",
        )
        .bind(user_id)
        .bind(hoje)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() > 0)
    }

    /// Propostas pendentes, as mais confiáveis primeiro. `so_nao_avisadas` é o
    /// recorte do resumo diário; `/emails` lista todas as pendentes.
    pub async fn propostas_de_email(&self, user_id: &str, so_nao_avisadas: bool, limite: i64) -> Result<Vec<PropostaMail>> {
        let rows = sqlx::query(
            "SELECT g.id, g.title, g.summary, g.priority, g.confidence, g.due_at, \
                    m.from_name, m.from_email, m.subject, a.label AS account_label \
               FROM mail_suggestions g \
               JOIN mail_messages m ON m.id = g.message_id \
               JOIN mail_accounts a ON a.id = m.account_id \
              WHERE g.user_id = $1 AND g.status = 'pending' AND (NOT $2 OR g.notified_at IS NULL) \
              ORDER BY g.confidence DESC, g.created_at DESC LIMIT $3",
        )
        .bind(user_id)
        .bind(so_nao_avisadas)
        .bind(limite)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(proposta_de).collect()
    }

    pub async fn total_de_propostas_pendentes(&self, user_id: &str, so_nao_avisadas: bool) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM mail_suggestions \
              WHERE user_id = $1 AND status = 'pending' AND (NOT $2 OR notified_at IS NULL)",
        )
        .bind(user_id)
        .bind(so_nao_avisadas)
        .fetch_one(&self.pool)
        .await?)
    }

    pub async fn marcar_propostas_avisadas(&self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        sqlx::query("UPDATE mail_suggestions SET notified_at = now() WHERE id = ANY($1::varchar[]) AND notified_at IS NULL")
            .bind(ids)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Não lidos das caixas de entrada (pasta com papel `inbox`), os mais novos primeiro.
    pub async fn emails_novos(&self, user_id: &str, limite: i64) -> Result<Vec<EmailNovo>> {
        let rows = sqlx::query(
            "SELECT m.from_name, m.from_email, m.subject, m.category, m.received_at, a.label AS account_label \
               FROM mail_messages m \
               JOIN mail_accounts a ON a.id = m.account_id \
               JOIN mail_folders f ON f.account_id = m.account_id AND f.folder = m.folder AND f.role = 'inbox' \
              WHERE m.user_id = $1 AND NOT m.is_read \
              ORDER BY m.received_at DESC LIMIT $2",
        )
        .bind(user_id)
        .bind(limite)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(EmailNovo {
                    from_name: r.try_get("from_name")?,
                    from_email: r.try_get("from_email")?,
                    subject: r.try_get("subject")?,
                    account_label: r.try_get("account_label")?,
                    category: r.try_get("category")?,
                    received_at: r.try_get("received_at")?,
                })
            })
            .collect()
    }

    pub async fn total_de_emails_novos(&self, user_id: &str) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM mail_messages m \
               JOIN mail_folders f ON f.account_id = m.account_id AND f.folder = m.folder AND f.role = 'inbox' \
              WHERE m.user_id = $1 AND NOT m.is_read",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?)
    }
}
