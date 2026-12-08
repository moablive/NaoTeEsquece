//! Acesso direto ao Postgres do TodoAPP (mesmo banco e mesmas tabelas do
//! backend; o bot não altera schema).

use anyhow::{Context, Result};
use chrono::{NaiveDateTime, Utc};
use serde_json::Value;
use sqlx::postgres::PgPoolOptions;
use sqlx::types::Json;
use sqlx::{PgPool, Row};

#[derive(Clone)]
pub struct Db {
    pub(crate) pool: PgPool,
}

#[derive(Debug, Clone)]
pub struct Group {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Task {
    pub id: String,
    pub description: String,
    /// Carimbo UTC sem fuso, como a coluna guarda.
    pub scheduled_at: Option<NaiveDateTime>,
    pub group_id: Option<String>,
    pub group_name: Option<String>,
    pub priority: String,
    pub recurrence: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BotUser {
    pub id: String,
    pub telegram_id: String,
}

#[derive(Debug, Clone)]
pub struct ReminderSettings {
    pub remind_at_time: bool,
    pub remind_before_enabled: bool,
    pub remind_before_minutes: i64,
    pub remind_days_enabled: bool,
    pub remind_days_before: i64,
    pub notify_push: bool,
    pub notify_telegram: bool,
    pub display_name: Option<String>,
    pub morning_digest_enabled: bool,
    pub morning_digest_time: String,
    pub afternoon_digest_enabled: bool,
    pub afternoon_digest_time: String,
    pub night_digest_enabled: bool,
    pub night_digest_time: String,
    pub notification_style: String,
    pub notified_categories: Vec<String>,
    pub notified_priorities: Vec<String>,
    pub notification_period: String,
    pub digest_today_only: bool,
}

impl Default for ReminderSettings {
    fn default() -> Self {
        Self {
            remind_at_time: true,
            remind_before_enabled: true,
            remind_before_minutes: 30,
            remind_days_enabled: true,
            remind_days_before: 7,
            notify_push: true,
            notify_telegram: true,
            display_name: None,
            morning_digest_enabled: true,
            morning_digest_time: "08:00".into(),
            afternoon_digest_enabled: true,
            afternoon_digest_time: "13:00".into(),
            night_digest_enabled: false,
            night_digest_time: "20:00".into(),
            notification_style: "all".into(),
            notified_categories: Vec::new(),
            notified_priorities: Vec::new(),
            notification_period: "all".into(),
            digest_today_only: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PushSub {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

/// Mesmo formato dos ids das tarefas e grupos do backend e do bot em TS.
fn novo_id() -> String {
    uuid::Uuid::new_v4().to_string().chars().take(8).collect()
}

fn lista_de_texto(v: Option<Json<Value>>) -> Vec<String> {
    match v {
        Some(Json(Value::Array(itens))) => itens
            .into_iter()
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// Plano da conta vinculada (tabela `user_modulos`).
#[derive(Debug, Clone)]
pub struct Conta {
    pub id: i32,
    pub modulos: Vec<String>,
    pub ativo: bool,
    pub ate: Option<chrono::DateTime<chrono::Utc>>,
    pub origem: String,
}

impl Db {
    pub async fn connect(url: &str) -> Result<Self> {
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(url)
            .await
            .context("conectando ao Postgres")?;
        Ok(Self { pool })
    }

    /// Usuários com Telegram vinculado e ao menos uma tarefa.
    ///
    /// O `user_id` das tarefas é o id do LoginHub; o chat real mora em
    /// `user_settings.telegram_id`.
    pub async fn all_bot_users(&self) -> Result<Vec<BotUser>> {
        let rows = sqlx::query(
            "SELECT DISTINCT t.user_id, s.telegram_id
               FROM tasks t
               JOIN user_settings s ON s.loginhub_id::text = t.user_id
              WHERE s.telegram_id IS NOT NULL AND s.telegram_id <> '' \
                AND EXISTS (SELECT 1 FROM user_modulos um WHERE um.loginhub_id = s.loginhub_id AND um.ativo \
                            AND (um.ate IS NULL OR um.ate > now()) AND 'tarefas' = ANY(um.modulos))",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(BotUser {
                    id: r.try_get("user_id")?,
                    telegram_id: r.try_get("telegram_id")?,
                })
            })
            .collect()
    }

    /// Módulos que valem agora para o Telegram vinculado (conta ativa e dentro do prazo). Vazio = sem plano.
    pub async fn modulos_por_telegram(&self, telegram_id: &str) -> Result<Vec<String>> {
        let row = sqlx::query(
            "SELECT um.modulos FROM user_settings s JOIN user_modulos um ON um.loginhub_id = s.loginhub_id \
              WHERE s.telegram_id = $1 AND um.ativo AND (um.ate IS NULL OR um.ate > now()) LIMIT 1",
        )
        .bind(telegram_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| r.try_get("modulos")).transpose()?.unwrap_or_default())
    }

    /// Conta vinculada a este Telegram e o plano que ela tem (mesmo vencido ou desligado), para a "Minha Conta".
    pub async fn conta_por_telegram(&self, telegram_id: &str) -> Result<Option<Conta>> {
        let row = sqlx::query(
            "SELECT s.loginhub_id, um.modulos, um.ativo, um.ate, um.origem \
               FROM user_settings s LEFT JOIN user_modulos um ON um.loginhub_id = s.loginhub_id \
              WHERE s.telegram_id = $1 LIMIT 1",
        )
        .bind(telegram_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(r) = row else { return Ok(None) };
        Ok(Some(Conta {
            id: r.try_get("loginhub_id")?,
            modulos: r.try_get::<Option<Vec<String>>, _>("modulos")?.unwrap_or_default(),
            ativo: r.try_get::<Option<bool>, _>("ativo")?.unwrap_or(false),
            ate: r.try_get("ate")?,
            origem: r.try_get::<Option<String>, _>("origem")?.unwrap_or_default(),
        }))
    }

    /// Dono das linhas: o `loginhub_id` vinculado a este Telegram.
    pub async fn user_by_telegram(&self, telegram_id: &str) -> Result<Option<i32>> {
        let row = sqlx::query("SELECT loginhub_id FROM user_settings WHERE telegram_id = $1 LIMIT 1")
            .bind(telegram_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|r| r.try_get("loginhub_id")).transpose().map_err(Into::into)
    }

    pub async fn create_group(&self, user_id: &str, name: &str) -> Result<Group> {
        let id = novo_id();
        sqlx::query("INSERT INTO task_groups (id, user_id, name, created_at) VALUES ($1, $2, $3, $4)")
            .bind(&id)
            .bind(user_id)
            .bind(name)
            .bind(Utc::now().naive_utc())
            .execute(&self.pool)
            .await?;
        Ok(Group { id, name: name.to_string() })
    }

    pub async fn list_groups(&self, user_id: &str) -> Result<Vec<Group>> {
        let rows = sqlx::query("SELECT id, name FROM task_groups WHERE user_id = $1 ORDER BY created_at ASC")
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|r| Ok(Group { id: r.try_get("id")?, name: r.try_get("name")? }))
            .collect()
    }

    pub async fn add_task(
        &self,
        user_id: &str,
        description: &str,
        scheduled_at: Option<NaiveDateTime>,
        group_id: Option<&str>,
        duration_minutes: Option<i32>,
    ) -> Result<Task> {
        let id = novo_id();
        sqlx::query(
            "INSERT INTO tasks (id, user_id, description, scheduled_at, created_at, group_id, is_flagged, is_urgent, duration_minutes)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(&id)
        .bind(user_id)
        .bind(description)
        .bind(scheduled_at)
        .bind(Utc::now().naive_utc())
        .bind(group_id.filter(|g| !g.is_empty()))
        .bind(false)
        .bind(false)
        .bind(duration_minutes)
        .execute(&self.pool)
        .await?;
        Ok(Task {
            id,
            description: description.to_string(),
            scheduled_at,
            group_id: group_id.map(str::to_string),
            group_name: None,
            priority: "low".into(),
            recurrence: None,
        })
    }

    pub async fn list_tasks(&self, user_id: &str) -> Result<Vec<Task>> {
        let rows = sqlx::query(
            "SELECT t.id, t.description, t.scheduled_at, t.group_id, g.name AS group_name, t.priority, t.recurrence
               FROM tasks t
               LEFT JOIN task_groups g ON t.group_id = g.id
              WHERE t.user_id = $1 AND t.completed_at IS NULL
              ORDER BY t.created_at ASC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                let priority: Option<String> = r.try_get("priority")?;
                Ok(Task {
                    id: r.try_get("id")?,
                    description: r.try_get("description")?,
                    scheduled_at: r.try_get("scheduled_at")?,
                    group_id: r.try_get("group_id")?,
                    group_name: r.try_get("group_name")?,
                    priority: priority.filter(|p| !p.is_empty()).unwrap_or_else(|| "low".into()),
                    recurrence: r.try_get("recurrence")?,
                })
            })
            .collect()
    }

    pub async fn remove_task(&self, user_id: &str, task_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM tasks WHERE user_id = $1 AND id = $2")
            .bind(user_id)
            .bind(task_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn complete_task(&self, user_id: &str, task_id: &str) -> Result<()> {
        sqlx::query("UPDATE tasks SET completed_at = NOW() WHERE user_id = $1 AND id = $2")
            .bind(user_id)
            .bind(task_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn reminder_settings(&self, user_id: &str) -> Result<ReminderSettings> {
        let row = sqlx::query(
            "SELECT remind_at_time, remind_before_enabled, remind_before_minutes,
                    remind_days_enabled, remind_days_before, notify_push, notify_telegram, display_name,
                    morning_digest_enabled, morning_digest_time, afternoon_digest_enabled, afternoon_digest_time,
                    night_digest_enabled, night_digest_time, notification_style, notified_categories,
                    notified_priorities, notification_period, digest_today_only
               FROM reminder_settings WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(r) = row else {
            return Ok(ReminderSettings::default());
        };
        Ok(ReminderSettings {
            remind_at_time: r.try_get("remind_at_time")?,
            remind_before_enabled: r.try_get("remind_before_enabled")?,
            remind_before_minutes: i64::from(r.try_get::<i32, _>("remind_before_minutes")?),
            remind_days_enabled: r.try_get("remind_days_enabled")?,
            remind_days_before: i64::from(r.try_get::<i32, _>("remind_days_before")?),
            notify_push: r.try_get("notify_push")?,
            notify_telegram: r.try_get("notify_telegram")?,
            display_name: r.try_get("display_name")?,
            morning_digest_enabled: r.try_get("morning_digest_enabled")?,
            morning_digest_time: r.try_get("morning_digest_time")?,
            afternoon_digest_enabled: r.try_get("afternoon_digest_enabled")?,
            afternoon_digest_time: r.try_get("afternoon_digest_time")?,
            night_digest_enabled: r.try_get("night_digest_enabled")?,
            night_digest_time: r.try_get("night_digest_time")?,
            notification_style: r.try_get("notification_style")?,
            notified_categories: lista_de_texto(r.try_get("notified_categories")?),
            notified_priorities: lista_de_texto(r.try_get("notified_priorities")?),
            notification_period: r.try_get("notification_period")?,
            digest_today_only: r.try_get("digest_today_only")?,
        })
    }

    pub async fn push_subscriptions(&self, user_id: &str) -> Result<Vec<PushSub>> {
        let rows = sqlx::query("SELECT endpoint, p256dh, auth FROM push_subscriptions WHERE user_id = $1")
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|r| {
                Ok(PushSub {
                    endpoint: r.try_get("endpoint")?,
                    p256dh: r.try_get("p256dh")?,
                    auth: r.try_get("auth")?,
                })
            })
            .collect()
    }

    pub async fn delete_push_subscription(&self, endpoint: &str) -> Result<()> {
        sqlx::query("DELETE FROM push_subscriptions WHERE endpoint = $1")
            .bind(endpoint)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
