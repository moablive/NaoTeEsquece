//! Próximos lançamentos: transações pendentes + empréstimos + faturas + assinaturas
//! (equivale a `utils/upcoming.ts`).

use crate::money::api::{Api, ApiResult, num, texto};
use crate::money::jsdate;
use chrono::{DateTime, NaiveDateTime, Utc};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Upcoming {
    pub description: String,
    pub amount: f64,
    pub kind: String,
    pub occurred_at: String,
    pub category_id: Option<String>,
    pub is_loan: bool,
    pub is_credit_card: bool,
    pub is_subscription: bool,
}

fn campo<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `valor || fallback` do JS para dias (0/null/ausente cai no fallback).
fn dia_ou(v: &Value, fallback: i32) -> i32 {
    let n = num(v);
    if n.is_finite() && n != 0.0 { n as i32 } else { fallback }
}

/// Próxima data de vencimento: dia `dia` deste mês ao meio-dia local; se já passou (antes de hoje 00:00), mês que vem.
fn proximo_vencimento(hoje: &NaiveDateTime, dia: i32) -> NaiveDateTime {
    let mut d = jsdate::norm(
        chrono::Datelike::year(hoje),
        chrono::Datelike::month0(hoje) as i32,
        dia,
        12,
        0,
        0,
        0,
    );
    if d < *hoje {
        d = jsdate::add_month(&d);
    }
    d
}

pub struct UpcomingResult {
    pub items: Vec<Upcoming>,
    pub categorias: HashMap<String, Value>,
}

/// Quanto tempo para trás o aviso diário olha atrás de pendência vencida.
pub const DIAS_VENCIDOS: i64 = 60;
/// Quantos itens vencidos aparecem listados no aviso (o total soma TODOS, não só estes).
pub const MAX_VENCIDOS_LISTADOS: usize = 10;

/// Lançamentos **pendentes com data já passada** — conta a pagar que venceu e ninguém baixou.
/// O aviso diário só olhava de hoje para a frente, então uma fatura vencida ontem sumia do radar.
pub async fn get_vencidos(
    api: &Api,
    id: &str,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> ApiResult<UpcomingResult> {
    let (from_s, to_s) = (jsdate::iso(&from), jsdate::iso(&to));
    let rota = format!("/transactions?status=pending&sort=date_asc&limit=100&from={from_s}&to={to_s}");
    let (tx, cats) = tokio::try_join!(api.get(&rota, id), api.get("/categories", id))?;
    let categorias: HashMap<String, Value> = cats
        .as_array()
        .map(|a| a.iter().map(|c| (texto(campo(c, "id")), c.clone())).collect())
        .unwrap_or_default();
    let vazio = vec![];
    // Só DESPESA vencida: receita pendente antiga (um recebimento que não caiu) não é conta a
    // pagar e, somada junto, inverteria o total.
    let items: Vec<Upcoming> = tx
        .as_array()
        .unwrap_or(&vazio)
        .iter()
        .filter(|t| texto(campo(t, "type")) == "expense")
        .map(|t| Upcoming {
            description: texto(campo(t, "description")),
            amount: num(campo(t, "amount")),
            kind: texto(campo(t, "type")),
            occurred_at: texto(campo(t, "occurredAt")),
            category_id: Some(texto(campo(t, "categoryId"))).filter(|s| !s.is_empty()),
            is_loan: false,
            is_credit_card: false,
            is_subscription: false,
        })
        .collect();
    Ok(UpcomingResult { items, categorias })
}

fn dia_do_mes(iso: &str) -> u32 {
    iso.get(8..10).and_then(|s| s.parse().ok()).unwrap_or(0)
}

/// Ordena por dia do mês e depois pelo instante (como o `sort` do Node).
fn ordenar(items: &mut [Upcoming]) {
    items.sort_by(|a, b| {
        let (da, db) = (dia_do_mes(&a.occurred_at), dia_do_mes(&b.occurred_at));
        da.cmp(&db).then_with(|| {
            let ta = jsdate::parse(&a.occurred_at).map(|d| d.timestamp_millis());
            let tb = jsdate::parse(&b.occurred_at).map(|d| d.timestamp_millis());
            ta.cmp(&tb)
        })
    });
}

pub async fn get_upcoming(api: &Api, id: &str, from: DateTime<Utc>, to: DateTime<Utc>) -> ApiResult<UpcomingResult> {
    let (from_s, to_s) = (jsdate::iso(&from), jsdate::iso(&to));
    let rota_tx = format!("/transactions?status=pending&sort=date_asc&limit=100&from={from_s}&to={to_s}");
    let (tx, cats, loans, subs, accs) = tokio::try_join!(
        api.get(&rota_tx, id),
        api.get("/categories", id),
        api.get("/loans/summary", id),
        api.get("/subscriptions/summary", id),
        api.get("/accounts", id),
    )?;
    let categorias: HashMap<String, Value> = cats
        .as_array()
        .map(|a| a.iter().map(|c| (texto(campo(c, "id")), c.clone())).collect())
        .unwrap_or_default();

    let vazio = vec![];
    let mut items: Vec<Upcoming> = tx
        .as_array()
        .unwrap_or(&vazio)
        .iter()
        .map(|t| Upcoming {
            description: texto(campo(t, "description")),
            amount: num(campo(t, "amount")),
            kind: texto(campo(t, "type")),
            occurred_at: texto(campo(t, "occurredAt")),
            category_id: Some(texto(campo(t, "categoryId"))).filter(|s| !s.is_empty()),
            is_loan: false,
            is_credit_card: false,
            is_subscription: false,
        })
        .collect();

    // Empréstimos ativos dentro da janela.
    for loan in loans.get("items").and_then(Value::as_array).unwrap_or(&vazio) {
        if texto(campo(loan, "status")) != "active" {
            continue;
        }
        let data = texto(campo(loan, "date"));
        let Some(d) = jsdate::parse(&data) else { continue };
        if d < from || d > to {
            continue;
        }
        let kind = if texto(campo(loan, "type")) == "received" {
            "expense"
        } else {
            "income"
        };
        let valor = num(campo(loan, "amount")).abs();
        items.push(Upcoming {
            description: texto(campo(loan, "description")),
            amount: if kind == "expense" { -valor } else { valor },
            kind: kind.into(),
            occurred_at: data,
            category_id: None,
            is_loan: true,
            is_credit_card: false,
            is_subscription: false,
        });
    }

    let hoje = jsdate::set_hours(&jsdate::now_local(), 0, 0, 0);
    let hoje = jsdate::norm(
        chrono::Datelike::year(&hoje),
        chrono::Datelike::month0(&hoje) as i32,
        chrono::Datelike::day(&hoje) as i32,
        0,
        0,
        0,
        0,
    );

    // Faturas de cartão com saldo.
    for card in accs.as_array().unwrap_or(&vazio) {
        if texto(campo(card, "type")) != "credit_card" || num(campo(card, "currentBalance")) == 0.0 {
            continue;
        }
        let dia = dia_ou(campo(card, "dueDay"), dia_ou(campo(card, "closingDay"), 1));
        let venc = jsdate::to_utc(&proximo_vencimento(&hoje, dia));
        if venc < from || venc > to {
            continue;
        }
        items.push(Upcoming {
            description: format!("Fatura {}", texto(campo(card, "name"))),
            amount: -num(campo(card, "currentBalance")).abs(),
            kind: "expense".into(),
            occurred_at: jsdate::iso(&venc),
            category_id: None,
            is_loan: false,
            is_credit_card: true,
            is_subscription: false,
        });
    }

    // Assinaturas ativas.
    for sub in subs.get("items").and_then(Value::as_array).unwrap_or(&vazio) {
        if texto(campo(sub, "status")) != "active" {
            continue;
        }
        let dia = dia_ou(campo(sub, "billingDay"), 1);
        let venc = jsdate::to_utc(&proximo_vencimento(&hoje, dia));
        if venc < from || venc > to {
            continue;
        }
        let tipo = Some(texto(campo(sub, "type")))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "expense".into());
        let valor = num(campo(sub, "amount")).abs();
        let cat = texto(campo(sub, "categoryId"));
        items.push(Upcoming {
            description: texto(campo(sub, "description")),
            amount: if texto(campo(sub, "type")) == "expense" {
                -valor
            } else {
                valor
            },
            kind: tipo,
            occurred_at: jsdate::iso(&venc),
            category_id: Some(cat).filter(|s| !s.is_empty()),
            is_loan: false,
            is_credit_card: false,
            is_subscription: true,
        });
    }

    ordenar(&mut items);
    Ok(UpcomingResult { items, categorias })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn n(y: i32, m: u32, d: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(0, 0, 0).unwrap()
    }

    fn meio_dia(y: i32, m: u32, d: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(12, 0, 0).unwrap()
    }

    #[test]
    fn vencimento_passado_vai_para_o_mes_seguinte() {
        let v = proximo_vencimento(&n(2026, 12, 20), 5);
        assert_eq!(v, meio_dia(2027, 1, 5));
        let v = proximo_vencimento(&n(2026, 12, 2), 5);
        assert_eq!(v, meio_dia(2026, 12, 5));
        // dia 31 em mês de 30 dias estoura para o mês seguinte (como o JS)
        let v = proximo_vencimento(&n(2026, 11, 1), 31);
        assert_eq!(v, meio_dia(2026, 12, 1));
    }

    #[test]
    fn ordena_por_dia_do_mes() {
        let mk = |d: &str| Upcoming {
            description: d.into(),
            amount: 1.0,
            kind: "expense".into(),
            occurred_at: d.into(),
            category_id: None,
            is_loan: false,
            is_credit_card: false,
            is_subscription: false,
        };
        let mut v = vec![
            mk("2026-12-20T12:00:00.000Z"),
            mk("2027-01-05T12:00:00.000Z"),
            mk("2026-12-05T12:00:00.000Z"),
        ];
        ordenar(&mut v);
        assert_eq!(v[0].occurred_at, "2026-12-05T12:00:00.000Z");
        assert_eq!(v[1].occurred_at, "2027-01-05T12:00:00.000Z");
        assert_eq!(v[2].occurred_at, "2026-12-20T12:00:00.000Z");
    }

    #[test]
    fn dia_ou_cai_no_fallback() {
        assert_eq!(dia_ou(&Value::Null, 7), 7);
        assert_eq!(dia_ou(&serde_json::json!(0), 7), 7);
        assert_eq!(dia_ou(&serde_json::json!(12), 7), 12);
    }
}
