//! Porta de `routes/bot.ts`: rotas `/bot/*` chamadas pelo bot do Telegram com a chave de serviço
//! (`x-api-key` = BOT_SERVICE_KEY). Todas autenticam por `BotKey` (= `botRouter.use(requireBotKey)`);
//! o usuário vem no query/corpo (`loginhubId`), não no token.
use std::collections::HashMap;

use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use serde::Serialize;
use serde_json::{json, Value};
use sqlx::FromRow;
use uuid::Uuid;

use crate::{
    money::auth::BotKey,
    money::error::{AppError, AppResult},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users/by-telegram/{telegram_id}", get(por_telegram))
        .route("/users/all", get(todos_usuarios))
        .route("/summaries/by-category", get(resumo_por_categoria))
        .route(
            "/categories/{category_id}/transactions",
            get(transacoes_da_categoria),
        )
        .route("/summaries/all", get(resumos))
        .route("/transactions/no-receipt", get(sem_recibo))
        .route("/dashboard/summary", get(saldo_atual))
        .route("/dashboard/accounts", get(saldos_contas))
        .route("/dashboard/cards", get(cartoes))
        .route("/shares", post(criar_link))
        .route("/loans/summary", get(resumo_emprestimos))
}

/// `Number(x)` do JS aplicado a um texto: vazio vira 0, inválido vira NaN.
fn numero_js(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `Number(req.query.loginhubId)` já filtrado como o `!loginhubId` do Node (0 e NaN são "ausente").
fn loginhub_do_query(q: &HashMap<String, String>) -> Option<i32> {
    let n = numero_js(q.get("loginhubId")?);
    (n.is_finite() && n != 0.0).then_some(n as i32)
}

/// Número JS serializado como o `JSON.stringify` (inteiro sem ".0").
fn num(n: f64) -> Value {
    if n.is_finite() && n.fract() == 0.0 && n.abs() < 9e15 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

fn num_txt(s: &str) -> Value {
    num(numero_js(s))
}

/// Corpo JSON tolerante (Express `req.body` é `{}` sem corpo): vazio vira objeto vazio.
fn corpo_json(b: &Bytes) -> AppResult<Value> {
    if b.iter().all(u8::is_ascii_whitespace) {
        return Ok(json!({}));
    }
    serde_json::from_slice(b).map_err(|e| AppError::validation(e.to_string()))
}

// 1. Usuário pelo Telegram ID
async fn por_telegram(
    _: BotKey,
    State(st): State<AppState>,
    Path(telegram_id): Path<String>,
) -> AppResult<Json<Value>> {
    let r: Option<(i32,)> =
        sqlx::query_as("select loginhub_id from user_settings where telegram_id = $1 limit 1")
            .bind(telegram_id)
            .fetch_optional(&st.db)
            .await?;
    r.map(|(id,)| Json(json!({ "id": id })))
        .ok_or_else(AppError::not_found)
}

// 1.5. Todos os usuários com telegramId
async fn todos_usuarios(_: BotKey, State(st): State<AppState>) -> AppResult<Json<Value>> {
    let rows: Vec<(i32, Option<String>, Value)> = sqlx::query_as(
        "select u.loginhub_id, u.telegram_id, coalesce(m.settings, '{}'::jsonb)
             from user_settings u left join money_user_settings m on m.loginhub_id = u.loginhub_id
             where u.telegram_id is not null
               and exists (select 1 from user_modulos um where um.loginhub_id = u.loginhub_id and um.ativo
                           and (um.ate is null or um.ate > now()) and 'dinheiro' = any(um.modulos))",
    )
    .fetch_all(&st.db)
    .await?;
    let out: Vec<Value> = rows
        .into_iter()
        .map(|(id, tg, s)| json!({ "id": id, "telegramId": tg, "displayName": s.get("displayName").cloned().unwrap_or(Value::Null) }))
        .collect();
    Ok(Json(Value::Array(out)))
}

#[derive(FromRow)]
struct NomeCorTotal {
    name: String,
    color: Option<String>,
    total: Option<String>,
}

// 3. Resumo por categoria (gráfico de pizza)
async fn resumo_por_categoria(
    _: BotKey,
    State(st): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let tipo = q.get("type").filter(|t| !t.is_empty());
    let (Some(id), Some(tipo)) = (loginhub_do_query(&q), tipo) else {
        return Err(AppError::bad_request("missing_fields"));
    };
    let rows = sqlx::query_as::<_, NomeCorTotal>(
        "select c.name, c.color, abs(sum(t.amount))::text as total
         from money_transactions t join money_categories c on t.category_id = c.id
         where t.loginhub_id = $1 and t.type = $2::money_transaction_type
         group by c.name, c.color",
    )
    .bind(id)
    .bind(tipo)
    .fetch_all(&st.db)
    .await?;
    let out: Vec<Value> = rows
        .iter()
        .map(|r| json!({ "name": r.name, "color": r.color, "total": r.total.as_deref().map(num_txt).unwrap_or(Value::Null) }))
        .collect();
    Ok(Json(Value::Array(out)))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct TxCategoria {
    description: String,
    #[serde(serialize_with = "serialize_num_txt")]
    amount: String,
    #[serde(serialize_with = "crate::money::util::ts")]
    occurred_at: DateTime<Utc>,
}

fn serialize_num_txt<S: serde::Serializer>(s: &str, ser: S) -> Result<S::Ok, S::Error> {
    num_txt(s).serialize(ser)
}

// 4. Transações da categoria (total do mês + 5 últimas)
async fn transacoes_da_categoria(
    _: BotKey,
    State(st): State<AppState>,
    Path(category_id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let Some(id) = loginhub_do_query(&q) else {
        return Err(AppError::bad_request("missing_fields"));
    };
    let total: (Option<String>,) = sqlx::query_as(
        "select abs(sum(amount))::text from money_transactions
         where loginhub_id = $1 and category_id = $2::uuid
           and date_trunc('month', occurred_at) = date_trunc('month', now())",
    )
    .bind(id)
    .bind(&category_id)
    .fetch_one(&st.db)
    .await?;
    let txs = sqlx::query_as::<_, TxCategoria>(
        "select description, abs(amount)::text as amount, occurred_at from money_transactions
         where loginhub_id = $1 and category_id = $2::uuid order by occurred_at desc limit 5",
    )
    .bind(id)
    .bind(&category_id)
    .fetch_all(&st.db)
    .await?;
    let total = total
        .0
        .as_deref()
        .filter(|s| numero_js(s) != 0.0)
        .map(num_txt)
        .unwrap_or(json!(0));
    Ok(Json(json!({ "total": total, "transactions": txs })))
}

// 5. Resumos do mês (receitas e despesas por categoria)
async fn resumos(
    _: BotKey,
    State(st): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let Some(id) = loginhub_do_query(&q) else {
        return Err(AppError::bad_request("missing_loginhubId"));
    };
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "select c.name, c.type::text, abs(sum(t.amount))::text from money_transactions t
         join money_categories c on t.category_id = c.id
         where t.loginhub_id = $1 and date_trunc('month', t.occurred_at) = date_trunc('month', now())
         group by c.name, c.type order by c.type desc, abs(sum(t.amount)) desc",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let out: Vec<Value> = rows
        .iter()
        .map(|(n, t, v)| json!({ "name": n, "type": t, "total": num_txt(v) }))
        .collect();
    Ok(Json(Value::Array(out)))
}

#[derive(FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
struct SemRecibo {
    id: Uuid,
    description: String,
    amount: String,
    #[serde(serialize_with = "crate::money::util::ts")]
    occurred_at: DateTime<Utc>,
}

// 6. Transações recentes sem recibo (categoria "controle")
async fn sem_recibo(
    _: BotKey,
    State(st): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Vec<SemRecibo>>> {
    let Some(id) = loginhub_do_query(&q) else {
        return Err(AppError::bad_request("missing_loginhubId"));
    };
    // `limit` não numérico (NaN) o drizzle ignora: sem limite. Negativo derruba a consulta (500).
    let limite = match q.get("limit").filter(|l| !l.is_empty()) {
        None => Some(5),
        Some(l) => match numero_js(l) {
            n if n.is_nan() => None,
            n if n < 0.0 => return Err(anyhow::anyhow!("limit negativo").into()),
            n => Some(n as i64),
        },
    };
    let rows = sqlx::query_as::<_, SemRecibo>(
        "select t.id, t.description, t.amount::text as amount, t.occurred_at
         from money_transactions t join money_categories c on t.category_id = c.id
         where t.loginhub_id = $1 and t.receipt_base64 is null and c.name ilike '%controle%'
         order by t.occurred_at desc limit $2",
    )
    .bind(id)
    .bind(limite)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}

// 7. Saldo atual (sem cartão de crédito e sem conta congelada)
async fn saldo_atual(
    _: BotKey,
    State(st): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let Some(id) = loginhub_do_query(&q) else {
        return Err(AppError::bad_request("missing_loginhubId"));
    };
    let r: (Option<String>,) = sqlx::query_as(
        "select sum(current_balance)::text from money_accounts where loginhub_id = $1 and freeze_balance = false and type != 'credit_card'",
    )
    .bind(id)
    .fetch_one(&st.db)
    .await?;
    let saldo =
        r.0.as_deref()
            .filter(|s| numero_js(s) != 0.0)
            .map(num_txt)
            .unwrap_or(json!(0));
    Ok(Json(json!({ "currentBalance": saldo })))
}

// 7.5. Saldos das contas
async fn saldos_contas(
    _: BotKey,
    State(st): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let Some(id) = loginhub_do_query(&q) else {
        return Err(AppError::bad_request("missing_loginhubId"));
    };
    let rows: Vec<(String, String)> = sqlx::query_as(
        "select name, current_balance::text from money_accounts where loginhub_id = $1 and type != 'credit_card' order by current_balance desc",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(Value::Array(
        rows.iter()
            .map(|(n, v)| json!({ "name": n, "currentBalance": num_txt(v) }))
            .collect(),
    )))
}

// 8. Cartões de crédito
async fn cartoes(
    _: BotKey,
    State(st): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let Some(id) = loginhub_do_query(&q) else {
        return Err(AppError::bad_request("missing_loginhubId"));
    };
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "select name, current_balance::text, credit_limit::text from money_accounts where loginhub_id = $1 and type = 'credit_card'",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let out = rows.iter().map(|(n, b, l)| json!({ "name": n, "currentBalance": num_txt(b), "creditLimit": l.as_deref().map(num_txt) }));
    Ok(Json(Value::Array(out.collect())))
}

fn hex_aleatorio(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf[..]);
    hex::encode(buf)
}

/// argon2id com os parâmetros padrão do `argon2` do Node (m=64 MiB, t=3, p=4).
fn hash_senha(senha: &str) -> anyhow::Result<String> {
    let params = Params::new(65536, 3, 4, None).map_err(|e| anyhow::anyhow!("argon2: {e}"))?;
    let sal = SaltString::generate(&mut OsRng);
    let hash = Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password(senha.as_bytes(), &sal)
        .map_err(|e| anyhow::anyhow!("argon2: {e}"))?;
    Ok(hash.to_string())
}

// 9. Link de compartilhamento (24 h)
async fn criar_link(_: BotKey, State(st): State<AppState>, body: Bytes) -> AppResult<Json<Value>> {
    let b = corpo_json(&body)?;
    let Some(id) = b
        .get("loginhubId")
        .and_then(Value::as_f64)
        .filter(|n| *n != 0.0)
    else {
        return Err(AppError::bad_request("missing_loginhubId"));
    };
    let categoria = b
        .get("categoryId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let token = hex_aleatorio(32);
    let senha = hex_aleatorio(6);
    let senha_hash = senha.clone();
    let hash = tokio::task::spawn_blocking(move || hash_senha(&senha_hash))
        .await
        .map_err(anyhow::Error::from)??;
    let expira = Utc::now() + Duration::hours(24);
    sqlx::query("insert into money_shared_links (loginhub_id, category_id, token, password_hash, expires_at) values ($1, $2::uuid, $3, $4, $5)")
        .bind(id as i32)
        .bind(categoria)
        .bind(&token)
        .bind(hash)
        .bind(expira)
        .execute(&st.db)
        .await?;
    Ok(Json(json!({ "token": token, "password": senha })))
}

type LinhaEmprestimo = (Uuid, String, String, DateTime<Utc>, Option<String>);

// 10. Resumo de empréstimos ativos
async fn resumo_emprestimos(
    _: BotKey,
    State(st): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let Some(id) = loginhub_do_query(&q) else {
        return Err(AppError::bad_request("missing_loginhubId"));
    };
    let rows: Vec<LinhaEmprestimo> = sqlx::query_as(
        "select id, amount::text, type::text, date, description from money_loans
         where loginhub_id = $1 and status = 'active' order by date desc",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?;
    let soma = |tipo: &str| {
        rows.iter()
            .filter(|r| r.2 == tipo)
            .fold(0.0, |a, r| a + numero_js(&r.1))
    };
    let itens: Vec<Value> = rows
        .iter()
        .map(|(id, amount, tipo, data, desc)| {
            json!({
                "id": id, "amount": num_txt(amount), "type": tipo, "status": "active",
                "date": data.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string(), "description": desc,
            })
        })
        .collect();
    Ok(Json(json!({
        "totalActiveAmountGiven": num(soma("given")),
        "totalActiveAmountReceived": num(soma("received")),
        "totalActiveAmountFGTS": num(soma("fgts")),
        "items": itens,
    })))
}
