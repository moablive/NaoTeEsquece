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
    pub id: String,
    pub from_name: Option<String>,
    pub from_email: String,
    pub subject: String,
    pub account_label: String,
    pub category: String,
    /// Carimbo UTC sem fuso, como a coluna guarda.
    pub received_at: NaiveDateTime,
}

/// E-mail novo a avisar por push no app.
#[derive(Debug, Clone)]
pub struct EmailParaAvisar {
    pub id: String,
    pub user_id: String,
    pub from_name: Option<String>,
    pub from_email: String,
    pub subject: String,
    pub snippet: String,
    pub account_label: String,
}

/// E-mail aberto pelo botão "Exibir e-mail".
#[derive(Debug, Clone)]
pub struct EmailCompleto {
    pub from_name: Option<String>,
    pub from_email: String,
    pub to_text: Option<String>,
    pub subject: String,
    pub body_text: String,
    pub received_at: NaiveDateTime,
    pub unsubscribe_url: Option<String>,
    pub account_label: String,
}

/// Quem tem proposta ainda não avisada, com as preferências de resumo
/// (padrões da migração quando o usuário nunca abriu as configurações).
#[derive(Debug, Clone)]
pub struct DestinoResumoMail {
    pub user_id: String,
    /// O resumo é por caixa: cada uma tem a sua hora e o seu liga/desliga.
    pub account_id: String,
    pub telegram_id: String,
    pub digest_enabled: bool,
    pub digest_time: String,
    pub last_digest_on: Option<NaiveDate>,
}

/// Proposta de lançamento financeiro vinda de e-mail, para avisar na hora.
#[derive(Debug, Clone)]
pub struct PropostaDinheiro {
    pub id: String,
    pub user_id: String,
    pub telegram_id: String,
    /// `entrada` ou `saida`.
    pub direcao: String,
    /// `pix`, `boleto`, `cartao_credito`…
    pub meio: String,
    pub valor_centavos: i64,
    pub contraparte: String,
    pub data: Option<NaiveDate>,
    pub ja_ocorreu: bool,
    pub descricao: String,
    pub confidence: f32,
    /// Já existe proposta parecida: o aviso avisa, em vez de virar lançamento repetido.
    pub possivel_duplicata: bool,
    pub subject: String,
    /// Quem mandou o e-mail: é a prova que o dono tem para desconfiar de uma farsa.
    pub from_email: String,
    pub from_name: Option<String>,
    pub account_label: String,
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
            "SELECT s.loginhub_id::text AS user_id, a.id AS account_id, s.telegram_id, \
                    COALESCE(ms.digest_enabled, true) AS digest_enabled, \
                    COALESCE(ms.digest_time, '08:30') AS digest_time, \
                    ms.last_digest_on \
               FROM user_settings s \
               JOIN mail_accounts a ON a.user_id = s.loginhub_id::text AND a.enabled \
               LEFT JOIN mail_account_settings ms ON ms.account_id = a.id \
              WHERE s.telegram_id IS NOT NULL AND s.telegram_id <> '' \
                AND EXISTS (SELECT 1 FROM user_modulos um WHERE um.loginhub_id::text = s.loginhub_id::text AND um.ativo \
                            AND (um.ate IS NULL OR um.ate > now()) AND 'email' = ANY(um.modulos)) \
                AND EXISTS (SELECT 1 FROM mail_suggestions g JOIN mail_messages gm ON gm.id = g.message_id \
                             WHERE gm.account_id = a.id AND g.status = 'pending' AND g.notified_at IS NULL)",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(DestinoResumoMail {
                    user_id: r.try_get("user_id")?,
                    account_id: r.try_get("account_id")?,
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
    pub async fn reivindicar_resumo_de_email(&self, account_id: &str, hoje: NaiveDate) -> Result<bool> {
        let r = sqlx::query(
            "INSERT INTO mail_account_settings (account_id, last_digest_on) VALUES ($1, $2) \
             ON CONFLICT (account_id) DO UPDATE SET last_digest_on = EXCLUDED.last_digest_on \
              WHERE mail_account_settings.last_digest_on IS DISTINCT FROM EXCLUDED.last_digest_on",
        )
        .bind(account_id)
        .bind(hoje)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() > 0)
    }

    /// Propostas pendentes, as mais confiáveis primeiro. `so_nao_avisadas` é o
    /// recorte do resumo diário; `/emails` lista todas as pendentes.
    pub async fn propostas_de_email(&self, user_id: &str, conta: Option<&str>, so_nao_avisadas: bool, limite: i64) -> Result<Vec<PropostaMail>> {
        let rows = sqlx::query(
            "SELECT g.id, g.title, g.summary, g.priority, g.confidence, g.due_at, \
                    m.from_name, m.from_email, m.subject, a.label AS account_label \
               FROM mail_suggestions g \
               JOIN mail_messages m ON m.id = g.message_id \
               JOIN mail_accounts a ON a.id = m.account_id \
              WHERE g.user_id = $1 AND g.status = 'pending' AND (NOT $2 OR g.notified_at IS NULL) \
                AND ($4::text IS NULL OR m.account_id = $4) \
              ORDER BY g.confidence DESC, g.created_at DESC LIMIT $3",
        )
        .bind(user_id)
        .bind(so_nao_avisadas)
        .bind(limite)
        .bind(conta)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(proposta_de).collect()
    }

    pub async fn total_de_propostas_pendentes(&self, user_id: &str, conta: Option<&str>, so_nao_avisadas: bool) -> Result<i64> {
        Ok(sqlx::query_scalar(
            "SELECT COUNT(*) FROM mail_suggestions g JOIN mail_messages m ON m.id = g.message_id \
              WHERE g.user_id = $1 AND g.status = 'pending' AND (NOT $2 OR g.notified_at IS NULL) \
                AND ($3::text IS NULL OR m.account_id = $3)",
        )
        .bind(user_id)
        .bind(so_nao_avisadas)
        .bind(conta)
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
        self.emails_da_entrada(user_id, true, limite).await
    }

    /// Os mais recentes da caixa de entrada, lidos ou não (`so_nao_lidos = false`).
    pub async fn emails_da_entrada(&self, user_id: &str, so_nao_lidos: bool, limite: i64) -> Result<Vec<EmailNovo>> {
        let rows = sqlx::query(
            "SELECT m.id, m.from_name, m.from_email, m.subject, m.category, m.received_at, a.label AS account_label \
               FROM mail_messages m \
               JOIN mail_accounts a ON a.id = m.account_id \
               JOIN mail_folders f ON f.account_id = m.account_id AND f.folder = m.folder AND f.role = 'inbox' \
              WHERE m.user_id = $1 AND (NOT $3 OR NOT m.is_read) \
              ORDER BY m.received_at DESC LIMIT $2",
        )
        .bind(user_id)
        .bind(limite)
        .bind(so_nao_lidos)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(EmailNovo {
                    id: r.try_get("id")?,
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

    /// Não lidos da caixa de entrada que ainda não foram avisados por push (só das últimas 12 h, sem newsletter),
    /// de quem tem o módulo de e-mail. Os mais antigos primeiro.
    pub async fn emails_para_avisar(&self) -> Result<Vec<EmailParaAvisar>> {
        let rows = sqlx::query(
            "SELECT m.id, m.user_id, m.from_name, m.from_email, m.subject, m.snippet, \
                    a.label AS account_label \
               FROM mail_messages m \
               JOIN mail_accounts a ON a.id = m.account_id AND a.enabled \
               JOIN mail_folders f ON f.account_id = m.account_id AND f.folder = m.folder AND f.role = 'inbox' \
              WHERE m.tg_notified_at IS NULL AND NOT m.is_read AND NOT m.is_bulk \
                AND m.received_at > (now() AT TIME ZONE 'utc') - interval '12 hours' \
                AND EXISTS (SELECT 1 FROM user_modulos um WHERE um.loginhub_id::text = m.user_id AND um.ativo \
                            AND (um.ate IS NULL OR um.ate > now()) AND 'email' = ANY(um.modulos)) \
              ORDER BY m.received_at ASC LIMIT 200",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(EmailParaAvisar {
                    id: r.try_get("id")?,
                    user_id: r.try_get("user_id")?,
                    from_name: r.try_get("from_name")?,
                    from_email: r.try_get("from_email")?,
                    subject: r.try_get("subject")?,
                    snippet: r.try_get("snippet")?,
                    account_label: r.try_get("account_label")?,
                })
            })
            .collect()
    }

    /// Reivindica antes de enviar: no máximo um aviso por e-mail.
    pub async fn marcar_emails_avisados(&self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        sqlx::query("UPDATE mail_messages SET tg_notified_at = now() WHERE id = ANY($1::varchar[]) AND tg_notified_at IS NULL")
            .bind(ids)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// O e-mail inteiro de um dono, para o botão "Exibir e-mail".
    pub async fn email_para_exibir(&self, user_id: &str, id: &str) -> Result<Option<EmailCompleto>> {
        let row = sqlx::query(
            "SELECT m.from_name, m.from_email, m.to_text, m.subject, m.body_text, m.received_at, m.unsubscribe_url, \
                    a.label AS account_label \
               FROM mail_messages m JOIN mail_accounts a ON a.id = m.account_id \
              WHERE m.id = $1 AND m.user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(r) = row else { return Ok(None) };
        Ok(Some(EmailCompleto {
            from_name: r.try_get("from_name")?,
            from_email: r.try_get("from_email")?,
            to_text: r.try_get("to_text")?,
            subject: r.try_get("subject")?,
            body_text: r.try_get("body_text")?,
            received_at: r.try_get("received_at")?,
            unsubscribe_url: r.try_get("unsubscribe_url")?,
            account_label: r.try_get("account_label")?,
        }))
    }

    /// "Lida" vale só no app, como no backend: a caixa no servidor IMAP não é alterada.
    pub async fn marcar_email_lido(&self, user_id: &str, id: &str) -> Result<()> {
        sqlx::query("UPDATE mail_messages SET is_read = true WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Regra `ignore` para o e-mail do remetente (a triagem do backend já a respeita) e dá por lidos
    /// e como ruído os que dele já estão guardados. Devolve o e-mail do remetente.
    pub async fn marcar_remetente_como_spam(&self, user_id: &str, id: &str) -> Result<Option<String>> {
        let msg: Option<(String, String)> = sqlx::query_as("SELECT from_email, account_id FROM mail_messages WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await?;
        let Some((from, conta)) = msg.map(|(f, c)| (f.trim().to_lowercase(), c)).filter(|(f, _)| !f.is_empty()) else { return Ok(None) };
        sqlx::query(
            "INSERT INTO mail_rules (id, user_id, account_id, kind, match_type, pattern) VALUES ($1,$2,$3,'ignore','email',$4) \
             ON CONFLICT (account_id, kind, match_type, pattern) DO NOTHING",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(user_id)
        .bind(&conta)
        .bind(&from)
        .execute(&self.pool)
        .await?;
        sqlx::query(
            "UPDATE mail_messages SET is_read = true, category = 'noise' \
              WHERE user_id = $1 AND lower(from_email) = $2",
        )
        .bind(user_id)
        .bind(&from)
        .execute(&self.pool)
        .await?;
        Ok(Some(from))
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

    /// Propostas de lançamento financeiro pendentes que ainda não foram avisadas no Telegram,
    /// de quem tem o Telegram vinculado e os módulos de e-mail **e** dinheiro. Mais antigas primeiro.
    pub async fn propostas_de_dinheiro_para_avisar(&self) -> Result<Vec<PropostaDinheiro>> {
        let rows = sqlx::query(
            "SELECT g.id, g.user_id, s.telegram_id, g.direcao, g.meio, g.valor_centavos, g.contraparte, \
                    g.data, g.ja_ocorreu, g.descricao, g.confidence, g.possivel_duplicata, g.subject, \
                    g.from_email, g.from_name, g.account_label \
               FROM mail_money_suggestions g \
               JOIN user_settings s ON s.loginhub_id::text = g.user_id \
                    AND s.telegram_id IS NOT NULL AND s.telegram_id <> '' \
              WHERE g.status = 'pending' AND g.notified_at IS NULL \
                AND EXISTS (SELECT 1 FROM user_modulos um WHERE um.loginhub_id::text = g.user_id AND um.ativo \
                            AND (um.ate IS NULL OR um.ate > now()) \
                            AND 'email' = ANY(um.modulos) AND 'dinheiro' = ANY(um.modulos)) \
              ORDER BY g.created_at ASC LIMIT 50",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(PropostaDinheiro {
                    id: r.try_get("id")?,
                    user_id: r.try_get("user_id")?,
                    telegram_id: r.try_get("telegram_id")?,
                    direcao: r.try_get("direcao")?,
                    meio: r.try_get("meio")?,
                    valor_centavos: r.try_get("valor_centavos")?,
                    contraparte: r.try_get("contraparte")?,
                    data: r.try_get("data")?,
                    ja_ocorreu: r.try_get("ja_ocorreu")?,
                    descricao: r.try_get("descricao")?,
                    confidence: r.try_get("confidence")?,
                    possivel_duplicata: r.try_get("possivel_duplicata")?,
                    subject: r.try_get("subject")?,
                    from_email: r.try_get("from_email")?,
                    from_name: r.try_get("from_name")?,
                    account_label: r.try_get("account_label")?,
                })
            })
            .collect()
    }

    /// Reivindica antes de enviar: no máximo um aviso por proposta, mesmo se o envio falhar.
    pub async fn marcar_propostas_de_dinheiro_avisadas(&self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        sqlx::query("UPDATE mail_money_suggestions SET notified_at = now(), notify_tries = notify_tries + 1 WHERE id = ANY($1::varchar[]) AND notified_at IS NULL")
            .bind(ids)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Envio falhou: devolve a proposta para a fila, senão o aviso some para sempre
    /// (a reivindicação é feita ANTES do envio, para não mandar duas vezes). Só até o teto de
    /// tentativas: dono que bloqueou o bot não vira erro de minuto em minuto por 30 dias.
    pub async fn devolver_proposta_de_dinheiro_para_a_fila(&self, id: &str, max_tentativas: i32) -> Result<bool> {
        let r = sqlx::query(
            "UPDATE mail_money_suggestions SET notified_at = NULL \
              WHERE id = $1 AND status = 'pending' AND notify_tries < $2",
        )
        .bind(id)
        .bind(max_tentativas)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() > 0)
    }
}
