//! Sincronização incremental com os aparelhos (banco local SQLite de cada um).
//!
//!  - `GET /sync/snapshot`: carga inicial de uma coleção, paginada por id, com o cursor do feed;
//!  - `GET /sync/pull`: o que mudou depois do cursor (`sync_log`), com o documento atual de cada linha;
//!  - `GET /sync/stream`: SSE que só avisa "mudou" (nunca leva dado), alimentado por LISTEN/NOTIFY;
//!  - `idempotente`: escritas reenviadas com `X-Op-Id` devolvem a resposta já dada (fila de escrita offline).
//!
//! O documento de cada linha é o mesmo JSON que a API REST devolve na listagem, para o app trocar a fonte
//! (rede → SQLite) sem mudar o formato dos dados.

use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::extract::{Query, Request, State};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::stream::{self, Stream};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::postgres::PgListener;
use sqlx::PgPool;

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::mail_models::{MailAccount, MailMessageSummary, ACCOUNT_COLS};
use crate::models::{Task, TaskGroup};
use crate::modulos;
use crate::notes_models::{Note, NoteFolder, NoteWorkspace};
use crate::state::AppState;

const PAGINA_PADRAO: i64 = 500;
const PAGINA_MAXIMA: i64 = 1000;
/// Quanto tempo o feed e as respostas de escritas ficam guardados.
const RETENCAO_LOG_DIAS: i32 = 90;
const RETENCAO_OPS_DIAS: i32 = 7;
/// Respostas maiores que isto não são guardadas para repetir (a escrita continua idempotente só pelo status).
const OP_CORPO_MAX: usize = 256 * 1024;
const MAIL_DIAS_PADRAO: i32 = 30;

/// Coleção = nome da tabela; o módulo do plano que a libera.
const COLECOES: [(&str, &str); 7] = [
    ("tasks", "tarefas"),
    ("task_groups", "tarefas"),
    ("notes", "notas"),
    ("note_folders", "notas"),
    ("note_workspaces", "notas"),
    ("mail_accounts", "email"),
    ("mail_messages", "email"),
];

fn modulo_da(colecao: &str) -> Option<&'static str> {
    COLECOES.iter().find(|(c, _)| *c == colecao).map(|(_, m)| *m)
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/snapshot", get(snapshot))
        .route("/pull", get(pull))
        .route("/stream", get(stream_aviso))
}

// ---------- documentos ----------

type Doc = (String, Value);

fn para_docs<T: serde::Serialize>(rows: Vec<T>, id: impl Fn(&T) -> String) -> ApiResult<Vec<Doc>> {
    rows.into_iter()
        .map(|r| Ok((id(&r), serde_json::to_value(&r).map_err(ApiError::internal)?)))
        .collect()
}

/// Documentos de uma coleção do usuário: por ids (pull) ou por página (snapshot, `depois` = último id da página anterior).
async fn buscar_docs(
    db: &PgPool,
    colecao: &str,
    user: &str,
    ids: Option<&[String]>,
    depois: &str,
    limite: i64,
    dias: i32,
) -> ApiResult<Vec<Doc>> {
    macro_rules! tabela {
        ($ty:ty, $tabela:literal) => {{
            let sql = format!(
                "SELECT * FROM {} WHERE user_id = $1 AND ($2::text[] IS NULL OR id = ANY($2)) AND id > $3 ORDER BY id LIMIT $4",
                $tabela
            );
            let rows = sqlx::query_as::<_, $ty>(&sql)
                .bind(user)
                .bind(ids)
                .bind(depois)
                .bind(limite)
                .fetch_all(db)
                .await?;
            para_docs(rows, |r| r.id.clone())
        }};
    }
    match colecao {
        "tasks" => tabela!(Task, "tasks"),
        "task_groups" => tabela!(TaskGroup, "task_groups"),
        "notes" => tabela!(Note, "notes"),
        "note_folders" => tabela!(NoteFolder, "note_folders"),
        "note_workspaces" => tabela!(NoteWorkspace, "note_workspaces"),
        "mail_accounts" => {
            let sql = format!(
                "SELECT {ACCOUNT_COLS} FROM mail_accounts WHERE user_id = $1 AND ($2::text[] IS NULL OR id = ANY($2)) AND id > $3 ORDER BY id LIMIT $4"
            );
            let rows = sqlx::query_as::<_, MailAccount>(&sql)
                .bind(user)
                .bind(ids)
                .bind(depois)
                .bind(limite)
                .fetch_all(db)
                .await?;
            para_docs(rows, |r| r.id.clone())
        }
        "mail_messages" => {
            // Mesmo SELECT da listagem de /mail/messages. Sem corpo: ele vem sob demanda (GET /mail/messages/{id}).
            let rows = sqlx::query_as::<_, MailMessageSummary>(
                "SELECT m.id, m.account_id, a.label AS account_label, m.from_name, m.from_email, m.subject, m.snippet,
                        m.received_at, m.is_read, m.category, s.id AS suggestion_id, m.folder
                   FROM mail_messages m
                   JOIN mail_accounts a ON a.id = m.account_id
                   LEFT JOIN mail_suggestions s ON s.message_id = m.id
                  WHERE m.user_id = $1 AND ($2::text[] IS NULL OR m.id = ANY($2)) AND m.id > $3
                    AND ($2::text[] IS NOT NULL OR m.received_at > now() - ($5::int * interval '1 day'))
                  ORDER BY m.id LIMIT $4",
            )
            .bind(user)
            .bind(ids)
            .bind(depois)
            .bind(limite)
            .bind(dias)
            .fetch_all(db)
            .await?;
            para_docs(rows, |r| r.id.clone())
        }
        _ => Err(ApiError::bad_request("coleção desconhecida")),
    }
}

async fn exigir_modulo(st: &AppState, user: &AuthUser, colecao: &str) -> ApiResult<()> {
    let modulo = modulo_da(colecao).ok_or_else(|| ApiError::bad_request("coleção desconhecida"))?;
    if modulos::do_usuario(&st.db, user.login_hub_id).await?.iter().any(|m| m == modulo) {
        Ok(())
    } else {
        Err(ApiError::with_message(
            StatusCode::FORBIDDEN,
            "MODULO_NAO_CONTRATADO",
            &format!("O módulo \"{modulo}\" não está no seu plano."),
        ))
    }
}

fn limite_de(l: Option<i64>) -> i64 {
    l.unwrap_or(PAGINA_PADRAO).clamp(1, PAGINA_MAXIMA)
}

/// Último seq já usado no sistema (0 se nenhum). Cursor de partida de um snapshot.
async fn seq_atual(db: &PgPool) -> Result<i64, sqlx::Error> {
    let v: Option<i64> = sqlx::query_scalar("SELECT pg_sequence_last_value('sync_log_seq_seq'::regclass)")
        .fetch_one(db)
        .await?;
    Ok(v.unwrap_or(0))
}

// ---------- snapshot ----------

#[derive(Debug, Deserialize)]
struct SnapshotQuery {
    colecao: String,
    #[serde(default)]
    depois: String,
    limite: Option<i64>,
    dias: Option<i32>,
}

async fn snapshot(State(st): State<AppState>, user: AuthUser, Query(q): Query<SnapshotQuery>) -> ApiResult<Json<Value>> {
    exigir_modulo(&st, &user, &q.colecao).await?;
    let limite = limite_de(q.limite);
    // O cursor é lido ANTES das linhas: o que mudar durante a carga volta no pull seguinte (idempotente).
    let cursor = seq_atual(&st.db).await?;
    let dias = q.dias.unwrap_or(MAIL_DIAS_PADRAO).clamp(1, 365);
    let docs = buscar_docs(&st.db, &q.colecao, &user.owner_id(), None, &q.depois, limite, dias).await?;
    let mais = i64::try_from(docs.len()).unwrap_or(0) == limite;
    let proximo = docs.last().map(|(id, _)| id.clone());
    let docs: Vec<Value> = docs.into_iter().map(|(id, doc)| json!({ "id": id, "doc": doc })).collect();
    Ok(Json(json!({ "cursor": cursor, "docs": docs, "mais": mais, "proximo": proximo })))
}

// ---------- pull ----------

#[derive(Debug, Deserialize)]
struct PullQuery {
    cursor: i64,
    limite: Option<i64>,
}

async fn pull(State(st): State<AppState>, user: AuthUser, Query(q): Query<PullQuery>) -> ApiResult<Response> {
    let owner = user.owner_id();
    let piso: i64 = sqlx::query_scalar("SELECT valor FROM sync_meta WHERE chave = 'piso'")
        .fetch_optional(&st.db)
        .await?
        .unwrap_or(0);
    if q.cursor < piso {
        return Ok((StatusCode::GONE, Json(json!({ "error": "cursor_expirado", "message": "Refaça a sincronização completa." }))).into_response());
    }
    let limite = limite_de(q.limite);
    let rows: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT seq, tabela, linha_id, op FROM sync_log WHERE user_id = $1 AND seq > $2 ORDER BY seq LIMIT $3",
    )
    .bind(&owner)
    .bind(q.cursor)
    .bind(limite)
    .fetch_all(&st.db)
    .await?;
    let mais = i64::try_from(rows.len()).unwrap_or(0) == limite;
    let cursor = rows.last().map_or(q.cursor, |r| r.0);

    // Só vale a última operação de cada linha; a ordem de saída é a da última ocorrência.
    let mut ultima: HashMap<(String, String), (usize, String)> = HashMap::new();
    for (i, (_, tabela, id, op)) in rows.iter().enumerate() {
        ultima.insert((tabela.clone(), id.clone()), (i, op.clone()));
    }
    let mut itens: Vec<((String, String), usize, String)> = ultima.into_iter().map(|(k, (i, op))| (k, i, op)).collect();
    itens.sort_by_key(|(_, i, _)| *i);

    let permitidas = permitidas(&st, &user).await?;
    let mut por_colecao: HashMap<String, Vec<String>> = HashMap::new();
    for ((tabela, id), _, op) in &itens {
        if op == "upsert" && permitidas.contains(tabela.as_str()) {
            por_colecao.entry(tabela.clone()).or_default().push(id.clone());
        }
    }
    let mut docs: HashMap<(String, String), Value> = HashMap::new();
    for (colecao, ids) in &por_colecao {
        for (id, doc) in buscar_docs(&st.db, colecao, &owner, Some(ids), "", i64::try_from(ids.len()).unwrap_or(1).max(1), 3650).await? {
            docs.insert((colecao.clone(), id), doc);
        }
    }

    let mudancas: Vec<Value> = itens
        .into_iter()
        .filter(|((tabela, _), _, _)| permitidas.contains(tabela.as_str()))
        .map(|((tabela, id), _, op)| match (op.as_str(), docs.remove(&(tabela.clone(), id.clone()))) {
            ("upsert", Some(doc)) => json!({ "colecao": tabela, "id": id, "op": "upsert", "doc": doc }),
            // Apagada, ou sumiu entre o log e a leitura: para o aparelho dá no mesmo.
            _ => json!({ "colecao": tabela, "id": id, "op": "delete" }),
        })
        .collect();
    Ok(Json(json!({ "cursor": cursor, "mudancas": mudancas, "mais": mais })).into_response())
}

/// Coleções que o plano do usuário libera agora.
async fn permitidas(st: &AppState, user: &AuthUser) -> ApiResult<HashSet<&'static str>> {
    let modulos = modulos::do_usuario(&st.db, user.login_hub_id).await?;
    Ok(COLECOES.iter().filter(|(_, m)| modulos.iter().any(|x| x == m)).map(|(c, _)| *c).collect())
}

// ---------- stream (SSE) ----------

async fn stream_aviso(State(st): State<AppState>, user: AuthUser) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = st.sync_tx.subscribe();
    let owner = user.owner_id();
    // O primeiro evento deixa o aparelho confirmar que o canal está de pé (e conferir o cursor sem esperar mudança).
    let inicio = stream::once(async { Ok(Event::default().event("ola").data("1")) });
    let avisos = stream::unfold((rx, owner), |(mut rx, owner)| async move {
        loop {
            match rx.recv().await {
                Ok(dono) if dono == owner => return Some((Ok(Event::default().event("mudou").data("1")), (rx, owner))),
                Ok(_) => {}
                // Perdeu avisos: manda um só, o pull traz tudo.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    return Some((Ok(Event::default().event("mudou").data("1")), (rx, owner)))
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    Sse::new(futures_util::StreamExt::chain(inicio, avisos)).keep_alive(KeepAlive::new().interval(Duration::from_secs(25)))
}

/// Escuta o NOTIFY do Postgres e repassa o dono da mudança aos streams abertos. Reconecta sozinho se cair.
pub fn start_listener(state: AppState) {
    tokio::spawn(async move {
        loop {
            match PgListener::connect_with(&state.db).await {
                Ok(mut l) => {
                    if l.listen("sync").await.is_err() {
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        continue;
                    }
                    while let Ok(n) = l.recv().await {
                        // Sem ninguém ouvindo o envio falha; não é erro.
                        let _ = state.sync_tx.send(n.payload().to_string());
                    }
                    tracing::warn!("canal de avisos do sync caiu; reconectando");
                }
                Err(e) => tracing::warn!(erro = %e, "não consegui ouvir o NOTIFY do sync"),
            }
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}

/// Poda diária do feed e das respostas de escritas. Chamada pelo ciclo do worker de e-mail.
pub async fn podar(db: &PgPool) {
    let _ = sqlx::query(
        "WITH apagadas AS (DELETE FROM sync_log WHERE criado_em < now() - ($1::int * interval '1 day') RETURNING seq)
         UPDATE sync_meta SET valor = GREATEST(valor, COALESCE((SELECT max(seq) FROM apagadas), 0)) WHERE chave = 'piso'",
    )
    .bind(RETENCAO_LOG_DIAS)
    .execute(db)
    .await;
    let _ = sqlx::query("DELETE FROM sync_ops WHERE criado_em < now() - ($1::int * interval '1 day')")
        .bind(RETENCAO_OPS_DIAS)
        .execute(db)
        .await;
}

// ---------- idempotência das escritas ----------

/// Escrita com `X-Op-Id` (fila offline do aparelho): a primeira execução grava o resultado; reenviar devolve o mesmo
/// resultado sem refazer nada. Sem o cabeçalho (ou em GET) não faz nada. Roda depois da guarda de sessão.
pub async fn idempotente(State(st): State<AppState>, req: Request, next: Next) -> Result<Response, ApiError> {
    let op = req
        .headers()
        .get("x-op-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .filter(|v| !v.is_empty() && v.len() <= 80 && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    let escrita = matches!(*req.method(), Method::POST | Method::PUT | Method::PATCH | Method::DELETE);
    let (Some(op), true, Some(user)) = (op, escrita, req.extensions().get::<AuthUser>().cloned()) else {
        return Ok(next.run(req).await);
    };
    let owner = user.owner_id();

    // Reserva a operação antes de executar: duas entregas simultâneas não rodam as duas.
    let reservou = sqlx::query("INSERT INTO sync_ops (user_id, op_id, status) VALUES ($1, $2, 0) ON CONFLICT DO NOTHING")
        .bind(&owner)
        .bind(&op)
        .execute(&st.db)
        .await?
        .rows_affected()
        == 1;
    if !reservou {
        let (status, corpo): (i32, String) = sqlx::query_as("SELECT status, corpo FROM sync_ops WHERE user_id = $1 AND op_id = $2")
            .bind(&owner)
            .bind(&op)
            .fetch_one(&st.db)
            .await?;
        if status == 0 {
            // Outra entrega da mesma operação ainda está rodando.
            return Err(ApiError::with_message(StatusCode::CONFLICT, "operacao_em_andamento", "Tente de novo em instantes."));
        }
        let mut resp = Response::new(Body::from(corpo));
        *resp.status_mut() = StatusCode::from_u16(u16::try_from(status).unwrap_or(200)).unwrap_or(StatusCode::OK);
        resp.headers_mut().insert("content-type", HeaderValue::from_static("application/json"));
        resp.headers_mut().insert("x-op-repetida", HeaderValue::from_static("1"));
        return Ok(resp);
    }

    let resp = next.run(req).await;
    let (parts, body) = resp.into_parts();
    let bytes = to_bytes(body, OP_CORPO_MAX).await.unwrap_or_default();
    let status = parts.status.as_u16();
    // Falha do servidor não fica gravada: o aparelho tenta de novo e a operação roda de verdade.
    if parts.status.is_server_error() {
        let _ = sqlx::query("DELETE FROM sync_ops WHERE user_id = $1 AND op_id = $2").bind(&owner).bind(&op).execute(&st.db).await;
    } else {
        let _ = sqlx::query("UPDATE sync_ops SET status = $3, corpo = $4 WHERE user_id = $1 AND op_id = $2")
            .bind(&owner)
            .bind(&op)
            .bind(i32::from(status))
            .bind(String::from_utf8_lossy(&bytes).to_string())
            .execute(&st.db)
            .await;
    }
    Ok(Response::from_parts(parts, Body::from(bytes)))
}

#[cfg(test)]
pub(crate) mod tests {
    //! Precisam de Postgres: `DATABASE_URL=postgres://… cargo test sync -- --ignored` (cada teste cria um banco próprio).
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use axum::middleware::{from_fn, from_fn_with_state};
    use axum::routing::post;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;
    use crate::config::Config;

    const USUARIO: i64 = 7;

    pub(crate) fn estado(db: PgPool) -> AppState {
        // O DATABASE_URL real (do #[sqlx::test]) não pode ser trocado: o Config só precisa que a variável exista.
        if std::env::var_os("DATABASE_URL").is_none() {
            std::env::set_var("DATABASE_URL", "postgres://x");
        }
        std::env::set_var("JWT_SECRET", "0123456789abcdef0123456789abcdef");
        std::env::set_var("LOGINHUB_APP_ID", "4");
        AppState::new(db, Config::from_env().expect("config de teste"))
    }

    async fn como_usuario(mut req: Request<Body>, next: Next) -> Response {
        req.extensions_mut().insert(AuthUser { login_hub_id: USUARIO });
        next.run(req).await
    }

    async fn liberar_modulos(db: &PgPool) {
        sqlx::query("INSERT INTO user_modulos (loginhub_id, modulos) VALUES ($1, ARRAY['tarefas','notas','email'])")
            .bind(i32::try_from(USUARIO).unwrap())
            .execute(db)
            .await
            .unwrap();
    }

    async fn json_de(resp: Response) -> (StatusCode, Value) {
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn pedir(app: &Router, uri: &str) -> (StatusCode, Value) {
        json_de(app.clone().oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap()).await
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn triggers_registram_mudancas_relevantes(db: PgPool) {
        sqlx::query("INSERT INTO tasks (id, user_id, description) VALUES ('t1', '7', 'a')").execute(&db).await.unwrap();
        sqlx::query("UPDATE tasks SET description = 'b' WHERE id = 't1'").execute(&db).await.unwrap();
        sqlx::query("DELETE FROM tasks WHERE id = 't1'").execute(&db).await.unwrap();
        let ops: Vec<String> = sqlx::query_scalar("SELECT op FROM sync_log WHERE tabela = 'tasks' ORDER BY seq").fetch_all(&db).await.unwrap();
        assert_eq!(ops, ["upsert", "upsert", "delete"]);

        sqlx::query("INSERT INTO mail_accounts (id, user_id, label, email, imap_host, imap_user, secret_enc) VALUES ('a1','7','L','e@x.com','h','u','s')")
            .execute(&db)
            .await
            .unwrap();
        let antes: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_log").fetch_one(&db).await.unwrap();
        // Carimbo de sincronização não acorda aparelho; trocar o estado da conta, sim.
        sqlx::query("UPDATE mail_accounts SET last_sync_at = now()").execute(&db).await.unwrap();
        let depois: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_log").fetch_one(&db).await.unwrap();
        assert_eq!(antes, depois);
        sqlx::query("UPDATE mail_accounts SET status = 'error'").execute(&db).await.unwrap();
        let fim: i64 = sqlx::query_scalar("SELECT count(*) FROM sync_log").fetch_one(&db).await.unwrap();
        assert_eq!(fim, depois + 1);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn snapshot_e_pull_entregam_o_que_mudou(db: PgPool) {
        liberar_modulos(&db).await;
        sqlx::query("INSERT INTO tasks (id, user_id, description) VALUES ('t1', '7', 'primeira'), ('t2', '8', 'de outro usuário')")
            .execute(&db)
            .await
            .unwrap();
        let app = Router::new().nest("/sync", router()).layer(from_fn(como_usuario)).with_state(estado(db.clone()));

        let (st, snap) = pedir(&app, "/sync/snapshot?colecao=tasks").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(snap["docs"].as_array().unwrap().len(), 1, "só as tarefas do usuário");
        assert_eq!(snap["docs"][0]["doc"]["description"], "primeira");
        let cursor = snap["cursor"].as_i64().unwrap();

        sqlx::query("UPDATE tasks SET description = 'editada' WHERE id = 't1'").execute(&db).await.unwrap();
        sqlx::query("INSERT INTO tasks (id, user_id, description) VALUES ('t3', '7', 'nova')").execute(&db).await.unwrap();
        sqlx::query("DELETE FROM tasks WHERE id = 't3'").execute(&db).await.unwrap();
        let (_, pull) = pedir(&app, &format!("/sync/pull?cursor={cursor}")).await;
        let m = pull["mudancas"].as_array().unwrap();
        assert_eq!(m.len(), 2, "t3 criada e apagada vira só um delete: {pull}");
        assert!(m.iter().any(|c| c["id"] == "t1" && c["op"] == "upsert" && c["doc"]["description"] == "editada"));
        assert!(m.iter().any(|c| c["id"] == "t3" && c["op"] == "delete"));
        assert!(pull["cursor"].as_i64().unwrap() > cursor);

        // Cursor antigo demais (feed podado) pede ressincronização completa.
        sqlx::query("UPDATE sync_meta SET valor = 1000 WHERE chave = 'piso'").execute(&db).await.unwrap();
        let (st, corpo) = pedir(&app, "/sync/pull?cursor=3").await;
        assert_eq!(st, StatusCode::GONE);
        assert_eq!(corpo["error"], "cursor_expirado");
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn modulo_nao_contratado_nao_sincroniza(db: PgPool) {
        sqlx::query("INSERT INTO user_modulos (loginhub_id, modulos) VALUES (7, ARRAY['tarefas'])").execute(&db).await.unwrap();
        let app = Router::new().nest("/sync", router()).layer(from_fn(como_usuario)).with_state(estado(db));
        let (st, _) = pedir(&app, "/sync/snapshot?colecao=notes").await;
        assert_eq!(st, StatusCode::FORBIDDEN);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn escrita_reenviada_com_o_mesmo_op_id_nao_repete(db: PgPool) {
        let vezes = Arc::new(AtomicUsize::new(0));
        let contador = vezes.clone();
        let app = Router::new()
            .route(
                "/criar",
                post(move || {
                    let n = contador.fetch_add(1, Ordering::SeqCst) + 1;
                    async move { (StatusCode::CREATED, Json(json!({ "n": n }))) }
                }),
            )
            .layer(from_fn_with_state(estado(db.clone()), idempotente))
            .layer(from_fn(como_usuario));
        let enviar = |op: &'static str| {
            let app = app.clone();
            async move { app.oneshot(Request::post("/criar").header("x-op-id", op).body(Body::empty()).unwrap()).await.unwrap() }
        };

        let primeira = enviar("op-1").await;
        assert!(primeira.headers().get("x-op-repetida").is_none());
        let (st, corpo) = json_de(primeira).await;
        assert_eq!((st, corpo["n"].as_i64()), (StatusCode::CREATED, Some(1)));

        let repetida = enviar("op-1").await;
        assert!(repetida.headers().get("x-op-repetida").is_some());
        let (st, corpo) = json_de(repetida).await;
        assert_eq!((st, corpo["n"].as_i64()), (StatusCode::CREATED, Some(1)));
        assert_eq!(vezes.load(Ordering::SeqCst), 1);

        let outra = enviar("op-2").await;
        assert_eq!(json_de(outra).await.1["n"], 2);
        // Sem o cabeçalho a rota roda sempre.
        let sem = app.clone().oneshot(Request::post("/criar").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(json_de(sem).await.1["n"], 3);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn poda_sobe_o_piso(db: PgPool) {
        sqlx::query("INSERT INTO tasks (id, user_id, description) VALUES ('t1', '7', 'a')").execute(&db).await.unwrap();
        sqlx::query("UPDATE sync_log SET criado_em = now() - interval '100 days'").execute(&db).await.unwrap();
        podar(&db).await;
        let piso: i64 = sqlx::query_scalar("SELECT valor FROM sync_meta WHERE chave = 'piso'").fetch_one(&db).await.unwrap();
        assert!(piso >= 1);
        assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM sync_log").fetch_one(&db).await.unwrap(), 0);
    }
}
