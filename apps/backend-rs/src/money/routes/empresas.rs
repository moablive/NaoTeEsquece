//! Porta de `routes/empresas.ts` — ROTA DE REFERÊNCIA do padrão de porte (veja PORTING.md).
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, patch},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use crate::{
    money::auth::AuthUser,
    money::error::{AppError, AppResult},
    money::util::{fixed2, is_month_string, mes_atual_sp, month_bounds},
    money::validate::{ValidJson, ValidQuery},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(listar).post(criar))
        .route("/resumo", get(resumo))
        .route("/{id}", patch(atualizar).delete(remover))
}

#[derive(Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Empresa {
    pub id: Uuid,
    pub loginhub_id: i32,
    pub nome: String,
    pub cnpj: Option<String>,
    pub cor: Option<String>,
    pub logo: Option<String>,
    pub parent_id: Option<Uuid>,
    #[serde(serialize_with = "crate::money::util::ts")]
    pub created_at: DateTime<Utc>,
}

const COLS: &str = "id, loginhub_id, nome, cnpj, cor, logo, parent_id, created_at";

/// zod `.nullish()` + `.partial()`: distingue "campo ausente" de "campo null".
fn dupla<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CriarBody {
    nome: String,
    #[serde(default)]
    cnpj: Option<String>,
    #[serde(default)]
    cor: Option<String>,
    #[serde(default)]
    parent_id: Option<Uuid>,
    #[serde(default)]
    logo: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AtualizarBody {
    #[serde(default)]
    nome: Option<String>,
    #[serde(default, deserialize_with = "dupla")]
    cnpj: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    cor: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    parent_id: Option<Option<Uuid>>,
    #[serde(default, deserialize_with = "dupla")]
    logo: Option<Option<String>>,
}

fn cor_valida(c: &str) -> bool {
    let h = c.strip_prefix('#');
    matches!(h, Some(h) if (h.len() == 6 || h.len() == 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn logo_valido(l: &str) -> bool {
    l.len() <= 600_000
        && [
            "data:image/webp;base64,",
            "data:image/png;base64,",
            "data:image/jpeg;base64,",
        ]
        .iter()
        .any(|p| {
            l.strip_prefix(p)
                .map(|r| {
                    !r.is_empty()
                        && r.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
                })
                .unwrap_or(false)
        })
}

fn validar_campos(
    nome: Option<&str>,
    cnpj: Option<&str>,
    cor: Option<&str>,
    logo: Option<&str>,
) -> AppResult<()> {
    if let Some(n) = nome {
        let n = n.trim();
        if n.is_empty() || n.chars().count() > 120 {
            return Err(AppError::validation("nome inválido"));
        }
    }
    if cnpj.map(|c| c.trim().chars().count() > 18).unwrap_or(false) {
        return Err(AppError::validation("cnpj inválido"));
    }
    if cor.map(|c| !cor_valida(c.trim())).unwrap_or(false) {
        return Err(AppError::validation("cor inválida"));
    }
    if logo.map(|l| !logo_valido(l)).unwrap_or(false) {
        return Err(AppError::validation("logo inválido"));
    }
    Ok(())
}

/// Recusa empresa de outro dono (o id vem do cliente).
pub async fn garantir_empresa_do_dono(
    db: &PgPool,
    loginhub_id: i32,
    empresa_id: Option<Uuid>,
) -> AppResult<bool> {
    let Some(id) = empresa_id else {
        return Ok(true);
    };
    let r: Option<(Uuid,)> =
        sqlx::query_as("select id from money_empresas where id = $1 and loginhub_id = $2")
            .bind(id)
            .bind(loginhub_id)
            .fetch_optional(db)
            .await?;
    Ok(r.is_some())
}

/// `parentId` não pode fechar ciclo (a empresa virar avó de si mesma).
async fn pai_fecha_ciclo(
    db: &PgPool,
    loginhub_id: i32,
    id: Uuid,
    parent_id: Uuid,
) -> AppResult<bool> {
    let mut atual = Some(parent_id);
    for _ in 0..20 {
        let Some(a) = atual else { break };
        if a == id {
            return Ok(true);
        }
        let r: Option<(Option<Uuid>,)> = sqlx::query_as(
            "select parent_id from money_empresas where id = $1 and loginhub_id = $2",
        )
        .bind(a)
        .bind(loginhub_id)
        .fetch_optional(db)
        .await?;
        atual = r.and_then(|(p,)| p);
    }
    Ok(false)
}

async fn listar(State(st): State<AppState>, user: AuthUser) -> AppResult<Json<Vec<Empresa>>> {
    let rows = sqlx::query_as::<_, Empresa>(
        &(format!("select {COLS} from money_empresas where loginhub_id = $1 order by nome asc")),
    )
    .bind(user.loginhub_id)
    .fetch_all(&st.db)
    .await?;
    Ok(Json(rows))
}

async fn criar(
    State(st): State<AppState>,
    user: AuthUser,
    ValidJson(b): ValidJson<CriarBody>,
) -> AppResult<(StatusCode, Json<Empresa>)> {
    validar_campos(
        Some(&b.nome),
        b.cnpj.as_deref(),
        b.cor.as_deref(),
        b.logo.as_deref(),
    )?;
    if !garantir_empresa_do_dono(&st.db, user.loginhub_id, b.parent_id).await? {
        return Err(AppError::bad_request("empresa_mae_invalida"));
    }
    let nome = b.nome.trim();
    let cnpj = b.cnpj.as_deref().map(str::trim);
    let cor = b.cor.as_deref().map(str::trim);
    let row = sqlx::query_as::<_, Empresa>(&(format!(
        "insert into money_empresas (loginhub_id, nome, cnpj, cor, logo, parent_id) values ($1,$2,$3,$4,$5,$6)
         on conflict do nothing returning {COLS}"
    )))
    .bind(user.loginhub_id)
    .bind(nome)
    .bind(cnpj)
    .bind(cor)
    .bind(b.logo.as_deref())
    .bind(b.parent_id)
    .fetch_optional(&st.db)
    .await?;
    row.map(|r| (StatusCode::CREATED, Json(r)))
        .ok_or_else(|| AppError::conflict("empresa_ja_existe"))
}

async fn atualizar(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    ValidJson(b): ValidJson<AtualizarBody>,
) -> AppResult<Json<Empresa>> {
    validar_campos(
        b.nome.as_deref(),
        b.cnpj.as_ref().and_then(|c| c.as_deref()),
        b.cor.as_ref().and_then(|c| c.as_deref()),
        b.logo.as_ref().and_then(|c| c.as_deref()),
    )?;
    if let Some(Some(pai)) = b.parent_id {
        if !garantir_empresa_do_dono(&st.db, user.loginhub_id, Some(pai)).await?
            || pai_fecha_ciclo(&st.db, user.loginhub_id, id, pai).await?
        {
            return Err(AppError::bad_request("empresa_mae_invalida"));
        }
    }
    if b.nome.is_none()
        && b.cnpj.is_none()
        && b.cor.is_none()
        && b.parent_id.is_none()
        && b.logo.is_none()
    {
        return Err(AppError::bad_request("nada_para_mudar"));
    }
    // Monta o UPDATE só com os campos presentes (Some(None) grava NULL).
    let mut sets: Vec<String> = vec![];
    let mut n = 3;
    for (campo, presente) in [
        ("nome", b.nome.is_some()),
        ("cnpj", b.cnpj.is_some()),
        ("cor", b.cor.is_some()),
        ("parent_id", b.parent_id.is_some()),
        ("logo", b.logo.is_some()),
    ] {
        if presente {
            sets.push(format!("{campo} = ${n}"));
            n += 1;
        }
    }
    let sql = format!(
        "update money_empresas set {} where id = $1 and loginhub_id = $2 returning {COLS}",
        sets.join(", ")
    );
    let mut q = sqlx::query_as::<_, Empresa>(&(sql))
        .bind(id)
        .bind(user.loginhub_id);
    if let Some(v) = &b.nome {
        q = q.bind(v.trim().to_string());
    }
    if let Some(v) = &b.cnpj {
        q = q.bind(v.as_deref().map(|s| s.trim().to_string()));
    }
    if let Some(v) = &b.cor {
        q = q.bind(v.as_deref().map(|s| s.trim().to_string()));
    }
    if let Some(v) = b.parent_id {
        q = q.bind(v);
    }
    if let Some(v) = &b.logo {
        q = q.bind(v.clone());
    }
    q.fetch_optional(&st.db)
        .await?
        .map(Json)
        .ok_or_else(AppError::not_found)
}

async fn remover(
    State(st): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let r = sqlx::query("delete from money_empresas where id = $1 and loginhub_id = $2")
        .bind(id)
        .bind(user.loginhub_id)
        .execute(&st.db)
        .await?;
    if r.rows_affected() == 0 {
        return Err(AppError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResumoQuery {
    month: Option<String>,
}

/// Linha do resumo do mês por empresa (`EmpresaResumo`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmpresaResumo {
    pub empresa_id: Option<Uuid>,
    pub nome: String,
    pub parent_id: Option<Uuid>,
    pub receitas: String,
    pub despesas: String,
    pub resultado: String,
    pub pendentes_receber: String,
    pub pendentes_pagar: String,
    pub qtd_pendentes: i32,
    pub saldo_contas: String,
    pub qtd_contas: i32,
}

#[derive(FromRow)]
struct Mov {
    empresa_id: Option<Uuid>,
    receitas: String,
    despesas: String,
    pend_receber: String,
    pend_pagar: String,
    qtd_pend: i32,
}

#[derive(FromRow)]
struct Sal {
    empresa_id: Option<Uuid>,
    saldo: String,
    qtd: i32,
}

/// Resumo do mês por empresa efetiva (uma linha por empresa + a linha pessoal).
pub async fn resumo_por_empresa(
    db: &PgPool,
    loginhub_id: i32,
    month: &str,
) -> AppResult<Vec<EmpresaResumo>> {
    let (start, end) = month_bounds(month).ok_or_else(|| AppError::validation("mês inválido"))?;
    let lista = sqlx::query_as::<_, Empresa>(
        &(format!("select {COLS} from money_empresas where loginhub_id = $1 order by nome asc")),
    )
    .bind(loginhub_id)
    .fetch_all(db)
    .await?;
    let movimento = sqlx::query_as::<_, Mov>(
        "select (case when t.empresa_pessoal then null else coalesce(t.empresa_id, a.empresa_id) end) as empresa_id,
           coalesce(sum(case when t.status = 'paid' and t.type = 'income' and t.occurred_at >= $2 and t.occurred_at < $3 then t.amount end), 0)::text as receitas,
           coalesce(sum(case when t.status = 'paid' and t.type = 'expense' and t.occurred_at >= $2 and t.occurred_at < $3 then t.amount end), 0)::text as despesas,
           coalesce(sum(case when t.status = 'pending' and t.type = 'income' and t.occurred_at < $3 then t.amount end), 0)::text as pend_receber,
           coalesce(sum(case when t.status = 'pending' and t.type = 'expense' and t.occurred_at < $3 then t.amount end), 0)::text as pend_pagar,
           (count(*) filter (where t.status = 'pending' and t.occurred_at < $3))::int as qtd_pend
         from money_transactions t left join money_accounts a on a.id = t.account_id
         where t.loginhub_id = $1 and t.loan_id is null group by 1",
    )
    .bind(loginhub_id)
    .bind(start)
    .bind(end)
    .fetch_all(db)
    .await?;
    let saldos = sqlx::query_as::<_, Sal>(
        "select a.empresa_id,
           coalesce(sum(a.current_balance) filter (where not a.freeze_balance and a.type not in ('credit_card', 'investment')), 0)::text as saldo,
           (count(*))::int as qtd
         from money_accounts a where a.loginhub_id = $1 group by 1",
    )
    .bind(loginhub_id)
    .fetch_all(db)
    .await?;

    let num = |s: &str| s.parse::<f64>().unwrap_or(0.0);
    let linha = |empresa_id: Option<Uuid>, nome: String, parent_id: Option<Uuid>| {
        let m = movimento.iter().find(|m| m.empresa_id == empresa_id);
        let s = saldos.iter().find(|s| s.empresa_id == empresa_id);
        let receitas = m.map(|m| num(&m.receitas)).unwrap_or(0.0);
        let despesas = m.map(|m| num(&m.despesas)).unwrap_or(0.0);
        EmpresaResumo {
            empresa_id,
            nome,
            parent_id,
            receitas: fixed2(receitas),
            despesas: fixed2(despesas),
            resultado: fixed2(receitas + despesas),
            pendentes_receber: fixed2(m.map(|m| num(&m.pend_receber)).unwrap_or(0.0)),
            pendentes_pagar: fixed2(m.map(|m| num(&m.pend_pagar)).unwrap_or(0.0)),
            qtd_pendentes: m.map(|m| m.qtd_pend).unwrap_or(0),
            saldo_contas: fixed2(s.map(|s| num(&s.saldo)).unwrap_or(0.0)),
            qtd_contas: s.map(|s| s.qtd).unwrap_or(0),
        }
    };
    let mut out: Vec<EmpresaResumo> = lista
        .iter()
        .map(|e| linha(Some(e.id), e.nome.clone(), e.parent_id))
        .collect();
    out.push(linha(None, "Pessoal".into(), None));
    Ok(out)
}

async fn resumo(
    State(st): State<AppState>,
    user: AuthUser,
    ValidQuery(q): ValidQuery<ResumoQuery>,
) -> AppResult<Json<Value>> {
    if q.month
        .as_deref()
        .map(|m| !is_month_string(m))
        .unwrap_or(false)
    {
        return Err(AppError::validation("Expected YYYY-MM"));
    }
    let mes = q.month.unwrap_or_else(mes_atual_sp);
    let empresas = resumo_por_empresa(&st.db, user.loginhub_id, &mes).await?;
    Ok(Json(json!({ "month": mes, "empresas": empresas })))
}
