//! Porta de `routes/transactions.ts`: listagem, criação (simples e em lote), edição, remoção,
//! comprovante e as duas rotas de IA (Ollama). Mesmo contrato HTTP do Node.
use std::collections::HashMap;

use axum::{
    extract::{FromRequestParts, Path, State},
    http::{header, request::Parts, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::{
    alphabet, engine::general_purpose::GeneralPurpose, engine::GeneralPurposeConfig, Engine,
};
use chrono::{Duration, Utc};
use regex::Regex;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::LazyLock as Lazy;
use uuid::Uuid;

use crate::{
    money::auth::{auth_or_consumer, AuthUser},
    money::comprovante_ia,
    money::error::{AppError, AppResult},
    money::routes::empresas::garantir_empresa_do_dono,
    money::services::{
        ledger::{apply_balance_delta, is_fatura_payment_tx, negate},
        transacoes::{
            delta_do_lancamento, listar_transacoes as listar, numero_js, numero_json, to_fixed2,
            uuid_da_url, validar_criacao, validar_edicao, valor_zero, verdadeiro, EntradaTx,
            FiltrosTransacao, TxRow, TX_COLS,
        },
    },
    money::validate::{ValidJson, ValidQuery},
    state::AppState,
};

#[allow(unused_imports)]
pub use crate::money::services::transacoes::{listar_transacoes, FiltrosTransacao as Filtros};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(listar_rota).post(criar))
        .route("/ai-parse", post(ai_parse))
        .route("/ai-warmup", post(ai_warmup))
        .route("/parse-statement", post(parse_statement))
        .route("/bulk", post(criar_lote))
        .route("/bulk-delete", post(remover_lote))
        .route("/{id}", axum::routing::patch(atualizar).delete(remover))
        .route("/{id}/receipt", get(comprovante))
}

/// `GET /:id/receipt` aceita também o leitor de serviço com escopo `receipt.read` (TodoAPP).
struct ComprovanteAuth(AuthUser);

impl FromRequestParts<AppState> for ComprovanteAuth {
    type Rejection = AppError;
    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        auth_or_consumer(parts, state, &["receipt.read"])
            .await
            .map(Self)
    }
}

fn erro_http(status: StatusCode, codigo: &str) -> AppError {
    AppError::code(status, codigo)
}

// ------------------------------------------------------------------ listagem

async fn listar_rota(
    State(st): State<AppState>,
    user: AuthUser,
    ValidQuery(q): ValidQuery<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let f = FiltrosTransacao::da_query(&q)?;
    let rows = listar(&st.db, user.loginhub_id, &f).await?;
    Ok(Json(serde_json::to_value(rows)?))
}

// ------------------------------------------------------------------ criação

/// Insere um lançamento e aplica o efeito no saldo (mesma lógica do `POST /` e do `POST /bulk`).
/// Compartilhado com a aprovação das propostas de e-mail (`routes/mail.rs`), para o saldo seguir
/// uma regra só.
pub(crate) async fn inserir(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    db: &PgPool,
    loginhub_id: i32,
    e: &EntradaTx,
) -> AppResult<TxRow> {
    let (Some(descricao), Some(valor), Some(quando), Some(tipo), Some(categoria)) = (
        &e.description,
        e.amount,
        e.occurred_at,
        &e.tipo,
        e.category_id,
    ) else {
        return Err(AppError::validation("Required"));
    };
    let status = e.status.as_deref().unwrap_or("paid");
    let conta = e.account_id.flatten();
    let fatura = is_fatura_payment_tx(db, conta, Some(categoria)).await?;
    let recibo = e.receipt.as_ref().and_then(Option::as_ref);

    if fatura && status == "paid" && recibo.is_none() {
        return Err(erro_http(
            StatusCode::BAD_REQUEST,
            "receipt_required_for_fatura_payment",
        ));
    }
    let row: TxRow = sqlx::query_as(&(format!(
        "insert into money_transactions (loginhub_id, description, amount, type, status, occurred_at, category_id, account_id,
           empresa_id, empresa_pessoal, receipt_base64, receipt_mime_type)
         values ($1, $2, $3::numeric, $4::money_transaction_type, $5::money_transaction_status, $6, $7, $8, $9, $10, $11, $12)
         returning {TX_COLS}"
    )))
    .bind(loginhub_id)
    .bind(descricao)
    .bind(to_fixed2(valor))
    .bind(tipo)
    .bind(status)
    .bind(quando)
    .bind(categoria)
    .bind(conta)
    .bind(e.empresa_id.flatten())
    .bind(e.empresa_pessoal.unwrap_or(false))
    .bind(recibo.map(|r| r.base64.clone()))
    .bind(recibo.map(|r| r.mime.clone()))
    .fetch_one(&mut **tx)
    .await?;

    if let (Some(conta), "paid") = (row.account_id, row.status.as_str()) {
        apply_balance_delta(
            &mut **tx,
            loginhub_id,
            conta,
            &delta_do_lancamento(&row.amount, fatura),
        )
        .await?;
    }
    Ok(row)
}

async fn criar(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(corpo): ValidJson<Value>,
) -> AppResult<(StatusCode, Json<TxRow>)> {
    let e = validar_criacao(&corpo)?;
    if !garantir_empresa_do_dono(&st.db, user.loginhub_id, e.empresa_id.flatten()).await? {
        return Err(erro_http(StatusCode::BAD_REQUEST, "empresa_invalida"));
    }
    let mut tx = st.db.begin().await?;
    let row = inserir(&mut tx, &st.db, user.loginhub_id, &e).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(row)))
}

async fn criar_lote(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(corpo): ValidJson<Value>,
) -> AppResult<(StatusCode, Json<Vec<TxRow>>)> {
    let itens = corpo
        .as_array()
        .ok_or_else(|| AppError::validation("Expected array"))?;
    let entradas = itens
        .iter()
        .map(validar_criacao)
        .collect::<AppResult<Vec<_>>>()?;
    let mut tx = st.db.begin().await?;
    let mut criadas = Vec::with_capacity(entradas.len());
    for e in &entradas {
        if !garantir_empresa_do_dono(&st.db, user.loginhub_id, e.empresa_id.flatten()).await? {
            return Err(erro_http(StatusCode::BAD_REQUEST, "empresa_invalida"));
        }
        criadas.push(inserir(&mut tx, &st.db, user.loginhub_id, e).await?);
    }
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(criadas)))
}

// ------------------------------------------------------------------ edição

async fn buscar(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    loginhub_id: i32,
    id: Uuid,
) -> AppResult<Option<TxRow>> {
    Ok(sqlx::query_as(
        &(format!("select {TX_COLS} from money_transactions where id = $1 and loginhub_id = $2")),
    )
    .bind(id)
    .bind(loginhub_id)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Regra do sinal refeita na edição (o `.partial()` não a impõe sozinho).
fn checar_sinal(existente: &TxRow, e: &EntradaTx) -> AppResult<()> {
    let tipo = e.tipo.as_deref().unwrap_or(&existente.tipo);
    let valor = e
        .amount
        .unwrap_or_else(|| existente.amount.parse().unwrap_or(0.0));
    if tipo == "expense" && valor >= 0.0 {
        return Err(erro_http(
            StatusCode::UNPROCESSABLE_ENTITY,
            "amount_must_be_negative_for_expense",
        ));
    }
    if tipo == "income" && valor <= 0.0 {
        return Err(erro_http(
            StatusCode::UNPROCESSABLE_ENTITY,
            "amount_must_be_positive_for_income",
        ));
    }
    Ok(())
}

async fn atualizar(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    ValidJson(corpo): ValidJson<Value>,
) -> AppResult<Json<TxRow>> {
    let e = validar_edicao(&corpo)?;
    let id = uuid_da_url(&id)?;
    let uid = user.loginhub_id;
    let mut tx = st.db.begin().await?;
    let Some(antes) = buscar(&mut tx, uid, id).await? else {
        return Err(AppError::not_found());
    };
    checar_sinal(&antes, &e)?;
    if let Some(emp) = e.empresa_id {
        if !garantir_empresa_do_dono(&st.db, uid, emp).await? {
            return Err(erro_http(StatusCode::BAD_REQUEST, "empresa_invalida"));
        }
    }
    // Valores finais = o que veio no corpo ou o que já estava (o Node só montava o `set` dos campos presentes).
    let trocar_recibo = e.receipt.is_some();
    let recibo = e.receipt.as_ref().and_then(Option::as_ref);
    let depois: TxRow = sqlx::query_as(&(format!(
        "update money_transactions set description = $3, amount = $4::numeric, type = $5::money_transaction_type,
           status = $6::money_transaction_status, occurred_at = $7, category_id = $8, account_id = $9, subscription_id = $10,
           empresa_id = $11, empresa_pessoal = $12,
           receipt_base64 = case when $13::bool then $14::text else receipt_base64 end,
           receipt_mime_type = case when $13::bool then $15::text else receipt_mime_type end,
           updated_at = now()
         where id = $1 and loginhub_id = $2 returning {TX_COLS}"
    )))
    .bind(id)
    .bind(uid)
    .bind(e.description.as_ref().unwrap_or(&antes.description))
    .bind(e.amount.map(to_fixed2).unwrap_or_else(|| antes.amount.clone()))
    .bind(e.tipo.as_ref().unwrap_or(&antes.tipo))
    .bind(e.status.as_ref().unwrap_or(&antes.status))
    .bind(e.occurred_at.unwrap_or(antes.occurred_at))
    .bind(e.category_id.unwrap_or(antes.category_id))
    .bind(e.account_id.unwrap_or(antes.account_id))
    .bind(e.subscription_id.unwrap_or(antes.subscription_id))
    .bind(e.empresa_id.unwrap_or(antes.empresa_id))
    .bind(e.empresa_pessoal.unwrap_or(antes.empresa_pessoal))
    .bind(trocar_recibo)
    .bind(recibo.map(|r| r.base64.clone()))
    .bind(recibo.map(|r| r.mime.clone()))
    .fetch_one(&mut *tx)
    .await?;

    let antes_fatura =
        is_fatura_payment_tx(&st.db, antes.account_id, Some(antes.category_id)).await?;
    let depois_fatura =
        is_fatura_payment_tx(&st.db, depois.account_id, Some(depois.category_id)).await?;
    if depois_fatura && depois.status == "paid" && !depois.has_receipt {
        return Err(erro_http(
            StatusCode::BAD_REQUEST,
            "receipt_required_for_fatura_payment",
        ));
    }
    // Desfaz o efeito antigo na conta antiga e aplica o novo na conta nova.
    if let (Some(conta), true) = (
        antes.account_id,
        antes.status == "paid" && !valor_zero(&antes.amount),
    ) {
        apply_balance_delta(
            &mut *tx,
            uid,
            conta,
            &negate(&delta_do_lancamento(&antes.amount, antes_fatura)),
        )
        .await?;
    }
    if let (Some(conta), true) = (
        depois.account_id,
        depois.status == "paid" && !valor_zero(&depois.amount),
    ) {
        apply_balance_delta(
            &mut *tx,
            uid,
            conta,
            &delta_do_lancamento(&depois.amount, depois_fatura),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(depois))
}

// ------------------------------------------------------------------ remoção

/// Apaga um lançamento e estorna o saldo. `false` = não existe (ou é de outro usuário).
async fn apagar_e_estornar(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    db: &PgPool,
    uid: i32,
    id: Uuid,
) -> AppResult<bool> {
    let Some(existente) = buscar(tx, uid, id).await? else {
        return Ok(false);
    };
    sqlx::query("delete from money_transactions where id = $1 and loginhub_id = $2")
        .bind(id)
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    let fatura =
        is_fatura_payment_tx(db, existente.account_id, Some(existente.category_id)).await?;
    if let (Some(conta), "paid") = (existente.account_id, existente.status.as_str()) {
        apply_balance_delta(
            &mut **tx,
            uid,
            conta,
            &negate(&delta_do_lancamento(&existente.amount, fatura)),
        )
        .await?;
    }
    Ok(true)
}

async fn remover(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    let id = uuid_da_url(&id)?;
    let mut tx = st.db.begin().await?;
    if !apagar_e_estornar(&mut tx, &st.db, user.loginhub_id, id).await? {
        return Err(AppError::not_found());
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remover_lote(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(corpo): ValidJson<Value>,
) -> AppResult<Json<Value>> {
    let ids = corpo
        .get("ids")
        .and_then(Value::as_array)
        .filter(|a| (1..=500).contains(&a.len()))
        .ok_or_else(|| AppError::validation("ids inválido"))?
        .iter()
        .map(|v| {
            v.as_str()
                .and_then(crate::money::services::transacoes::uuid_zod)
                .ok_or_else(|| AppError::validation("ids inválido"))
        })
        .collect::<AppResult<Vec<Uuid>>>()?;
    let mut tx = st.db.begin().await?;
    let mut apagados = 0;
    for id in ids {
        if apagar_e_estornar(&mut tx, &st.db, user.loginhub_id, id).await? {
            apagados += 1;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({ "deleted": apagados })))
}

// ------------------------------------------------------------------ comprovante

async fn comprovante(
    State(st): State<AppState>,
    ComprovanteAuth(user): ComprovanteAuth,
    Path(id): Path<String>,
) -> AppResult<Response> {
    enviar_comprovante(&st, user.loginhub_id, &id).await
}

/// Comprovante do lançamento (também usado por `/integrations/moneyapp/receipt/tx-<id>`).
pub(crate) async fn enviar_comprovante(
    st: &AppState,
    loginhub_id: i32,
    id: &str,
) -> AppResult<Response> {
    let id = uuid_da_url(id)?;
    let row: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("select receipt_base64, receipt_mime_type from money_transactions where id = $1 and loginhub_id = $2")
            .bind(id)
            .bind(loginhub_id)
            .fetch_optional(&st.db)
            .await?;
    let (Some(b64), Some(mime)) = row.unwrap_or((None, None)) else {
        return Err(AppError::code(StatusCode::NOT_FOUND, "no_receipt"));
    };
    if b64.is_empty() || mime.is_empty() {
        return Err(AppError::code(StatusCode::NOT_FOUND, "no_receipt"));
    }
    // `Buffer.from(x, 'base64')` é tolerante com o preenchimento.
    let motor = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent),
    );
    let bytes = motor.decode(b64.trim_end_matches('=')).unwrap_or_default();
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "private, max-age=300".to_string()),
        ],
        bytes,
    )
        .into_response())
}

// ------------------------------------------------------------------ IA (Ollama)

static CERCA_INICIO: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^```(?:json)?").expect("regex fixa"));
static CERCA_FIM: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)```$").expect("regex fixa"));

/// Texto da IA sem a cerca de markdown, já lido como JSON.
fn json_da_ia(bruto: &str) -> AppResult<Value> {
    let sem_inicio = CERCA_INICIO.replace(bruto, "");
    let limpo = CERCA_FIM.replace(&sem_inicio, "");
    Ok(serde_json::from_str(limpo.trim())?)
}

/// Chama `POST {OLLAMA_URL}/api/generate` e devolve o JSON que o modelo respondeu.
async fn gerar(
    st: &AppState,
    modelo: &str,
    prompt: &str,
    imagem: Option<&str>,
) -> AppResult<Value> {
    let mut corpo = json!({ "model": modelo, "prompt": prompt, "stream": false, "format": "json" });
    if let Some(img) = imagem {
        corpo["images"] = json!([img]);
    }
    let r = st
        .http
        .post(format!("{}/api/generate", st.config.ollama_url))
        .timeout(std::time::Duration::from_secs(300))
        .json(&corpo)
        .send()
        .await?;
    if !r.status().is_success() {
        return Err(AppError::Internal(anyhow::anyhow!(
            "Ollama API error: {}",
            r.status()
        )));
    }
    let dados: Value = r.json().await?;
    let texto = dados
        .get("response")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if texto.is_empty() {
        return Err(AppError::Internal(anyhow::anyhow!(
            "Empty response from AI"
        )));
    }
    json_da_ia(texto)
}

/// Texto de um campo da fala do usuário como o template literal do JS o mostraria.
fn texto_js(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "undefined".into(),
        outro => outro.to_string(),
    }
}

pub(crate) fn prompt_ai_parse(texto: Option<&Value>, imagem: bool, contas: &str, categorias: &str) -> String {
    // Fuso de São Paulo = UTC-3 fixo (sem horário de verão desde 2019).
    let agora = Utc::now();
    let local = agora - Duration::hours(3);
    let dia = |n: i64| (local - Duration::days(n)).format("%Y-%m-%d").to_string();
    let agora_local = local.format("%Y-%m-%dT%H:%M:%S").to_string();
    let tz = "America/Sao_Paulo";
    let ano = agora.format("%Y");
    let hoje = dia(0);
    if imagem {
        let extra = match texto {
            Some(t) if verdadeiro(t) => format!(
                "Aviso: o usuário forneceu este contexto adicional: \"{}\"",
                texto_js(t)
            ),
            _ => String::new(),
        };
        return format!(
            "Analise a imagem deste comprovante/recibo.
Extraia as informações rigorosamente neste formato JSON:
{{
  \"description\": <\"breve descrição ou nome do estabelecimento\">,
  \"amount\": <numero, ex: 15.50>,
  \"type\": <\"expense\" para pagamentos feitos ou \"income\" para recebimentos>,
  \"categoryName\": <\"Escolha o nome mais apropriado desta lista: [{categorias}]. Se não se encaixar perfeitamente, retorne null\">,
  \"accountName\": <\"Escolha o nome da conta mais apropriado desta lista: [{contas}]. Se não se encaixar perfeitamente, retorne null\">,
  \"occurredAt\": <\"YYYY-MM-DDTHH:mm:ss\" da transação. Se não tiver hora, use \"YYYY-MM-DDT12:00:00\">
}}
Hoje é {hoje} (agora: {agora_local}, fuso {tz}).
IMPORTANTE sobre a data: use o ano/mês/dia exatos mostrados no comprovante. Se o comprovante mostrar a data SEM o ano (ex: apenas \"17/08\" ou \"17/08 às 14:30\"), assuma o ANO ATUAL ({ano}) — NUNCA invente ou assuma um ano passado como 2023. Se a imagem não tiver nenhuma data visível, use hoje ({hoje}).
Retorne APENAS o JSON válido, sem NENHUM texto adicional ou markdown de código.
{extra}"
        );
    }
    let ontem = dia(1);
    let msg = texto.map(texto_js).unwrap_or_default();
    format!(
        "
Você é um assistente financeiro que extrai dados de transações a partir de textos e gera respostas EXCLUSIVAMENTE em JSON, sem texto adicional.
Dada a mensagem do usuário, você deve identificar:
1. \"description\": A descrição curta da despesa ou receita.
2. \"amount\": O valor numérico da transação (positivo, use ponto como separador decimal).
3. \"type\": O tipo da transação. Deve ser obrigatoriamente \"expense\" ou \"income\".
4. \"categoryName\": O nome da categoria que melhor se encaixa, baseando-se nestas opções disponíveis: [{categorias}]. Se não se encaixar perfeitamente, retorne null.
5. \"accountName\": O nome da conta/cartão que foi utilizado, baseando-se nestas opções disponíveis: [{contas}]. Se não se encaixar perfeitamente, retorne null.
6. \"occurredAt\": A data e hora da transação, no formato ISO 8601 (YYYY-MM-DDTHH:mm:ss).
Agora é {agora_local} (fuso {tz}).
Datas de referência:
  hoje = {hoje}
  ontem = {ontem}
Se a data não for mencionada, use hoje. Se apenas dia/mês forem mencionados (sem ano), use o ano atual ({ano}) — NUNCA invente ou assuma um ano passado.

Exemplo de saída esperada (a data abaixo é apenas ilustrativa do FORMATO; calcule a data real com base nas regras acima):
{{
  \"description\": \"Mercado\",
  \"amount\": 150.50,
  \"type\": \"expense\",
  \"categoryName\": \"Alimentação\",
  \"accountName\": \"Cartão Nubank\",
  \"occurredAt\": \"{hoje}T10:00:00\"
}}

Mensagem do usuário: \"{msg}\"
"
    )
}

/// Propriedade de um JSON (`Null` se não existir); `parsed` nulo estoura no JS (500).
fn prop<'a>(v: &'a Value, nome: &str) -> AppResult<&'a Value> {
    static NULO: Value = Value::Null;
    if v.is_null() {
        return Err(AppError::Internal(anyhow::anyhow!("resposta da IA nula")));
    }
    Ok(v.get(nome).unwrap_or(&NULO))
}

/// `x.toLowerCase()` de `parsed.<campo>?.`: ausente/null = sem nome; outro tipo estoura no JS (500).
fn nome_minusculo(v: &Value) -> AppResult<Option<String>> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.to_lowercase())),
        _ => Err(AppError::Internal(anyhow::anyhow!(
            "toLowerCase em valor que não é texto"
        ))),
    }
}

/// Carrega o modelo de visão na GPU antes da primeira leitura de comprovante (sem prompt, só `keep_alive`).
/// Roda em segundo plano e responde na hora; falha do Ollama não é erro para o usuário.
async fn ai_warmup(State(st): State<AppState>, _user: AuthUser) -> StatusCode {
    // Com a chave do Gemini a leitura é na nuvem: não há o que carregar na GPU.
    if crate::money::config::get().gemini_api_key.is_some() {
        return StatusCode::ACCEPTED;
    }
    let modelo = crate::money::config::get().ollama_model.clone();
    let url = format!("{}/api/generate", st.config.ollama_url);
    let http = st.http.clone();
    tokio::spawn(async move {
        let corpo = json!({ "model": modelo, "keep_alive": "30m" });
        let r = http
            .post(url)
            .timeout(std::time::Duration::from_secs(120))
            .json(&corpo)
            .send()
            .await;
        if let Err(e) = r {
            tracing::warn!(erro = %e, "pré-carga do modelo de visão falhou");
        }
    });
    StatusCode::ACCEPTED
}

/// Escolhe o que mandar ao Gemini: imagem, texto do PDF digital ou o PDF escaneado inteiro.
async fn entrada_do_comprovante(
    imagem: Option<&Value>,
    mime_informado: Option<&str>,
    pdf: Option<&str>,
) -> AppResult<comprovante_ia::Entrada> {
    if let Some(b64) = pdf {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .map_err(|_| AppError::code(StatusCode::BAD_REQUEST, "invalid_pdf"))?;
        if !bytes.starts_with(b"%PDF") {
            return Err(AppError::code(StatusCode::BAD_REQUEST, "invalid_pdf"));
        }
        return Ok(match comprovante_ia::texto_do_pdf(bytes).await {
            Some(texto) => comprovante_ia::Entrada::Texto(texto),
            None => comprovante_ia::Entrada::Pdf { base64: b64.trim().to_string() },
        });
    }
    let bruto = texto_js(imagem.unwrap_or(&Value::Null));
    // Aceita `data:image/...;base64,`; sem cabeçalho vale o `imageMime` do cliente (padrão JPEG).
    let (mime, dados) = match bruto.strip_prefix("data:").and_then(|r| r.split_once(";base64,")) {
        Some((m, d)) => (m.to_string(), d.to_string()),
        None => (mime_informado.unwrap_or("image/jpeg").to_string(), bruto),
    };
    if !matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp" | "image/heic" | "image/heif") {
        return Err(AppError::code(StatusCode::BAD_REQUEST, "unsupported_image_type"));
    }
    Ok(comprovante_ia::Entrada::Imagem { mime, base64: dados })
}

async fn ai_parse(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(corpo): ValidJson<Value>,
) -> AppResult<Json<Value>> {
    let texto = corpo.get("text");
    let imagem = corpo.get("imageBase64").filter(|v| verdadeiro(v));
    let pdf = corpo.get("pdfBase64").and_then(Value::as_str).filter(|s| !s.is_empty());
    if !texto.map(verdadeiro).unwrap_or(false) && imagem.is_none() && pdf.is_none() {
        return Err(AppError::code(
            StatusCode::BAD_REQUEST,
            "Text or image is required",
        ));
    }
    let contas: Vec<(Uuid, String)> =
        sqlx::query_as("select id, name from money_accounts where loginhub_id = $1")
            .bind(user.loginhub_id)
            .fetch_all(&st.db)
            .await?;
    let categorias: Vec<(Uuid, String)> =
        sqlx::query_as("select id, name from money_categories where loginhub_id = $1")
            .bind(user.loginhub_id)
            .fetch_all(&st.db)
            .await?;
    let junta = |l: &[(Uuid, String)]| {
        l.iter()
            .map(|(_, n)| n.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let cfg = crate::money::config::get();
    let eh_comprovante = imagem.is_some() || pdf.is_some();
    let prompt = prompt_ai_parse(texto, eh_comprovante, &junta(&contas), &junta(&categorias));
    let parsed = match (&cfg.gemini_api_key, eh_comprovante) {
        // Comprovante com chave do Gemini: nuvem, sem usar a GPU do servidor.
        (Some(chave), true) => {
            let entrada = entrada_do_comprovante(imagem, corpo.get("imageMime").and_then(Value::as_str), pdf).await?;
            let modelos = comprovante_ia::Modelos {
                chave,
                principal: &cfg.gemini_model,
                reserva: &cfg.gemini_model_reserva,
            };
            comprovante_ia::ler(&st.http, &modelos, &prompt, &entrada).await?
        }
        (None, true) if pdf.is_some() => {
            return Err(AppError::code(StatusCode::BAD_REQUEST, "pdf_requires_gemini"))
        }
        // Imagem sem chave (volta ao Ollama) e texto livre do bot (sempre local).
        _ => {
            // Imagem (OCR de comprovante) usa o modelo de visão; texto usa o de texto.
            let modelo = if imagem.is_some() { &cfg.ollama_model } else { &cfg.ollama_text_model };
            let img = imagem.map(texto_js);
            gerar(&st, modelo, &prompt, img.as_deref()).await?
        }
    };

    let achar = |lista: &[(Uuid, String)], alvo: Option<String>| {
        alvo.and_then(|a| {
            lista
                .iter()
                .find(|(_, n)| n.to_lowercase() == a)
                .map(|(id, _)| *id)
        })
    };
    let categoria = achar(&categorias, nome_minusculo(prop(&parsed, "categoryName")?)?);
    let conta = achar(&contas, nome_minusculo(prop(&parsed, "accountName")?)?);
    let primeiro = |a: &str, b: &str| -> AppResult<Value> {
        let (x, y) = (prop(&parsed, a)?, prop(&parsed, b)?);
        Ok(if verdadeiro(x) { x.clone() } else { y.clone() })
    };
    let descricao = primeiro("description", "descricao")?;
    let valor = numero_js(&primeiro("amount", "valor")?);
    let renda = prop(&parsed, "type")? == "income" || prop(&parsed, "tipo")? == "income";
    let quando = primeiro("occurredAt", "data")?;
    Ok(Json(json!({
        "description": if verdadeiro(&descricao) { descricao } else { json!("") },
        "amount": if valor.is_finite() && valor != 0.0 { numero_json(valor) } else { Value::Null },
        "type": if renda { "income" } else { "expense" },
        "categoryId": categoria,
        "accountId": conta,
        "occurredAt": if verdadeiro(&quando) { quando } else { json!(Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()) },
    })))
}

/// `Math.min(1, Math.max(0, n))` com a propagação de NaN do JS.
fn limitar01(n: f64) -> f64 {
    if n.is_nan() {
        n
    } else {
        n.clamp(0.0, 1.0)
    }
}

fn texto_aparado(v: &Value) -> String {
    v.as_str().map(|s| s.trim().to_string()).unwrap_or_default()
}

async fn parse_statement(
    State(st): State<AppState>,
    _user: AuthUser,
    ValidJson(corpo): ValidJson<Value>,
) -> AppResult<Json<Value>> {
    let Some(imagem) = corpo.get("imageBase64").filter(|v| verdadeiro(v)) else {
        return Err(AppError::code(StatusCode::BAD_REQUEST, "image_required"));
    };
    let ano = Utc::now().format("%Y");
    let prompt = format!(
        "Você recebe a captura de tela (print) de um extrato bancário de um app de celular.
A tela lista transações agrupadas por dia. Cada grupo tem um cabeçalho de dia (ex: \"Sex, 14/ago\", \"Qua, 12/ago\").
Cada transação ocupa uma linha com: um ícone à esquerda, um título (ex: \"Pix enviado\", \"Pix recebido\", \"Compra realizada\", \"Pagamento realizado\"), o nome/estabelecimento, a hora (ex: \"22:40\") e o valor (ex: \"-R$ 19,50\" ou \"+R$ 753,00\").

Sua tarefa: extrair TODAS as transações e devolver EXCLUSIVAMENTE um JSON no formato:
{{
  \"rows\": [
    {{
      \"date\": \"DD/MM\" (dia da transação, use o cabeçalho de dia imediatamente ACIMA da linha),
      \"time\": \"HH:mm\" (hora exibida na linha),
      \"title\": \"<o título, ex: Pix enviado>\",
      \"description\": \"<nome/estabelecimento da linha>\",
      \"amount\": <número decimal com sinal: NEGATIVO para saídas/pagamentos (-R$) e POSITIVO para entradas (+R$), ex: -19.50 ou 753.00>,
      \"type\": \"expense\" para saídas ou \"income\" para entradas,
      \"yTop\": <número entre 0 e 1: topo da linha completa da transação, sendo 0 = topo da imagem e 1 = base da imagem>,
      \"yBottom\": <número entre 0 e 1: base da linha completa da transação>
    }}
  ]
}}

Regras IMPORTANTES:
- yTop e yBottom são FRAÇÕES da ALTURA da imagem (0.0 no topo, 1.0 na base). Devem delimitar toda a linha da transação (do ícone/título até logo antes da próxima linha).
- NÃO inclua a barra de status do celular (relógio, bateria), botões de voltar, nem os cabeçalhos de dia como transações — apenas as linhas de transação reais.
- A data (\"DD/MM\") vem SEMPRE do cabeçalho de dia acima da linha. Se o cabeçalho não tiver ano, não invente; o cliente assume o ano atual ({ano}).
- Ordene as linhas de cima para baixo, na mesma ordem em que aparecem na tela.
- Responda APENAS o JSON válido, sem markdown, sem texto adicional."
    );
    // Sempre o modelo de visão: a rota lê print de extrato.
    let parsed = gerar(
        &st,
        &crate::money::config::get().ollama_model,
        &prompt,
        Some(&texto_js(imagem)),
    )
    .await?;
    let brutas: &[Value] = match (&parsed, parsed.get("rows")) {
        (Value::Array(a), _) => a,
        (_, Some(Value::Array(a))) => a,
        _ => &[],
    };
    let mut rows = Vec::new();
    for r in brutas {
        let (amount, y_top, y_bottom) = (
            numero_js(prop(r, "amount")?),
            limitar01(numero_js(prop(r, "yTop")?)),
            limitar01(numero_js(prop(r, "yBottom")?)),
        );
        let data = texto_aparado(prop(r, "date")?);
        if !amount.is_finite() || data.is_empty() {
            continue;
        }
        let y_base = if y_bottom > y_top {
            y_bottom
        } else {
            (y_top + 0.05).min(1.0)
        };
        rows.push(json!({
            "date": data,
            "time": texto_aparado(prop(r, "time")?),
            "title": texto_aparado(prop(r, "title")?),
            "description": texto_aparado(prop(r, "description")?),
            "amount": numero_json(amount),
            "type": if prop(r, "type")? == "income" { "income" } else { "expense" },
            "yTop": numero_json(y_top),
            "yBottom": numero_json(y_base),
        }));
    }
    Ok(Json(json!({ "rows": rows })))
}
