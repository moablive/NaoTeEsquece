//! Comandos soltos: /add, /list, /remove e a mensagem de voz fora de wizard.

use anyhow::Result;
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use teloxide::types::ChatId;

use crate::app::App;
use crate::fmt::{carimbo_br, data_hora_br, esc_attr, esc_html};
use crate::tempo::{para_hora_de_parede, parede_para_instante};
use crate::{ai, transcrever};

const NUMEROS: [&str; 11] = ["0️⃣", "1️⃣", "2️⃣", "3️⃣", "4️⃣", "5️⃣", "6️⃣", "7️⃣", "8️⃣", "9️⃣", "🔟"];

fn emoji_numero(n: usize) -> String {
    if n <= 10 {
        return NUMEROS[n].to_string();
    }
    n.to_string()
        .bytes()
        .map(|d| NUMEROS[usize::from(d - b'0')])
        .collect()
}

/// Último token do `/add` como data: ISO com ou sem fuso, ou só a data.
/// Sem fuso vale como UTC (o carimbo que a coluna guarda).
pub fn parse_data_do_comando(s: &str) -> Option<NaiveDateTime> {
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.with_timezone(&Utc).naive_utc());
    }
    for fmt in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(d);
        }
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .ok()
        .map(|d| d.and_time(NaiveTime::MIN))
}

pub(crate) fn argumentos<'a>(texto: &'a str, comando: &str) -> &'a str {
    let resto = texto.trim_start().strip_prefix(comando).unwrap_or(texto);
    // `/add@MeuBot descrição`: descarta o @menção colado ao comando.
    let resto = match resto.strip_prefix('@') {
        Some(r) => r.split_once(char::is_whitespace).map_or("", |(_, tail)| tail),
        None => resto,
    };
    resto.trim()
}

pub async fn adicionar(app: &App, chat: ChatId, tg: i64, texto: &str) -> Result<()> {
    let args = argumentos(texto, "/add");
    if args.is_empty() {
        app.plain(chat, "Formato inválido. Use: /add <descrição> [data/hora]").await?;
        return Ok(());
    }

    let (descricao, quando) = match args.rsplit_once(' ') {
        Some((resto, ultimo)) => match parse_data_do_comando(ultimo) {
            Some(d) => (resto.trim().to_string(), Some(d)),
            None => (args.to_string(), None),
        },
        None => (args.to_string(), None),
    };

    let Some(user_id) = app.user_id(tg).await? else { return Ok(()) };
    let task = app.db.add_task(&user_id, &descricao, quando, None, None).await?;

    let mut msg = format!("✅ Tarefa criada com ID: {}\nDescrição: {}", task.id, task.description);
    if let Some(q) = task.scheduled_at {
        msg += &format!("\nAgendada para: {}", carimbo_br(q));
    }
    app.plain(chat, &msg).await?;
    listar(app, chat, tg).await
}

pub async fn listar(app: &App, chat: ChatId, tg: i64) -> Result<()> {
    let Some(user_id) = app.user_id(tg).await? else { return Ok(()) };
    let groups = app.db.list_groups(&user_id).await?;
    let tasks = app.db.list_tasks(&user_id).await?;

    if groups.is_empty() && tasks.is_empty() {
        app.plain_menu(chat, "Nenhuma tarefa ativa ou lista criada no momento.").await?;
        return Ok(());
    }

    // Todas as listas aparecem, mesmo vazias; tarefas sem lista vão em "Geral".
    let mut agrupado: Vec<(String, Vec<&crate::db::Task>)> = Vec::new();
    for g in &groups {
        if !agrupado.iter().any(|(n, _)| *n == g.name) {
            agrupado.push((g.name.clone(), Vec::new()));
        }
    }
    for t in &tasks {
        let nome = t.group_name.clone().unwrap_or_else(|| "📌 Geral".to_string());
        match agrupado.iter_mut().find(|(n, _)| *n == nome) {
            Some((_, v)) => v.push(t),
            None => agrupado.push((nome, vec![t])),
        }
    }

    let mut msg = String::from("📂 <b>Minhas Listas:</b>\n\n");
    for (nome, itens) in &agrupado {
        msg += &format!("📁 <b>{}</b> ({})\n", esc_html(nome), itens.len());
        if itens.is_empty() {
            msg += "   ▫️ <i>Vazia</i>\n";
        }
        for (i, t) in itens.iter().enumerate() {
            msg += &format!("   ▫️ {} - {}", emoji_numero(i + 1), descricao_formatada(&t.description));
            if let Some(q) = t.scheduled_at {
                msg += &format!(" (⏰ {})", carimbo_br(q));
            }
            msg.push('\n');
        }
        msg.push('\n');
    }

    app.longo(chat, &msg, Some(app.menu_do_chat(chat).await.into())).await
}

/// Descrição que é um link vira "🔗 Acessar Link (domínio)".
fn descricao_formatada(d: &str) -> String {
    if d.starts_with("http")
        && let Ok(url) = reqwest::Url::parse(d)
            && let Some(host) = url.host_str() {
                let dominio = host.strip_prefix("www.").unwrap_or(host);
                return format!("<a href=\"{}\">🔗 Acessar Link ({})</a>", esc_attr(d), esc_html(dominio));
            }
    esc_html(d)
}

pub async fn remover(app: &App, chat: ChatId, tg: i64, texto: &str) -> Result<()> {
    let id = argumentos(texto, "/remove");
    if id.is_empty() {
        app.plain(chat, "Por favor, informe o ID da tarefa. Ex: /remove 123").await?;
        return Ok(());
    }
    let Some(user_id) = app.user_id(tg).await? else { return Ok(()) };
    app.db.remove_task(&user_id, id).await?;
    app.plain_menu(chat, &format!("✅ Tarefa {id} removida com sucesso.")).await?;
    Ok(())
}

/// Baixa e transcreve o áudio de uma mensagem de voz.
pub async fn transcrever_voz(app: &App, file_id: teloxide::types::FileId) -> Result<String> {
    use teloxide::prelude::Requester;
    let arquivo = app.bot.get_file(file_id).await?;
    let audio = transcrever::baixar_arquivo(&app.http, &app.cfg.telegram_token, &arquivo.path).await?;
    transcrever::transcrever_audio(&app.http, app.cfg.groq_api_key.as_deref(), audio).await
}

/// Mensagem de voz fora de wizard: transcreve, entende e cria a tarefa.
pub async fn voz(app: &App, chat: ChatId, tg: i64, file_id: teloxide::types::FileId) -> Result<()> {
    let Some(user_id) = app.user_id(tg).await? else {
        app.plain(chat, "Não foi possível identificar o usuário.").await?;
        return Ok(());
    };

    let espera = app.plain(chat, "🎙️ Processando seu áudio...").await?;

    let resultado: Result<()> = async {
        let transcricao = transcrever_voz(app, file_id).await?;
        if transcricao.trim().is_empty() {
            app.editar_plain(chat, espera.id, "Não consegui escutar nada no áudio.").await?;
            return Ok(());
        }

        app.editar_html(
            chat,
            espera.id,
            &format!("🗣️ <i>\"{}\"</i>\n\n🧠 Entendendo a tarefa...", esc_html(&transcricao)),
        )
        .await?;

        let grupos = app.db.list_groups(&user_id).await?;
        let extraida = ai::extrair_tarefa(&app.http, &app.cfg, &transcricao, &grupos).await?;

        let grupo_id = extraida.group_name.as_ref().and_then(|n| {
            grupos.iter().find(|g| g.name.to_lowercase() == n.to_lowercase()).map(|g| g.id.clone())
        });

        // A IA devolve hora de PAREDE; a coluna guarda UTC — sem esta virada a
        // tarefa aparece 3 horas cedo no calendário.
        let parede = extraida.scheduled_at.as_deref().and_then(para_hora_de_parede);
        // Reunião (hora marcada com outra pessoa) entra com duração, como no antigo
        // "🎤 Reunião por Áudio": todo áudio passa por aqui e já agenda sozinho.
        let duracao = if extraida.reuniao && parede.is_some() {
            Some(extraida.duracao_minutos.unwrap_or(60))
        } else {
            None
        };
        let task = app
            .db
            .add_task(
                &user_id,
                &extraida.description,
                parede.map(|p| parede_para_instante(p).naive_utc()),
                grupo_id.as_deref(),
                duracao.and_then(|d| i32::try_from(d).ok()),
            )
            .await?;

        let mut final_msg = format!(
            "{}\n\n📝 <b>Descrição:</b> {}\n📁 <b>Lista:</b> {}\n",
            if duracao.is_some() { "✅ <b>Reunião agendada por voz!</b>" } else { "✅ <b>Tarefa adicionada por voz!</b>" },
            esc_html(&task.description),
            esc_html(extraida.group_name.as_deref().unwrap_or("Geral"))
        );
        if let Some(p) = parede {
            // A hora de parede é a que a pessoa falou e que o app desenha.
            final_msg += &format!("⏰ <b>Agendada para:</b> {}", data_hora_br(p));
        }
        app.editar_html(chat, espera.id, &final_msg).await?;
        listar(app, chat, tg).await
    }
    .await;

    if let Err(e) = resultado {
        tracing::error!("Erro no processamento de voz: {e:#}");
        app.plain(chat, &format!("Ocorreu um erro ao processar o áudio: {e}")).await?;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn emoji_de_numero() {
        assert_eq!(emoji_numero(1), "1️⃣");
        assert_eq!(emoji_numero(10), "🔟");
        assert_eq!(emoji_numero(12), "1️⃣2️⃣");
    }

    #[test]
    fn argumentos_do_comando() {
        assert_eq!(argumentos("/add comprar pão", "/add"), "comprar pão");
        assert_eq!(argumentos("/add@MeuBot comprar pão", "/add"), "comprar pão");
        assert_eq!(argumentos("/add", "/add"), "");
        assert_eq!(argumentos("/remove abc123", "/remove"), "abc123");
    }

    #[test]
    fn data_do_comando() {
        let esperado = NaiveDate::from_ymd_opt(2026, 6, 25).and_then(|d| d.and_hms_opt(10, 0, 0));
        assert_eq!(parse_data_do_comando("2026-06-25T10:00:00"), esperado);
        assert_eq!(parse_data_do_comando("2026-06-25T07:00:00-03:00"), esperado);
        assert_eq!(
            parse_data_do_comando("2026-06-25"),
            NaiveDate::from_ymd_opt(2026, 6, 25).and_then(|d| d.and_hms_opt(0, 0, 0))
        );
        assert_eq!(parse_data_do_comando("pão"), None);
    }

    #[test]
    fn link_vira_atalho() {
        assert_eq!(
            descricao_formatada("https://www.exemplo.com/a?b=1"),
            "<a href=\"https://www.exemplo.com/a?b=1\">🔗 Acessar Link (exemplo.com)</a>"
        );
        assert_eq!(descricao_formatada("a < b"), "a &lt; b");
        assert_eq!(descricao_formatada("httpx sem url"), "httpx sem url");
    }
}
