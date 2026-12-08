//! Consultas das notas (tabelas `notes`, `note_workspaces`, `note_reminder_settings`).
//! O schema é do backend (migração 0004); o bot só lê e cria nota.

use anyhow::Result;
use chrono::{DateTime, Utc};
use sqlx::Row;

use crate::db::Db;

#[derive(Debug, Clone)]
pub struct NotaResumo {
    pub title: String,
    pub icon: Option<String>,
    pub is_favorite: bool,
    pub is_evergreen: bool,
    pub updated_at: DateTime<Utc>,
    pub parent_title: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WorkspaceResumo {
    pub name: String,
    pub icon: Option<String>,
    pub child_count: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct LembreteNota {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub remind_at: DateTime<Utc>,
    pub telegram_id: String,
}

fn nota_de(r: &sqlx::postgres::PgRow) -> Result<NotaResumo> {
    Ok(NotaResumo {
        title: r.try_get("title")?,
        icon: r.try_get("icon")?,
        is_favorite: r.try_get("is_favorite")?,
        is_evergreen: r.try_get("is_evergreen")?,
        updated_at: r.try_get("updated_at")?,
        parent_title: r.try_get("parent_title")?,
    })
}

impl Db {
    /// Mais recentes (sem as da lixeira) e o total.
    pub async fn notas_recentes(&self, user_id: &str, limite: i64) -> Result<(Vec<NotaResumo>, i64)> {
        let rows = sqlx::query(
            "SELECT n.title, n.icon, n.is_favorite, n.is_evergreen, n.updated_at, p.title AS parent_title \
               FROM notes n LEFT JOIN notes p ON p.id = n.parent_id \
              WHERE n.user_id = $1 AND n.deleted_at IS NULL ORDER BY n.updated_at DESC LIMIT $2",
        )
        .bind(user_id)
        .bind(limite)
        .fetch_all(&self.pool)
        .await?;
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notes WHERE user_id = $1 AND deleted_at IS NULL")
            .bind(user_id)
            .fetch_one(&self.pool)
            .await?;
        Ok((rows.iter().map(nota_de).collect::<Result<_>>()?, total))
    }

    /// Busca por título; `padrao` já vem com `%` e escapes (ver `notas::padrao_like`).
    pub async fn buscar_notas(&self, user_id: &str, padrao: &str, limite: i64) -> Result<Vec<NotaResumo>> {
        let rows = sqlx::query(
            "SELECT n.title, n.icon, n.is_favorite, n.is_evergreen, n.updated_at, p.title AS parent_title \
               FROM notes n LEFT JOIN notes p ON p.id = n.parent_id \
              WHERE n.user_id = $1 AND n.deleted_at IS NULL AND n.title ILIKE $2 ESCAPE '\\' \
              ORDER BY n.updated_at DESC LIMIT $3",
        )
        .bind(user_id)
        .bind(padrao)
        .bind(limite)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(nota_de).collect()
    }

    pub async fn workspaces_de_notas(&self, user_id: &str, limite: i64) -> Result<(Vec<WorkspaceResumo>, i64)> {
        let rows = sqlx::query(
            "SELECT w.name, w.icon, w.created_at, \
                    (SELECT COUNT(*) FROM notes n WHERE n.workspace_id = w.id AND n.deleted_at IS NULL) AS child_count \
               FROM note_workspaces w WHERE w.user_id = $1 ORDER BY w.\"order\" ASC, w.created_at ASC LIMIT $2",
        )
        .bind(user_id)
        .bind(limite)
        .fetch_all(&self.pool)
        .await?;
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM note_workspaces WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&self.pool)
            .await?;
        let itens = rows
            .iter()
            .map(|r| {
                Ok(WorkspaceResumo {
                    name: r.try_get("name")?,
                    icon: r.try_get("icon")?,
                    child_count: r.try_get("child_count")?,
                    created_at: r.try_get("created_at")?,
                })
            })
            .collect::<Result<_>>()?;
        Ok((itens, total))
    }

    /// Cria uma nota na raiz do primeiro workspace do usuário (ou sem workspace),
    /// no fim da fila, como a tela faz. Devolve o id.
    pub async fn criar_nota(&self, user_id: &str, titulo: &str, conteudo: Option<&str>) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO notes (id, user_id, title, content, workspace_id, \"order\") \
             VALUES ($1, $2::varchar, $3, $4, \
                     (SELECT id FROM note_workspaces WHERE user_id = $2::varchar ORDER BY \"order\" ASC, created_at ASC LIMIT 1), \
                     (SELECT COALESCE(MAX(\"order\"), -1) + 1 FROM notes \
                       WHERE user_id = $2::varchar AND parent_id IS NULL AND deleted_at IS NULL))",
        )
        .bind(&id)
        .bind(user_id)
        .bind(titulo)
        .bind(conteudo)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    /// Lembretes de nota que venceram na última hora e ainda não foram avisados
    /// por Telegram (ou foram reagendados depois do último aviso).
    pub async fn lembretes_de_nota_vencidos(&self) -> Result<Vec<LembreteNota>> {
        let rows = sqlx::query(
            "SELECT n.id, n.title, n.icon, n.remind_at, s.telegram_id \
               FROM notes n \
               JOIN user_settings s ON s.loginhub_id::text = n.user_id \
               LEFT JOIN note_reminder_settings r ON r.user_id = n.user_id \
              WHERE n.deleted_at IS NULL \
                AND n.remind_at <= now() AND n.remind_at > now() - interval '1 hour' \
                AND (n.telegram_reminder_sent_at IS NULL OR n.telegram_reminder_sent_at < n.remind_at) \
                AND s.telegram_id IS NOT NULL AND s.telegram_id <> '' \
                AND COALESCE(r.notify_telegram, true) \
                AND EXISTS (SELECT 1 FROM user_modulos um WHERE um.loginhub_id = s.loginhub_id AND um.ativo \
                            AND (um.ate IS NULL OR um.ate > now()) AND 'notas' = ANY(um.modulos))",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|r| {
                Ok(LembreteNota {
                    id: r.try_get("id")?,
                    title: r.try_get("title")?,
                    icon: r.try_get("icon")?,
                    remind_at: r.try_get("remind_at")?,
                    telegram_id: r.try_get("telegram_id")?,
                })
            })
            .collect()
    }

    /// Reivindica o aviso antes de enviar (no máximo uma vez). `false` = outro
    /// processo já avisou este lembrete.
    pub async fn reivindicar_lembrete_telegram(&self, nota_id: &str) -> Result<bool> {
        let r = sqlx::query(
            "UPDATE notes SET telegram_reminder_sent_at = now() \
              WHERE id = $1 AND (telegram_reminder_sent_at IS NULL OR telegram_reminder_sent_at < remind_at)",
        )
        .bind(nota_id)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() > 0)
    }
}
