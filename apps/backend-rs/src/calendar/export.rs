//! Feed .ics exportado: as tarefas agendadas e os lançamentos do Dinheiro do usuário para
//! Google/Outlook/Apple. O financeiro entra como evento de dia inteiro: o que importa em conta a
//! pagar é o DIA, não a hora (a hora do lançamento é meio-dia de conveniência).
//!
//! O feed é público por token (`routes/feed.rs`), então a camada Dinheiro é **opt-in**:
//! `user_prefs.ics_export_money` (padrão `false`) + módulo `dinheiro` contratado.

use chrono::{Duration, NaiveDateTime, Utc};
use sqlx::PgPool;

/// Recorrência simplificada do TodoAPP → RRULE (RFC 5545), para o outro lado
/// repetir o evento nativamente em vez de receber só a primeira ocorrência.
fn rrule(recurrence: &str) -> Option<&'static str> {
    Some(match recurrence {
        "daily" => "FREQ=DAILY",
        "weekdays" => "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
        "weekly" => "FREQ=WEEKLY",
        "monthly" => "FREQ=MONTHLY",
        "yearly" => "FREQ=YEARLY",
        _ => return None,
    })
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace('\n', "\\n")
}

/// Dobra a linha em 75 octetos sem partir um caractere UTF-8 ao meio.
fn fold(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + line.len() / 70 * 3);
    let mut octets = 0usize;
    for ch in line.chars() {
        let width = ch.len_utf8();
        if octets + width > 75 {
            out.push_str("\r\n ");
            octets = 1;
        }
        out.push(ch);
        octets += width;
    }
    out
}

fn duration(minutes: i32) -> String {
    let (h, m) = (minutes / 60, minutes % 60);
    match (h, m) {
        (0, m) => format!("PT{m}M"),
        (h, 0) => format!("PT{h}H"),
        (h, m) => format!("PT{h}H{m}M"),
    }
}

type TaskRow = (String, String, Option<String>, NaiveDateTime, Option<i32>, Option<String>, Option<NaiveDateTime>);

/// Lançamento do Dinheiro no feed: dia inteiro, com valor no título.
struct MoneyRow {
    id: String,
    description: String,
    date: chrono::NaiveDate,
    amount: String,
    expense: bool,
    pending: bool,
    category: Option<String>,
    account: Option<String>,
}

/// "199,90" a partir de "-199.90" (sem float: é dinheiro).
fn brl(amount: &str) -> String {
    let limpo = amount.trim().trim_start_matches('-');
    let (inteiro, centavos) = limpo.split_once('.').unwrap_or((limpo, "00"));
    let mut com_ponto = String::new();
    for (i, c) in inteiro.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            com_ponto.push('.');
        }
        com_ponto.push(c);
    }
    let inteiro: String = com_ponto.chars().rev().collect();
    let centavos: String = centavos.chars().chain("00".chars()).take(2).collect();
    format!("R$ {inteiro},{centavos}")
}

struct Row {
    id: String,
    description: String,
    details: Option<String>,
    scheduled_at: NaiveDateTime,
    duration_minutes: Option<i32>,
    recurrence: Option<String>,
    completed: bool,
}

/// Uma tarefa recorrente nunca é cortada pelo filtro de 30 dias: a série pode ter
/// ocorrências futuras mesmo que a primeira data seja antiga.
pub async fn generate_user_ics_feed(db: &PgPool, user_id: &str) -> Result<String, sqlx::Error> {
    let since = (Utc::now() - Duration::days(30)).naive_utc();
    let rows: Vec<TaskRow> =
        sqlx::query_as(
            "SELECT id, description, details, scheduled_at, duration_minutes, recurrence, completed_at \
             FROM tasks WHERE user_id = $1 AND scheduled_at IS NOT NULL \
               AND (recurrence IS NOT NULL OR scheduled_at >= $2) \
             ORDER BY scheduled_at",
        )
        .bind(user_id)
        .bind(since)
        .fetch_all(db)
        .await?;

    let rows = rows.into_iter().map(|(id, description, details, scheduled_at, duration_minutes, recurrence, done)| Row {
        id,
        description,
        details,
        scheduled_at,
        duration_minutes,
        recurrence,
        completed: done.is_some(),
    });
    let dinheiro = lancamentos_do_feed(db, user_id).await?;
    Ok(render(rows, dinheiro.into_iter(), Utc::now().naive_utc()))
}

/// Lançamentos do Dinheiro que entram no feed: a mesma janela das tarefas para trás (30 dias) e
/// um ano para a frente — conta a pagar futura é justamente o que se quer ver no calendário.
/// Sem filtro de conta, empresa ou categoria: lançamento sem conta também aparece.
async fn lancamentos_do_feed(db: &PgPool, user_id: &str) -> Result<Vec<MoneyRow>, sqlx::Error> {
    // `user_id` das tarefas é o id do LoginHUB em texto; o financeiro guarda o mesmo id como int.
    let Ok(loginhub_id) = user_id.parse::<i32>() else {
        return Ok(Vec::new());
    };
    // Este feed é PÚBLICO por token: o financeiro só entra se o dono tiver o módulo `dinheiro` e
    // tiver ligado a exportação (`ics_export_money`, padrão false). Quem gerou o token para ver
    // tarefas no Google Calendar não passa a entregar o extrato de brinde.
    let liberado: Option<(bool,)> = sqlx::query_as(
        "SELECT coalesce(p.ics_export_money, false) AND EXISTS ( \
                  SELECT 1 FROM user_modulos m \
                   WHERE m.loginhub_id = $2 AND 'dinheiro' = ANY (m.modulos)) \
           FROM user_prefs p WHERE p.user_id = $1",
    )
    .bind(user_id)
    .bind(loginhub_id)
    .fetch_optional(db)
    .await?;
    if !liberado.is_some_and(|(b,)| b) {
        return Ok(Vec::new());
    }
    let de = (Utc::now() - Duration::days(30)).date_naive();
    let ate = (Utc::now() + Duration::days(365)).date_naive();
    type Linha = (
        uuid::Uuid,
        String,
        chrono::NaiveDate,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    );
    let linhas: Vec<Linha> = sqlx::query_as(
        "SELECT t.id, t.description, (t.occurred_at AT TIME ZONE 'America/Sao_Paulo')::date, \
                t.amount::text, t.type::text, t.status::text, c.name, a.name \
           FROM money_transactions t \
           LEFT JOIN money_categories c ON c.id = t.category_id \
           LEFT JOIN money_accounts a ON a.id = t.account_id \
          WHERE t.loginhub_id = $1 \
            AND (t.occurred_at AT TIME ZONE 'America/Sao_Paulo')::date BETWEEN $2 AND $3 \
          ORDER BY t.occurred_at LIMIT 1000",
    )
    .bind(loginhub_id)
    .bind(de)
    .bind(ate)
    .fetch_all(db)
    .await?;
    Ok(linhas
        .into_iter()
        .map(|(id, description, date, amount, tipo, status, category, account)| MoneyRow {
            id: id.to_string(),
            description,
            date,
            amount,
            expense: tipo == "expense",
            pending: status == "pending",
            category,
            account,
        })
        .collect())
}

fn render(rows: impl Iterator<Item = Row>, dinheiro: impl Iterator<Item = MoneyRow>, now: NaiveDateTime) -> String {
    let stamp = now.format("%Y%m%dT%H%M%SZ").to_string();
    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".into(),
        "VERSION:2.0".into(),
        "PRODID:-//TodoAPP//Calendar Export//PT-BR".into(),
    ];
    for t in rows {
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:{}", t.id));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!("DTSTART:{}", t.scheduled_at.format("%Y%m%dT%H%M%SZ")));
        lines.push(format!("DURATION:{}", duration(t.duration_minutes.filter(|d| *d > 0).unwrap_or(60))));
        lines.push(format!("SUMMARY:{}", escape(&t.description)));
        if let Some(d) = t.details.as_deref().filter(|d| !d.is_empty()) {
            lines.push(format!("DESCRIPTION:{}", escape(d)));
        }
        lines.push(format!("STATUS:{}", if t.completed { "CONFIRMED" } else { "TENTATIVE" }));
        if let Some(rule) = t.recurrence.as_deref().and_then(rrule) {
            lines.push(format!("RRULE:{rule}"));
        }
        lines.push("END:VEVENT".into());
    }
    // Camada Dinheiro: dia inteiro, do dia do vencimento (pendente) ou do movimento (pago).
    for m in dinheiro {
        let dia = m.date.format("%Y%m%d").to_string();
        let fim = (m.date + Duration::days(1)).format("%Y%m%d").to_string();
        let selo = match (m.expense, m.pending) {
            (true, true) => "🔴",
            (true, false) => "💸",
            (false, true) => "🟢",
            (false, false) => "💰",
        };
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:money-tx-{}", m.id));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!("DTSTART;VALUE=DATE:{dia}"));
        lines.push(format!("DTEND;VALUE=DATE:{fim}"));
        lines.push(format!(
            "SUMMARY:{}",
            escape(&format!("{selo} {} · {}", brl(&m.amount), m.description))
        ));
        let detalhe = [
            m.category.as_deref().map(|c| format!("Categoria: {c}")),
            Some(match m.account.as_deref() {
                Some(a) => format!("Conta: {a}"),
                // Sem conta não é erro: só não mexe em saldo até o dono escolher.
                None => "Conta: sem conta (não mexe em saldo)".to_string(),
            }),
            Some(format!(
                "Situação: {}",
                if m.pending { "pendente" } else { "pago" }
            )),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
        lines.push(format!("DESCRIPTION:{}", escape(&detalhe)));
        lines.push(format!(
            "STATUS:{}",
            if m.pending { "TENTATIVE" } else { "CONFIRMED" }
        ));
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());

    let mut out = lines.iter().map(|l| fold(l)).collect::<Vec<_>>().join("\r\n");
    out.push_str("\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn dt(h: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(h, 30, 0).unwrap()
    }

    #[test]
    fn renders_event_with_recurrence_and_escaping() {
        let rows = vec![Row {
            id: "abc12345".into(),
            description: "Reunião; com, vírgula".into(),
            details: Some("linha1\nlinha2".into()),
            scheduled_at: dt(9),
            duration_minutes: Some(90),
            recurrence: Some("weekdays".into()),
            completed: false,
        }];
        let ics = render(rows.into_iter(), std::iter::empty(), dt(12));
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(ics.contains("UID:abc12345\r\n"));
        assert!(ics.contains("DTSTART:20261202T093000Z\r\n"));
        assert!(ics.contains("DURATION:PT1H30M\r\n"));
        assert!(ics.contains("SUMMARY:Reunião\\; com\\, vírgula\r\n"));
        assert!(ics.contains("DESCRIPTION:linha1\\nlinha2\r\n"));
        assert!(ics.contains("RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR\r\n"));
        assert!(ics.contains("STATUS:TENTATIVE\r\n"));
        assert!(ics.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
    }

    /// O lançamento do Dinheiro (inclusive o que veio de e-mail, sem conta) entra no feed como
    /// evento de dia inteiro — é o calendário que o dono vê no Google/Apple.
    #[test]
    fn money_entra_como_dia_inteiro_mesmo_sem_conta() {
        let m = vec![
            MoneyRow {
                id: "43c333e0-1980-4c9e-ac0d-1d46a14f09cf".into(),
                description: "[E-mail] Fatura de cartão · Mercado Pago".into(),
                date: NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(),
                amount: "-199.90".into(),
                expense: true,
                pending: true,
                category: Some("FATURAS 💳".into()),
                account: Some("Mercado Pago".into()),
            },
            MoneyRow {
                id: "7f7a418b-48a8-4fc4-a650-51ddf4f5346d".into(),
                description: "Salário".into(),
                date: NaiveDate::from_ymd_opt(2026, 12, 5).unwrap(),
                amount: "12345.67".into(),
                expense: false,
                pending: false,
                category: None,
                account: None,
            },
        ];
        let ics = render(std::iter::empty(), m.into_iter(), dt(12));
        assert!(ics.contains("UID:money-tx-43c333e0-1980-4c9e-ac0d-1d46a14f09cf\r\n"), "{ics}");
        assert!(ics.contains("DTSTART;VALUE=DATE:20261221\r\n"), "{ics}");
        assert!(ics.contains("DTEND;VALUE=DATE:20261222\r\n"), "{ics}");
        assert!(ics.contains("SUMMARY:🔴 R$ 199\\,90 · [E-mail] Fatura de cartão · Mercado Pago"), "{ics}");
        assert!(ics.contains("Categoria: FATURAS 💳"), "{ics}");
        assert!(ics.contains("Conta: Mercado Pago"), "{ics}");
        assert!(ics.contains("STATUS:TENTATIVE"), "{ics}");
        // sem conta aparece do mesmo jeito, só avisando que não mexe em saldo
        assert!(ics.contains("Conta: sem conta (não mexe em saldo)"), "{ics}");
        assert!(ics.contains("SUMMARY:💰 R$ 12.345\\,67 · Salário"), "{ics}");
    }

    #[test]
    fn valor_em_reais_sem_float() {
        assert_eq!(brl("-199.90"), "R$ 199,90");
        assert_eq!(brl("12345.67"), "R$ 12.345,67");
        assert_eq!(brl("1000000.00"), "R$ 1.000.000,00");
        assert_eq!(brl("5"), "R$ 5,00");
        assert_eq!(brl("-0.01"), "R$ 0,01");
    }

    #[test]
    fn empty_feed_is_a_valid_calendar() {
        let ics = render(std::iter::empty(), std::iter::empty(), dt(12));
        assert_eq!(ics, "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//TodoAPP//Calendar Export//PT-BR\r\nEND:VCALENDAR\r\n");
    }

    #[test]
    fn long_lines_fold_at_75_octets_on_char_boundaries() {
        let folded = fold(&format!("SUMMARY:{}", "ã".repeat(60)));
        for part in folded.split("\r\n") {
            assert!(part.len() <= 76, "{}", part.len());
        }
        assert_eq!(folded.replace("\r\n ", ""), format!("SUMMARY:{}", "ã".repeat(60)));
    }

    #[test]
    fn duration_formats() {
        assert_eq!(duration(60), "PT1H");
        assert_eq!(duration(45), "PT45M");
        assert_eq!(duration(125), "PT2H5M");
    }
}
