//! Cron de lembretes e resumos diários (a cada minuto). Equivale a
//! `cron/notifications.ts`.
//!
//! Um lembrete dispara quando o "gatilho" (horário da tarefa menos o offset)
//! cai exatamente no minuto atual. Todos os cálculos de calendário são feitos
//! em hora de parede de São Paulo (o carimbo da coluna é UTC).

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration as StdDuration;

use anyhow::Result;
use chrono::{Datelike, Duration, NaiveDateTime, Timelike, Utc};
use teloxide::types::ChatId;

use crate::app::App;
use crate::db::{BotUser, ReminderSettings, Task};
use crate::fmt::{carimbo_br, data_hora_br, dia_por_extenso, esc_html, hora_minuto};
use crate::tempo::{self, carimbo_para_parede, dia_da_semana};

// ── ocorrências ─────────────────────────────────────────────────────────────

fn mesmo_minuto(a: NaiveDateTime, b: NaiveDateTime) -> bool {
    a.date() == b.date() && a.hour() == b.hour() && a.minute() == b.minute()
}

/// A tarefa (1ª ocorrência `base`, regra `recorrencia`) cai no dia `hoje`?
fn ocorre_hoje(base: NaiveDateTime, recorrencia: Option<&str>, hoje: NaiveDateTime) -> bool {
    let (dia_base, dia_alvo) = (base.date(), hoje.date());
    let Some(regra) = recorrencia else {
        return dia_base == dia_alvo;
    };
    if dia_alvo < dia_base {
        return false;
    }
    let dow = dia_da_semana(dia_alvo);
    match regra {
        "daily" => true,
        "weekdays" => (1..=5).contains(&dow),
        "weekly" => dia_da_semana(dia_base) == dow,
        "monthly" => dia_base.day() == dia_alvo.day(),
        "yearly" => dia_base.day() == dia_alvo.day() && dia_base.month() == dia_alvo.month(),
        _ => dia_base == dia_alvo,
    }
}

/// Tarefas recorrentes (estilo Google Calendar): `base` é a primeira ocorrência
/// e a regra gera as seguintes. Testa se `alvo` cai numa ocorrência.
fn ocorre_em(base: NaiveDateTime, recorrencia: Option<&str>, alvo: NaiveDateTime) -> bool {
    let Some(regra) = recorrencia else {
        return mesmo_minuto(base, alvo);
    };
    if alvo < base - Duration::seconds(59) {
        return false; // antes da 1ª ocorrência
    }
    if base.hour() != alvo.hour() || base.minute() != alvo.minute() {
        return false;
    }
    let (db, da) = (base.date(), alvo.date());
    let dow = dia_da_semana(da);
    match regra {
        "daily" => true,
        "weekdays" => (1..=5).contains(&dow),
        "weekly" => dia_da_semana(db) == dow,
        "monthly" => db.day() == da.day(),
        "yearly" => db.day() == da.day() && db.month() == da.month(),
        _ => mesmo_minuto(base, alvo),
    }
}

fn parede_da_tarefa(t: &Task) -> Option<NaiveDateTime> {
    t.scheduled_at.map(carimbo_para_parede)
}

// ── texto ───────────────────────────────────────────────────────────────────

fn secao(titulo: &str, tarefas: &[&Task], icone: &str) -> String {
    let mut s = format!("{icone} <b>{titulo}</b>\n");
    if tarefas.is_empty() {
        s += "<i>Nenhuma tarefa.</i>\n\n";
        return s;
    }
    for t in tarefas {
        s += &format!("▫️ {}", esc_html(&t.description));
        if let Some(q) = t.scheduled_at {
            s += &format!(" (⏰ {})", carimbo_br(q));
        }
        if let Some(g) = &t.group_name {
            s += &format!(" <i>[{}]</i>", esc_html(g));
        }
        s.push('\n');
    }
    s.push('\n');
    s
}

fn bom_dia(settings: &ReminderSettings, tarefas: &[Task], agora: NaiveDateTime) -> String {
    let hoje: Vec<&Task> = tarefas
        .iter()
        .filter(|t| parede_da_tarefa(t).is_some_and(|p| ocorre_hoje(p, t.recurrence.as_deref(), agora)))
        .collect();

    let nome = settings
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map_or_else(|| "Patrão".to_string(), esc_html);

    let mut msg = format!(
        "☀️ <b>Bom dia, {nome}!</b>\n📅 {} - {}\n\n",
        agora.format("%d/%m/%Y"),
        dia_por_extenso(agora)
    );

    if hoje.is_empty() {
        msg += "✅ Nenhuma tarefa agendada para hoje. Aproveite o dia! 🎉";
        return msg;
    }
    msg += &format!("🔴 <b>Tarefas do Dia ({})</b>\n", hoje.len());
    for t in hoje {
        msg += &format!("▫️ {}", esc_html(&t.description));
        if let Some(p) = parede_da_tarefa(t) {
            msg += &format!(" (⏰ {})", hora_minuto(p));
            if t.recurrence.is_some() {
                msg += " 🔁";
            }
        }
        if let Some(g) = &t.group_name {
            msg += &format!(" <i>[{}]</i>", esc_html(g));
        }
        msg.push('\n');
    }
    msg
}

/// Resumo da tarde/noite. `None` = nada a enviar.
fn resumo(settings: &ReminderSettings, tarefas: &[Task], rotulo: &str, agora: NaiveDateTime) -> Option<String> {
    let filtradas: Vec<&Task> = if settings.digest_today_only {
        tarefas
            .iter()
            .filter(|t| parede_da_tarefa(t).is_some_and(|p| ocorre_hoje(p, t.recurrence.as_deref(), agora)))
            .collect()
    } else {
        tarefas.iter().collect()
    };
    if filtradas.is_empty() {
        return None;
    }

    let por = |p: &str| filtradas.iter().copied().filter(|t| t.priority == p).collect::<Vec<_>>();
    let baixa: Vec<&Task> = filtradas.iter().copied().filter(|t| t.priority == "low" || t.priority.is_empty()).collect();

    let periodo = if settings.digest_today_only { " (apenas hoje)" } else { "" };
    let mut msg = format!(
        "📋 <b>{rotulo}</b>{periodo}\nTotal de tarefas pendentes: <b>{}</b>\n\n",
        filtradas.len()
    );
    msg += &secao("Prioridade Alta", &por("high"), "🔴");
    msg += &secao("Prioridade Média", &por("medium"), "🟡");
    msg += &secao("Prioridade Baixa", &baixa, "🟢");
    Some(msg)
}

// ── desligados por arquivo ──────────────────────────────────────────────────

pub(crate) fn notificacao_ligada(arquivo: &str, telegram_id: &str) -> bool {
    let Ok(conteudo) = std::fs::read_to_string(arquivo) else { return true };
    match serde_json::from_str::<Vec<String>>(&conteudo) {
        Ok(desligados) => !desligados.iter().collect::<HashSet<_>>().contains(&telegram_id.to_string()),
        Err(e) => {
            tracing::error!("{arquivo} inválido: {e}");
            true
        }
    }
}

// ── laço ────────────────────────────────────────────────────────────────────

pub async fn executar(app: Arc<App>) {
    tracing::info!(
        "✅ Cron: lembretes por minuto (horário / antes / dias antes) via Telegram + Push, além dos resumos diários configurados pelo usuário."
    );
    loop {
        // Acorda no início de cada minuto.
        let seg = u64::from(Utc::now().second());
        let ms = u64::from(Utc::now().timestamp_subsec_millis());
        tokio::time::sleep(StdDuration::from_millis((60 - seg) * 1000 - ms.min(999))).await;

        if let Err(e) = rodada(&app).await {
            tracing::error!("Erro no cron de lembretes: {e:#}");
        }
    }
}

async fn rodada(app: &App) -> Result<()> {
    if let Err(e) = crate::notas::lembretes(app).await {
        tracing::error!("Erro no lembrete de notas: {e:#}");
    }
    if let Err(e) = crate::mail::resumos(app).await {
        tracing::error!("Erro no resumo de e-mail: {e:#}");
    }
    if let Err(e) = crate::mail::avisar_novos(app).await {
        tracing::error!("Erro no aviso de e-mails novos: {e:#}");
    }
    if let Err(e) = crate::mail_money::avisar(app).await {
        tracing::error!("Erro no aviso de movimentação financeira por e-mail: {e:#}");
    }
    let usuarios = app.db.all_bot_users().await?;
    for u in usuarios {
        if let Err(e) = processar(app, &u).await {
            tracing::error!("Erro ao processar lembrete para {}: {e:#}", u.id);
        }
    }
    Ok(())
}

async fn enviar(app: &App, u: &BotUser, texto: &str) -> Result<()> {
    let Ok(chat) = u.telegram_id.parse::<i64>() else {
        tracing::warn!("telegram_id inválido para o usuário {}", u.id);
        return Ok(());
    };
    app.longo(ChatId(chat), texto, None).await
}

fn filtrar(settings: &ReminderSettings, mut tarefas: Vec<Task>, agora: NaiveDateTime) -> Vec<Task> {
    if settings.notification_period == "today" {
        tarefas.retain(|t| parede_da_tarefa(t).is_some_and(|p| p.date() == agora.date()));
    }
    if settings.notification_style == "category" && !settings.notified_categories.is_empty() {
        tarefas.retain(|t| t.group_id.as_ref().is_some_and(|g| settings.notified_categories.contains(g)));
    }
    if settings.notification_style == "priority" && !settings.notified_priorities.is_empty() {
        tarefas.retain(|t| settings.notified_priorities.contains(&t.priority));
    }
    tarefas
}

async fn processar(app: &App, u: &BotUser) -> Result<()> {
    let settings = app.db.reminder_settings(&u.id).await?;
    let tarefas = filtrar(&settings, app.db.list_tasks(&u.id).await?, tempo::agora_local());

    let agora = tempo::agora_local();
    let hhmm = hora_minuto(agora);
    let ligado = notificacao_ligada(&app.cfg.disabled_notifications_file, &u.telegram_id);

    // Resumos diários
    if ligado && settings.notify_telegram {
        if settings.morning_digest_enabled && settings.morning_digest_time == hhmm {
            enviar(app, u, &bom_dia(&settings, &tarefas, agora)).await?;
            tracing::info!("☀️ Bom dia enviado para {}", u.telegram_id);
        }
        if settings.afternoon_digest_enabled && settings.afternoon_digest_time == hhmm
            && let Some(m) = resumo(&settings, &tarefas, "Resumo da Tarde ☀️", agora) {
                enviar(app, u, &m).await?;
            }
        if settings.night_digest_enabled && settings.night_digest_time == hhmm
            && let Some(m) = resumo(&settings, &tarefas, "Resumo da Noite 🌙", agora) {
                enviar(app, u, &m).await?;
            }
    }

    // "X antes do evento" ⇔ o evento ocorre em (agora + X): a mesma checagem de
    // ocorrência serve para tarefas únicas e recorrentes.
    let alvo_antes = agora + Duration::minutes(settings.remind_before_minutes);
    let alvo_dias = agora + Duration::days(settings.remind_days_before);

    let (mut agora_l, mut em_breve, mut em_dias) = (Vec::new(), Vec::new(), Vec::new());
    for t in &tarefas {
        let Some(base) = parede_da_tarefa(t) else { continue };
        let rec = t.recurrence.as_deref();
        if settings.remind_at_time && ocorre_em(base, rec, agora) {
            agora_l.push(t);
        }
        if settings.remind_before_enabled && ocorre_em(base, rec, alvo_antes) {
            em_breve.push(t);
        }
        let pula_dias = matches!(rec, Some("daily" | "weekdays" | "weekly"));
        if settings.remind_days_enabled && !pula_dias && ocorre_em(base, rec, alvo_dias) {
            em_dias.push(t);
        }
    }
    if agora_l.is_empty() && em_breve.is_empty() && em_dias.is_empty() {
        return Ok(());
    }

    // Para recorrentes, a data exibida é a da OCORRÊNCIA (o alvo do gatilho).
    let linha = |t: &Task, quando: NaiveDateTime| {
        let ocorrencia = if t.recurrence.is_some() {
            quando
        } else {
            parede_da_tarefa(t).unwrap_or(quando)
        };
        let mut l = format!("▫️ {} — 📅 {}", esc_html(&t.description), data_hora_br(ocorrencia));
        if t.recurrence.is_some() {
            l += " 🔁";
        }
        if let Some(g) = &t.group_name {
            l += &format!(" <i>[{}]</i>", esc_html(g));
        }
        l
    };
    let juntar = |ts: &[&Task], quando| ts.iter().map(|t| linha(t, quando)).collect::<Vec<_>>().join("\n");
    let nomes = |ts: &[&Task]| ts.iter().map(|t| t.description.as_str()).collect::<Vec<_>>().join(", ");

    let (mut msg, mut push) = (String::new(), Vec::new());
    if !agora_l.is_empty() {
        msg += &format!("⏰ <b>É agora!</b>\n{}\n\n", juntar(&agora_l, agora));
        push.push(format!("⏰ Agora: {}", nomes(&agora_l)));
    }
    if !em_breve.is_empty() {
        msg += &format!(
            "🔜 <b>Em {} minutos</b>\n{}\n\n",
            settings.remind_before_minutes,
            juntar(&em_breve, alvo_antes)
        );
        push.push(format!("🔜 Em {}min: {}", settings.remind_before_minutes, nomes(&em_breve)));
    }
    if !em_dias.is_empty() {
        msg += &format!("📅 <b>Faltam {} dias</b>\n{}\n\n", settings.remind_days_before, juntar(&em_dias, alvo_dias));
        push.push(format!("📅 Em {} dias: {}", settings.remind_days_before, nomes(&em_dias)));
    }

    if settings.notify_telegram && ligado {
        enviar(app, u, msg.trim_end()).await?;
        tracing::info!("⏰ Lembrete (telegram) enviado para {}", u.telegram_id);
    }
    if settings.notify_push {
        app.pusher
            .enviar_ao_usuario(&app.db, &u.id, "⏰ Lembrete de Tarefa", &push.join("\n"))
            .await;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use chrono::NaiveDate;

    fn dt(y: i32, m: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .and_then(|x| x.and_hms_opt(h, mi, 0))
            .unwrap_or_default()
    }

    fn tarefa(desc: &str, prio: &str, quando: Option<NaiveDateTime>, rec: Option<&str>) -> Task {
        Task {
            id: "t".into(),
            description: desc.into(),
            scheduled_at: quando,
            group_id: None,
            group_name: None,
            priority: prio.into(),
            recurrence: rec.map(str::to_string),
        }
    }

    #[test]
    fn unica_so_no_minuto_exato() {
        let base = dt(2026, 12, 2, 10, 30);
        assert!(ocorre_em(base, None, dt(2026, 12, 2, 10, 30)));
        assert!(!ocorre_em(base, None, dt(2026, 12, 2, 10, 31)));
        assert!(!ocorre_em(base, None, dt(2026, 12, 3, 10, 30)));
    }

    #[test]
    fn recorrencias() {
        // 2026-12-02 é quarta-feira.
        let base = dt(2026, 12, 2, 9, 0);
        assert!(ocorre_em(base, Some("daily"), dt(2026, 12, 9, 9, 0)));
        assert!(!ocorre_em(base, Some("daily"), dt(2026, 12, 1, 9, 0))); // antes da 1ª
        assert!(ocorre_em(base, Some("weekly"), dt(2026, 12, 9, 9, 0)));
        assert!(!ocorre_em(base, Some("weekly"), dt(2026, 12, 10, 9, 0)));
        assert!(ocorre_em(base, Some("weekdays"), dt(2026, 12, 4, 9, 0))); // sexta
        assert!(!ocorre_em(base, Some("weekdays"), dt(2026, 12, 5, 9, 0))); // sábado
        assert!(ocorre_em(base, Some("monthly"), dt(2027, 1, 2, 9, 0)));
        assert!(ocorre_em(base, Some("yearly"), dt(2027, 12, 2, 9, 0)));
        assert!(!ocorre_em(base, Some("yearly"), dt(2027, 11, 2, 9, 0)));
        assert!(!ocorre_em(base, Some("daily"), dt(2026, 12, 9, 9, 1)));
    }

    #[test]
    fn ocorrencia_no_dia() {
        let base = dt(2026, 12, 2, 9, 0);
        assert!(ocorre_hoje(base, None, dt(2026, 12, 2, 23, 0)));
        assert!(!ocorre_hoje(base, None, dt(2026, 12, 3, 9, 0)));
        assert!(ocorre_hoje(base, Some("daily"), dt(2026, 12, 20, 8, 0)));
        assert!(!ocorre_hoje(base, Some("daily"), dt(2026, 12, 1, 8, 0)));
    }

    #[test]
    fn resumo_agrupa_por_prioridade_e_respeita_hoje() {
        let agora = dt(2026, 12, 2, 13, 0);
        // carimbo UTC 13:00 = 10:00 em São Paulo, hoje.
        let hoje = tarefa("a", "high", Some(dt(2026, 12, 2, 13, 0)), None);
        let outro_dia = tarefa("b", "low", Some(dt(2026, 12, 9, 13, 0)), None);
        let mut s = ReminderSettings::default();
        let m = resumo(&s, &[hoje.clone(), outro_dia.clone()], "Resumo", agora).unwrap_or_default();
        assert!(m.contains("pendentes: <b>2</b>"));
        s.digest_today_only = true;
        let m = resumo(&s, &[hoje, outro_dia], "Resumo", agora).unwrap_or_default();
        assert!(m.contains("pendentes: <b>1</b>") && m.contains("(apenas hoje)"));
        assert_eq!(resumo(&s, &[], "Resumo", agora), None);
    }

    #[test]
    fn bom_dia_sem_tarefas() {
        let m = bom_dia(&ReminderSettings::default(), &[], dt(2026, 12, 2, 8, 0));
        assert!(m.contains("Bom dia, Patrão!"));
        assert!(m.contains("02/12/2026 - quarta-feira, 02 de dezembro"));
        assert!(m.contains("Nenhuma tarefa agendada para hoje"));
    }

    #[test]
    fn filtros_de_notificacao() {
        let agora = dt(2026, 12, 2, 8, 0);
        let mut a = tarefa("a", "high", Some(dt(2026, 12, 2, 15, 0)), None);
        a.group_id = Some("g1".into());
        let b = tarefa("b", "low", Some(dt(2026, 12, 5, 15, 0)), None);
        let s = ReminderSettings { notification_period: "today".into(), ..Default::default() };
        assert_eq!(filtrar(&s, vec![a.clone(), b.clone()], agora).len(), 1);
        let s = ReminderSettings {
            notification_style: "category".into(),
            notified_categories: vec!["g1".into()],
            ..Default::default()
        };
        assert_eq!(filtrar(&s, vec![a.clone(), b.clone()], agora).len(), 1);
        let s = ReminderSettings {
            notification_style: "priority".into(),
            notified_priorities: vec!["low".into()],
            ..Default::default()
        };
        assert_eq!(filtrar(&s, vec![a, b], agora)[0].description, "b");
    }
}
