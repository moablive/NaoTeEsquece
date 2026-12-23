//! Núcleo de transações compartilhado (porta de `listarTransacoes`, `monthBounds`, do schema zod de
//! `packages/models/src/transaction.ts` e dos helpers de `routes/transactions.ts`).
//! Usado por `routes/transactions.rs` e `routes/agente.rs` (e por quem mais listar lançamentos).
use std::collections::HashMap;

use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Number, Value};
use sqlx::{FromRow, PgPool, QueryBuilder};
use std::sync::LazyLock as Lazy;
use uuid::Uuid;

use crate::{
    money::error::{AppError, AppResult},
    money::util::month_bounds,
};

/// Tamanho máximo do comprovante decodificado (constante do schema zod, 5 MB).
const MAX_RECEIPT_BYTES: usize = 5 * 1024 * 1024;

// ------------------------------------------------------------------ utilitários de JS

/// `Number.prototype.toFixed(2)`: empate exato arredonda para longe de zero (o `{:.2}` do Rust usa par).
pub fn to_fixed2(x: f64) -> String {
    let abs = x.abs();
    let longo = format!("{abs:.40}");
    let (inteiro, frac) = longo.split_once('.').unwrap_or((&longo, ""));
    let empate =
        frac.len() > 2 && frac.as_bytes()[2] == b'5' && frac[3..].bytes().all(|b| b == b'0');
    if !empate {
        return format!("{x:.2}");
    }
    // Empate exato: sobe o centavo na mão (inteiro + 2 casas) sem passar por float.
    let centavos: u128 = format!("{inteiro}{}", &frac[..2]).parse().unwrap_or(0) + 1;
    let sinal = if x < 0.0 { "-" } else { "" };
    format!("{sinal}{}.{:02}", centavos / 100, centavos % 100)
}

/// `new Date(valor)` do zod `z.coerce.date()`: ISO com/sem fuso, `AAAA-MM-DD`, número (ms) e `null` (época 0).
pub fn data_js(v: &Value) -> Option<DateTime<Utc>> {
    match v {
        Value::Null => DateTime::from_timestamp_millis(0),
        Value::Number(n) => DateTime::from_timestamp_millis(n.as_f64()? as i64),
        Value::Bool(b) => DateTime::from_timestamp_millis(i64::from(*b)),
        Value::String(s) => data_js_str(s),
        _ => None,
    }
}

/// Texto → data como o `Date` do V8 (sem fuso = hora local do servidor, que roda em UTC).
pub fn data_js_str(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.with_timezone(&Utc));
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0)?));
    }
    for fmt in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(Utc.from_utc_datetime(&d));
        }
    }
    None
}

/// UUID no formato canônico (zod `.uuid()`).
pub fn uuid_zod(s: &str) -> Option<Uuid> {
    if s.len() != 36 {
        return None;
    }
    Uuid::parse_str(s).ok()
}

/// Id vindo da URL: o Node mandava o texto direto ao Postgres, que recusava uuid inválido com 500.
pub fn uuid_da_url(s: &str) -> AppResult<Uuid> {
    Uuid::parse_str(s).map_err(|_| AppError::Internal(anyhow::anyhow!("uuid inválido na URL: {s}")))
}

/// Número do JS (`Number(x)`) para os valores que a IA devolve.
pub fn numero_js(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => f64::NAN,
    }
}

/// `Number` → JSON como o `JSON.stringify` (NaN/infinito viram `null`; inteiro sem `.0`).
pub fn numero_json(n: f64) -> Value {
    if !n.is_finite() {
        return Value::Null;
    }
    if n.fract() == 0.0 && n.abs() < 9e15 {
        return Value::Number(Number::from(n as i64));
    }
    Number::from_f64(n)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

/// Verdade do JS (`!!x`).
pub fn verdadeiro(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

// ------------------------------------------------------------------ comprovante

#[derive(Debug, Clone)]
pub struct Recibo {
    pub mime: String,
    pub base64: String,
}

static DATA_URL: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^data:[\w.+-]+/[\w.+-]+;base64,").expect("regex fixa"));
static BASE64_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[A-Za-z0-9+/]+={0,2}$").expect("regex fixa"));

fn erro_campo(msg: &str) -> AppError {
    AppError::validation(msg.to_string())
}

/// `receiptSchema` (estrito): `{ mimeType, base64 }`.
fn recibo_de(v: &Value) -> AppResult<Recibo> {
    let o = v
        .as_object()
        .ok_or_else(|| erro_campo("receipt inválido"))?;
    if o.keys().any(|k| k != "mimeType" && k != "base64") {
        return Err(erro_campo("receipt com chaves desconhecidas"));
    }
    let mime = o
        .get("mimeType")
        .and_then(Value::as_str)
        .ok_or_else(|| erro_campo("receipt.mimeType inválido"))?;
    if !["image/png", "image/jpeg", "image/webp", "application/pdf"].contains(&mime) {
        return Err(erro_campo("receipt.mimeType inválido"));
    }
    let bruto = o
        .get("base64")
        .and_then(Value::as_str)
        .ok_or_else(|| erro_campo("receipt.base64 inválido"))?;
    let b64 = DATA_URL.replace(bruto, "").trim().to_string();
    if b64.is_empty() {
        return Err(erro_campo("Receipt payload is empty"));
    }
    if !BASE64_RE.is_match(&b64) {
        return Err(erro_campo("Receipt is not valid base64"));
    }
    if (b64.len() * 3).div_ceil(4) > MAX_RECEIPT_BYTES {
        return Err(erro_campo("Receipt exceeds maximum bytes"));
    }
    Ok(Recibo {
        mime: mime.to_string(),
        base64: b64,
    })
}

// ------------------------------------------------------------------ corpo de criação/edição

/// Corpo já validado. Em criação os obrigatórios vêm preenchidos; em edição (`.partial()`) tudo é opcional.
/// `Option<Option<_>>`: `None` = ausente, `Some(None)` = `null`.
#[derive(Debug, Default)]
pub struct EntradaTx {
    pub description: Option<String>,
    pub amount: Option<f64>,
    pub occurred_at: Option<DateTime<Utc>>,
    pub tipo: Option<String>,
    pub status: Option<String>,
    pub category_id: Option<Uuid>,
    pub account_id: Option<Option<Uuid>>,
    pub subscription_id: Option<Option<Uuid>>,
    pub empresa_id: Option<Option<Uuid>>,
    /// `empresaId: "pessoal"`: força o lançamento como pessoal, sem herdar a empresa da conta.
    pub empresa_pessoal: Option<bool>,
    pub receipt: Option<Option<Recibo>>,
}

fn uuid_opt(v: &Value, nome: &str) -> AppResult<Option<Uuid>> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) => uuid_zod(s)
            .map(Some)
            .ok_or_else(|| erro_campo(&format!("{nome} inválido"))),
        _ => Err(erro_campo(&format!("{nome} inválido"))),
    }
}

fn enum_de<'a>(v: &'a Value, nome: &str, validos: &[&str]) -> AppResult<&'a str> {
    v.as_str()
        .filter(|s| validos.contains(s))
        .ok_or_else(|| erro_campo(&format!("{nome} inválido")))
}

/// Campos de `createTransactionSchema` presentes no objeto (sem checar obrigatórios nem o sinal).
fn campos_tx(o: &Map<String, Value>) -> AppResult<EntradaTx> {
    const CHAVES: [&str; 10] = [
        "description",
        "amount",
        "occurredAt",
        "type",
        "status",
        "categoryId",
        "accountId",
        "subscriptionId",
        "empresaId",
        "receipt",
    ];
    if o.keys().any(|k| !CHAVES.contains(&k.as_str())) {
        return Err(erro_campo("Unrecognized key(s) in object"));
    }
    let mut e = EntradaTx::default();
    if let Some(v) = o.get("description") {
        let s = v
            .as_str()
            .ok_or_else(|| erro_campo("description inválida"))?
            .trim();
        if s.is_empty() || s.encode_utf16().count() > 255 {
            return Err(erro_campo("description inválida"));
        }
        e.description = Some(s.to_string());
    }
    if let Some(v) = o.get("amount") {
        let n = v
            .as_f64()
            .filter(|n| n.is_finite() && *n != 0.0)
            .ok_or_else(|| erro_campo("amount inválido"))?;
        e.amount = Some(n);
    }
    if let Some(v) = o.get("occurredAt") {
        e.occurred_at = Some(data_js(v).ok_or_else(|| erro_campo("occurredAt inválida"))?);
    }
    if let Some(v) = o.get("type") {
        e.tipo = Some(enum_de(v, "type", &["expense", "income"])?.to_string());
    }
    if let Some(v) = o.get("status") {
        e.status = Some(enum_de(v, "status", &["paid", "pending"])?.to_string());
    }
    if let Some(v) = o.get("categoryId") {
        e.category_id =
            Some(uuid_opt(v, "categoryId")?.ok_or_else(|| erro_campo("categoryId inválido"))?);
    }
    // `empresaId`: UUID da empresa, `null` (vale a da conta) ou "pessoal" (nenhuma empresa, mesmo com a conta de uma).
    if let Some(v) = o.get("empresaId") {
        if v.as_str() == Some("pessoal") {
            e.empresa_id = Some(None);
            e.empresa_pessoal = Some(true);
        } else {
            e.empresa_id = Some(uuid_opt(v, "empresaId")?);
            e.empresa_pessoal = Some(false);
        }
    }
    for (chave, dest) in [
        ("accountId", &mut e.account_id),
        ("subscriptionId", &mut e.subscription_id),
    ] {
        if let Some(v) = o.get(chave) {
            *dest = Some(uuid_opt(v, chave)?);
        }
    }
    if let Some(v) = o.get("receipt") {
        e.receipt = Some(if v.is_null() {
            None
        } else {
            Some(recibo_de(v)?)
        });
    }
    Ok(e)
}

/// `createTransactionSchema.parse(valor)`: obrigatórios, `status` padrão `paid` e a regra do sinal.
pub fn validar_criacao(v: &Value) -> AppResult<EntradaTx> {
    let o = v.as_object().ok_or_else(|| erro_campo("Expected object"))?;
    let mut e = campos_tx(o)?;
    if e.description.is_none()
        || e.amount.is_none()
        || e.occurred_at.is_none()
        || e.tipo.is_none()
        || e.category_id.is_none()
    {
        return Err(erro_campo("Required"));
    }
    let (tipo, amount) = (e.tipo.as_deref().unwrap_or(""), e.amount.unwrap_or(0.0));
    if tipo == "expense" && amount >= 0.0 {
        return Err(erro_campo("Expense amounts must be negative"));
    }
    if tipo == "income" && amount <= 0.0 {
        return Err(erro_campo("Income amounts must be positive"));
    }
    e.status.get_or_insert_with(|| "paid".to_string());
    Ok(e)
}

/// `updateTransactionSchema.parse(valor)`: tudo opcional, sem a regra do sinal (ela é refeita na rota).
pub fn validar_edicao(v: &Value) -> AppResult<EntradaTx> {
    campos_tx(v.as_object().ok_or_else(|| erro_campo("Expected object"))?)
}

// ------------------------------------------------------------------ linha completa (create/update)

/// Linha da tabela sem `receipt_base64` (+ `hasReceipt`), como o `stripReceipt` do Node.
#[derive(Serialize, FromRow, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TxRow {
    pub id: Uuid,
    pub loginhub_id: i32,
    pub description: String,
    pub amount: String,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub tipo: String,
    pub status: String,
    #[serde(serialize_with = "crate::money::util::ts")]
    pub occurred_at: DateTime<Utc>,
    pub category_id: Uuid,
    pub account_id: Option<Uuid>,
    pub subscription_id: Option<Uuid>,
    pub investment_id: Option<Uuid>,
    pub loan_id: Option<Uuid>,
    pub invoice_card_id: Option<Uuid>,
    pub receipt_mime_type: Option<String>,
    pub empresa_id: Option<Uuid>,
    pub empresa_pessoal: bool,
    #[serde(serialize_with = "crate::money::util::ts")]
    pub created_at: DateTime<Utc>,
    #[serde(serialize_with = "crate::money::util::ts")]
    pub updated_at: DateTime<Utc>,
    pub has_receipt: bool,
}

pub const TX_COLS: &str = "id, loginhub_id, description, amount::text as amount, type::text as \"type\", status::text as status, \
    occurred_at, category_id, account_id, subscription_id, investment_id, loan_id, invoice_card_id, receipt_mime_type, \
    empresa_id, empresa_pessoal, created_at, updated_at, (receipt_base64 is not null) as has_receipt";

/// Delta de saldo de um lançamento pago: o valor assinado, ou o módulo em pagamento de fatura.
pub fn delta_do_lancamento(amount: &str, fatura: bool) -> String {
    if fatura {
        amount.strip_prefix('-').unwrap_or(amount).to_string()
    } else {
        amount.to_string()
    }
}

/// Pagamento de fatura **dentro da transação aberta**: conta `credit_card` + categoria com
/// `FATURA` no nome. Igual ao `ledger::is_fatura_payment_tx`, mas sem pegar outra conexão do pool
/// (chamar o pool com locks na mão é deadlock esperando acontecer).
pub async fn eh_pagamento_fatura(
    tx: &mut sqlx::PgConnection,
    conta: Uuid,
    categoria: Uuid,
) -> AppResult<bool> {
    let r: Option<(bool,)> = sqlx::query_as(
        "select (a.type = 'credit_card' and upper(c.name) like '%FATURA%')
           from money_accounts a, money_categories c where a.id = $1 and c.id = $2",
    )
    .bind(conta)
    .bind(categoria)
    .fetch_optional(&mut *tx)
    .await?;
    Ok(r.is_some_and(|(b,)| b))
}

/// Põe conta/cartão em um lançamento que ainda **não tem conta**, aplicando a regra de saldo uma
/// vez só (é a mesma usada pelas rotas de transação): pago mexe em saldo, pendente não, e
/// pagamento de fatura entra com o sinal invertido (abate a dívida do cartão).
///
/// Recusa trocar conta já escolhida (`ja_tem_conta`) e recusa pagamento de fatura **já pago** sem
/// comprovante — essa baixa é feita na aba Dinheiro, que sabe anexar o comprovante.
pub async fn definir_conta(
    tx: &mut sqlx::PgConnection,
    loginhub_id: i32,
    transacao: Uuid,
    conta: Uuid,
) -> AppResult<TxRow> {
    let atual: TxRow = sqlx::query_as(&format!(
        "select {TX_COLS} from money_transactions where id = $1 and loginhub_id = $2 for update"
    ))
    .bind(transacao)
    .bind(loginhub_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::code(StatusCode::NOT_FOUND, "transaction_not_found"))?;
    if atual.account_id.is_some() {
        return Err(AppError::code(StatusCode::CONFLICT, "ja_tem_conta"));
    }
    let fatura = eh_pagamento_fatura(&mut *tx, conta, atual.category_id).await?;
    if fatura && atual.status == "paid" && !atual.has_receipt {
        return Err(AppError::code(
            StatusCode::BAD_REQUEST,
            "receipt_required_for_fatura_payment",
        ));
    }
    let depois: TxRow = sqlx::query_as(&format!(
        "update money_transactions set account_id = $3, updated_at = now()
          where id = $1 and loginhub_id = $2 returning {TX_COLS}"
    ))
    .bind(transacao)
    .bind(loginhub_id)
    .bind(conta)
    .fetch_one(&mut *tx)
    .await?;
    if depois.status == "paid" {
        crate::money::services::ledger::apply_balance_delta(
            &mut *tx,
            loginhub_id,
            conta,
            &delta_do_lancamento(&depois.amount, fatura),
        )
        .await?;
    }
    Ok(depois)
}

/// O valor (texto numérico) é zero? (`Number(x) !== 0`)
pub fn valor_zero(amount: &str) -> bool {
    amount.parse::<f64>().map(|n| n == 0.0).unwrap_or(false)
}

// ------------------------------------------------------------------ listagem

#[derive(Debug, Clone)]
pub struct FiltrosTransacao {
    pub month: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub tipo: Option<String>,
    pub status: Option<String>,
    pub account_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    /// UUID da empresa ou `pessoal`.
    pub empresa: Option<String>,
    pub search: Option<String>,
    /// `date_desc` (padrão), `date_asc`, `amount_desc`, `amount_asc`.
    pub sort: String,
    pub limit: i64,
}

impl Default for FiltrosTransacao {
    fn default() -> Self {
        Self {
            month: None,
            from: None,
            to: None,
            tipo: None,
            status: None,
            account_id: None,
            category_id: None,
            empresa: None,
            search: None,
            sort: "date_desc".into(),
            limit: 50,
        }
    }
}

impl FiltrosTransacao {
    /// `transactionFiltersSchema.parse(query)` (estrito): chave desconhecida ou valor inválido = 400.
    pub fn da_query(q: &HashMap<String, String>) -> AppResult<Self> {
        const CHAVES: [&str; 12] = [
            "month",
            "from",
            "to",
            "type",
            "status",
            "accountId",
            "categoryId",
            "empresa",
            "search",
            "sort",
            "limit",
            "cursor",
        ];
        if q.keys().any(|k| !CHAVES.contains(&k.as_str())) {
            return Err(erro_campo("Unrecognized key(s) in object"));
        }
        let mut f = Self::default();
        if let Some(m) = q.get("month") {
            if !crate::money::util::is_month_string(m) {
                return Err(erro_campo("Expected YYYY-MM"));
            }
            f.month = Some(m.clone());
        }
        for (chave, dest) in [("from", &mut f.from), ("to", &mut f.to)] {
            if let Some(s) = q.get(chave) {
                *dest =
                    Some(data_js_str(s).ok_or_else(|| erro_campo(&format!("{chave} inválida")))?);
            }
        }
        if let Some(t) = q.get("type") {
            f.tipo = Some(
                enum_de(&Value::String(t.clone()), "type", &["expense", "income"])?.to_string(),
            );
        }
        if let Some(t) = q.get("status") {
            f.status = Some(
                enum_de(&Value::String(t.clone()), "status", &["paid", "pending"])?.to_string(),
            );
        }
        for (chave, dest) in [
            ("accountId", &mut f.account_id),
            ("categoryId", &mut f.category_id),
        ] {
            if let Some(s) = q.get(chave) {
                *dest = Some(uuid_zod(s).ok_or_else(|| erro_campo(&format!("{chave} inválido")))?);
            }
        }
        if let Some(e) = q.get("empresa") {
            if e != "pessoal" && uuid_zod(e).is_none() {
                return Err(erro_campo("empresa inválida"));
            }
            f.empresa = Some(e.clone());
        }
        if let Some(s) = q.get("search") {
            let s = s.trim();
            if s.is_empty() || s.encode_utf16().count() > 120 {
                return Err(erro_campo("search inválido"));
            }
            f.search = Some(s.to_string());
        }
        if let Some(s) = q.get("sort") {
            f.sort = enum_de(
                &Value::String(s.clone()),
                "sort",
                &["date_desc", "date_asc", "amount_desc", "amount_asc"],
            )?
            .to_string();
        }
        if let Some(l) = q.get("limit") {
            let n = numero_js(&Value::String(l.clone()));
            if !(n.fract() == 0.0 && (1.0..=200.0).contains(&n)) {
                return Err(erro_campo("limit inválido"));
            }
            f.limit = n as i64;
        }
        Ok(f)
    }
}

/// Linha da listagem (campos do `select` de `listarTransacoes`).
#[derive(Serialize, FromRow, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TransacaoLista {
    pub id: Uuid,
    pub description: String,
    pub amount: String,
    #[serde(rename = "type")]
    #[sqlx(rename = "type")]
    pub tipo: String,
    pub status: String,
    #[serde(serialize_with = "crate::money::util::ts")]
    pub occurred_at: DateTime<Utc>,
    pub category_id: Uuid,
    pub account_id: Option<Uuid>,
    pub subscription_id: Option<Uuid>,
    pub invoice_card_id: Option<Uuid>,
    pub empresa_id: Option<Uuid>,
    pub empresa_pessoal: bool,
    pub has_receipt: bool,
    #[serde(serialize_with = "crate::money::util::ts")]
    pub created_at: DateTime<Utc>,
}

/// Lista com os filtros da tela; também usada pela API do agente (`routes/agente.rs`).
pub async fn listar_transacoes(
    db: &PgPool,
    loginhub_id: i32,
    f: &FiltrosTransacao,
) -> AppResult<Vec<TransacaoLista>> {
    let faixa = f.month.as_deref().and_then(month_bounds);
    let from = f.from.or(faixa.map(|(a, _)| a));
    let to = f.to.or(faixa.map(|(_, b)| b));

    let mut qb: QueryBuilder<sqlx::Postgres> = QueryBuilder::new(
        "select t.id, t.description, t.amount::text as amount, t.type::text as \"type\", t.status::text as status, \
         t.occurred_at, t.category_id, t.account_id, t.subscription_id, t.invoice_card_id, t.empresa_id, t.empresa_pessoal, \
         (t.receipt_base64 is not null) as has_receipt, t.created_at \
         from money_transactions t left join money_accounts a on a.id = t.account_id \
         where t.loginhub_id = ",
    );
    qb.push_bind(loginhub_id).push(" and t.loan_id is null");
    if let Some(d) = from {
        qb.push(" and t.occurred_at >= ").push_bind(d);
    }
    if let Some(d) = to {
        qb.push(" and t.occurred_at < ").push_bind(d);
    }
    if let Some(t) = &f.tipo {
        qb.push(" and t.type = ")
            .push_bind(t.clone())
            .push("::money_transaction_type");
    }
    if let Some(s) = &f.status {
        qb.push(" and t.status = ")
            .push_bind(s.clone())
            .push("::money_transaction_status");
    }
    if let Some(id) = f.account_id {
        qb.push(" and t.account_id = ").push_bind(id);
    }
    if let Some(id) = f.category_id {
        qb.push(" and t.category_id = ").push_bind(id);
    }
    // Empresa efetiva: pessoal se marcado, senão a do lançamento ou, sem ela, a da conta.
    match f.empresa.as_deref() {
        Some("pessoal") => {
            qb.push(" and (case when t.empresa_pessoal then null else coalesce(t.empresa_id, a.empresa_id) end) is null");
        }
        Some(e) => {
            if let Some(id) = uuid_zod(e) {
                qb.push(" and (case when t.empresa_pessoal then null else coalesce(t.empresa_id, a.empresa_id) end) = ")
                    .push_bind(id);
            }
        }
        None => {}
    }
    if let Some(s) = &f.search {
        qb.push(" and t.description ilike ")
            .push_bind(format!("%{s}%"));
    }
    qb.push(match f.sort.as_str() {
        "date_asc" => " order by t.occurred_at asc",
        "amount_desc" => " order by t.amount desc",
        "amount_asc" => " order by t.amount asc",
        _ => " order by t.occurred_at desc, t.created_at desc",
    });
    qb.push(" limit ").push_bind(f.limit);
    Ok(qb.build_query_as::<TransacaoLista>().fetch_all(db).await?)
}
