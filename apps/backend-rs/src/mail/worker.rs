//! Sincronização periódica das caixas e triagem das mensagens novas.
//!
//! Ordem de segurança: o cursor só avança depois que o lote foi gravado; repetir um lote é inofensivo
//! (chave única por conta/pasta/uidvalidity/uid).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use chrono::{NaiveDateTime, Utc};
use chrono_tz::Tz;
use futures_util::StreamExt;
use sqlx::FromRow;

use super::imap::{self, ImapError, Target};
use super::{crypto, money, parse, triage};
use crate::state::AppState;

const FOLDER: &str = "INBOX";
/// Só e-mail recente vira proposta de lançamento financeiro: sem isto, o primeiro deploy
/// despejaria meses de histórico no Telegram do dono de uma vez só.
const DINHEIRO_JANELA_HORAS: i64 = 24;
const TRIAGE_BATCH: i64 = 20;
const MAX_TRIES: i32 = 3;
const RETENTION_DAYS: i64 = 180;
/// Proposta de lançamento que o dono nunca decidiu vira `expired`: sem isto ela segura a mensagem
/// contra a retenção para sempre e ocupa a chave de dedupe de uma cobrança igual meses depois.
const DINHEIRO_EXPIRA_DIAS: i64 = 30;
/// Contas sincronizando ao mesmo tempo: uma caixa lenta não atrasa as outras.
const PARALLEL_ACCOUNTS: usize = 6;
/// Cada espera de IMAP IDLE (abaixo do limite de ~30 min dos servidores).
const IDLE_MAX: Duration = Duration::from_secs(9 * 60);
/// Intervalo mínimo entre duas sincronizações disparadas pelo mesmo vigia.
const IDLE_MIN_GAP: Duration = Duration::from_secs(15);
const BACKOFF_MIN: Duration = Duration::from_secs(30);
const BACKOFF_MAX: Duration = Duration::from_secs(15 * 60);
/// Reservado em `mail_busy` para a triagem não rodar em duas tarefas ao mesmo tempo.
const TRIAGE_LOCK: &str = "__triagem__";

#[derive(Debug, FromRow)]
struct AccountToSync {
    id: String,
    user_id: String,
    imap_host: String,
    imap_port: i32,
    imap_user: String,
    secret_enc: String,
    sync_days: i32,
}

struct BusyGuard<'a> {
    state: &'a AppState,
    id: String,
}

impl<'a> BusyGuard<'a> {
    fn acquire(state: &'a AppState, id: &str) -> Option<Self> {
        let mut busy = state.mail_busy.lock().ok()?;
        busy.insert(id.to_string()).then(|| Self {
            state,
            id: id.to_string(),
        })
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut busy) = self.state.mail_busy.lock() {
            busy.remove(&self.id);
        }
    }
}

fn short(msg: &str) -> String {
    msg.chars().filter(|c| !c.is_control()).take(300).collect()
}

/// Sincroniza uma conta e registra o resultado na própria conta (`status`, `last_error`).
pub async fn sync_account(state: &AppState, account_id: &str) {
    let Some(_guard) = BusyGuard::acquire(state, account_id) else {
        return;
    };
    match run_sync(state, account_id).await {
        Ok(n) => {
            if n > 0 {
                tracing::info!(account = account_id, novas = n, "e-mail sincronizado");
            }
            let _ = sqlx::query("UPDATE mail_accounts SET status = 'ok', last_error = NULL, last_sync_at = now() WHERE id = $1")
                .bind(account_id)
                .execute(&state.db)
                .await;
        }
        Err(e) => {
            tracing::warn!(account = account_id, erro = %e, "sincronização de e-mail falhou");
            let _ = sqlx::query(
                "UPDATE mail_accounts SET status = 'error', last_error = $2 WHERE id = $1",
            )
            .bind(account_id)
            .bind(short(&e))
            .execute(&state.db)
            .await;
        }
    }
}

/// Conta ligada + alvo IMAP (senha decifrada) para falar com o servidor dela.
async fn load_target(state: &AppState, account_id: &str) -> Result<(AccountToSync, Target), String> {
    let key = state
        .config
        .mail_secret_key
        .as_ref()
        .ok_or("módulo de e-mail desligado")?;
    let acc: AccountToSync = sqlx::query_as(
        "SELECT id, user_id, imap_host, imap_port, imap_user, secret_enc, sync_days FROM mail_accounts WHERE id = $1 AND enabled",
    )
    .bind(account_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| e.to_string())?
    .ok_or("conta inexistente ou desligada")?;

    let password = crypto::decrypt(key, &acc.secret_enc)?;
    let target = Target {
        host: acc.imap_host.clone(),
        port: u16::try_from(acc.imap_port).map_err(|_| "porta inválida")?,
        user: acc.imap_user.clone(),
        password,
        test_plain: state.config.mail_test_plain_imap,
    };
    Ok((acc, target))
}

async fn run_sync(state: &AppState, account_id: &str) -> Result<usize, String> {
    let (acc, target) = load_target(state, account_id).await?;

    let folders = ensure_folders(state, &acc, &target).await;
    let cursors: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT folder, uidvalidity, last_uid FROM mail_cursors WHERE account_id = $1",
    )
    .bind(&acc.id)
    .fetch_all(&state.db)
    .await
    .map_err(|e| e.to_string())?;
    let cursor_of = |f: &str| {
        cursors
            .iter()
            .find(|(n, _, _)| n == f)
            .map(|(_, v, l)| (*v, *l))
    };
    let jobs: Vec<imap::FolderJob> = folders
        .iter()
        .map(|(f, _)| {
            (
                f.clone(),
                cursor_of(f)
                    .map(|(v, l)| (u32::try_from(v).unwrap_or(0), u32::try_from(l).unwrap_or(0))),
            )
        })
        .collect();
    let results = imap::fetch_many(
        &target,
        &jobs,
        i64::from(acc.sync_days),
        state.config.mail_max_per_sync,
    )
    .await
    .map_err(|e: ImapError| e.to_string())?;

    let mut inserted = 0usize;
    for (folder, res) in results {
        let role = folders
            .iter()
            .find(|(f, _)| *f == folder)
            .map_or("other", |(_, r)| r.as_str());
        let stored = match res {
            Ok(batch) => store_batch(state, &acc, &folder, role, cursor_of(&folder), batch).await,
            Err(e) => Err(e.to_string()),
        };
        match stored {
            Ok(n) => inserted += n,
            // A Caixa de entrada decide o estado da conta; falha numa pasta secundária não derruba as outras.
            Err(e) if role == "inbox" => return Err(e),
            Err(e) => {
                tracing::warn!(account = %acc.id, pasta = %folder, erro = %e, "pasta não sincronizou")
            }
        }
    }
    Ok(inserted)
}

/// Pastas a sincronizar (Caixa de entrada primeiro). A lista do servidor é renovada a cada 6 h; se o
/// servidor não responder, vale o que já está gravado e, na falta de tudo, só a Caixa de entrada.
async fn ensure_folders(
    state: &AppState,
    acc: &AccountToSync,
    target: &Target,
) -> Vec<(String, String)> {
    let stale: bool = sqlx::query_scalar(
        "SELECT folders_listed_at IS NULL OR folders_listed_at < now() - interval '6 hours' FROM mail_accounts WHERE id = $1",
    )
    .bind(&acc.id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    if stale {
        match imap::list_folders(target).await {
            Ok(list) => {
                for f in list {
                    // Padrão: todas as pastas. Ficam desligadas só as visões que repetem a caixa inteira no Gmail
                    // (Todos os e-mails, Com estrela, Importante); o liga/desliga por pasta fica em Contas e ajustes.
                    let on = !matches!(f.role, "all" | "flagged" | "important");
                    let _ = sqlx::query(
                        "INSERT INTO mail_folders (account_id, folder, role, enabled) VALUES ($1,$2,$3,$4)
                         ON CONFLICT (account_id, folder) DO UPDATE SET role = EXCLUDED.role",
                    )
                    .bind(&acc.id)
                    .bind(&f.name)
                    .bind(f.role)
                    .bind(on)
                    .execute(&state.db)
                    .await;
                }
                let _ =
                    sqlx::query("UPDATE mail_accounts SET folders_listed_at = now() WHERE id = $1")
                        .bind(&acc.id)
                        .execute(&state.db)
                        .await;
            }
            Err(e) => tracing::warn!(account = %acc.id, erro = %e, "não consegui listar as pastas"),
        }
    }
    let mut rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT folder, role FROM mail_folders WHERE account_id = $1 AND (enabled OR role = 'inbox')
          ORDER BY (role = 'inbox') DESC, folder",
    )
    .bind(&acc.id)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    if !rows.iter().any(|(_, r)| r == "inbox") {
        rows.insert(0, (FOLDER.to_string(), "inbox".to_string()));
    }
    rows
}

async fn store_batch(
    state: &AppState,
    acc: &AccountToSync,
    folder: &str,
    role: &str,
    cursor: Option<(i64, i64)>,
    batch: imap::Batch,
) -> Result<usize, String> {
    let cursor_u32 =
        cursor.map(|(v, l)| (u32::try_from(v).unwrap_or(0), u32::try_from(l).unwrap_or(0)));
    let gmail = acc.imap_host.ends_with("gmail.com");

    if batch.reset && cursor.is_some() {
        // UIDVALIDITY mudou: os UIDs guardados não apontam mais para as mesmas mensagens.
        sqlx::query(
            "DELETE FROM mail_messages WHERE account_id = $1 AND folder = $2 AND uidvalidity <> $3",
        )
        .bind(&acc.id)
        .bind(folder)
        .bind(i64::from(batch.uidvalidity))
        .execute(&state.db)
        .await
        .map_err(|e| e.to_string())?;
    }

    let rules = load_rules(state, &acc.user_id)
        .await
        .map_err(|e| e.to_string())?;
    let mut inserted = 0usize;
    let mut max_uid = 0u32;
    for mail in &batch.mails {
        max_uid = max_uid.max(mail.uid);
        let Some(p) = parse::parse(&mail.raw) else {
            continue;
        };
        let received = mail
            .internal_date
            .or(p.sent_at)
            .unwrap_or_else(|| Utc::now().naive_utc());
        // Só a Entrada (e as pastas próprias fora do Gmail) passam pela IA; o resto é guardado para leitura.
        let (category, triage_state) = match triage::match_rules(&rules, &p.from_email) {
            _ if !(role == "inbox" || (role == "other" && !gmail)) => (triage::CAT_NONE, "done"),
            triage::RuleHit::Ignore => (triage::CAT_NOISE, "done"),
            _ if p.is_bulk => (triage::CAT_NEWSLETTER, "done"),
            _ => ("pending", "pending"),
        };
        let res = sqlx::query(
            "INSERT INTO mail_messages (id, account_id, user_id, folder, uidvalidity, uid, message_id, from_name, from_email, to_text,
                                        subject, snippet, body_text, received_at, is_read, is_bulk, category, triage_state, body_html,
                                        unsubscribe_url, unsubscribe_checked)
             SELECT $1::varchar,$2::varchar,$3::text,$4::text,$5::bigint,$6::bigint,$7::text,$8::text,$9::text,$10::text,$11::text,$12::text,$13::text,
                    $14::timestamp,$15::boolean,$16::boolean,$17::text,$18::text,$19::text,$20::text,true
              -- A mesma mensagem em duas pastas (marcador do Gmail, cópia) entra uma vez só, na primeira que a trouxe.
              WHERE $7::text IS NULL OR NOT EXISTS (SELECT 1 FROM mail_messages x WHERE x.account_id = $2::varchar AND x.message_id = $7::text)
             ON CONFLICT (account_id, folder, uidvalidity, uid) DO NOTHING",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&acc.id)
        .bind(&acc.user_id)
        .bind(folder)
        .bind(i64::from(batch.uidvalidity))
        .bind(i64::from(mail.uid))
        .bind(&p.message_id)
        .bind(&p.from_name)
        .bind(&p.from_email)
        .bind(&p.to_text)
        .bind(&p.subject)
        .bind(&p.snippet)
        .bind(&p.body_text)
        .bind(received)
        .bind(mail.seen)
        .bind(p.is_bulk)
        .bind(category)
        .bind(triage_state)
        .bind(&p.body_html)
        .bind(&p.unsubscribe_url)
        .execute(&state.db)
        .await
        .map_err(|e| e.to_string())?;
        inserted += usize::try_from(res.rows_affected()).unwrap_or(0);
    }

    if let Some(w) = &batch.window {
        reconcile_window(state, acc, folder, batch.uidvalidity, w).await?;
    }

    // Primeira sincronização pegou só as mais recentes: o cursor vai ao topo. Nas seguintes, até onde processou.
    let new_last = if batch.reset {
        batch.highest_uid
    } else {
        max_uid.max(cursor_u32.map_or(0, |(_, l)| l))
    };
    sqlx::query(
        "INSERT INTO mail_cursors (account_id, folder, uidvalidity, last_uid) VALUES ($1,$2,$3,$4)
         ON CONFLICT (account_id, folder) DO UPDATE SET uidvalidity = EXCLUDED.uidvalidity, last_uid = EXCLUDED.last_uid",
    )
    .bind(&acc.id)
    .bind(folder)
    .bind(i64::from(batch.uidvalidity))
    .bind(i64::from(new_last))
    .execute(&state.db)
    .await
    .map_err(|e| e.to_string())?;
    Ok(inserted)
}

/// Reflete no banco o que mudou no servidor fora do app: mensagem lida em outro lugar vira lida aqui (o contrário
/// não: "lida" é decisão do app e nunca volta ao servidor) e mensagem apagada ou movida lá some daqui.
async fn reconcile_window(
    state: &AppState,
    acc: &AccountToSync,
    folder: &str,
    uidvalidity: u32,
    w: &imap::Window,
) -> Result<(), String> {
    let uv = i64::from(uidvalidity);
    let seen: Vec<i64> = w.seen.iter().map(|u| i64::from(*u)).collect();
    sqlx::query(
        "UPDATE mail_messages SET is_read = true
          WHERE account_id = $1 AND folder = $2 AND uidvalidity = $3 AND uid = ANY($4) AND NOT is_read",
    )
    .bind(&acc.id)
    .bind(folder)
    .bind(uv)
    .bind(&seen)
    .execute(&state.db)
    .await
    .map_err(|e| e.to_string())?;

    let present: Vec<i64> = w.present.iter().map(|u| i64::from(*u)).collect();
    let min_uid = i64::from(w.min_uid);
    let (total, gone): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE NOT (uid = ANY($4)))
           FROM mail_messages WHERE account_id = $1 AND folder = $2 AND uidvalidity = $3 AND uid >= $5",
    )
    .bind(&acc.id)
    .bind(folder)
    .bind(uv)
    .bind(&present)
    .bind(min_uid)
    .fetch_one(&state.db)
    .await
    .map_err(|e| e.to_string())?;
    // Trava de segurança: resposta estranha do servidor não pode esvaziar a caixa daqui.
    if gone == 0 || (total >= 20 && gone * 2 > total) {
        if gone > 0 {
            tracing::warn!(account = %acc.id, pasta = %folder, total, gone, "exclusões demais de uma vez; ignorei a conferência");
        }
        return Ok(());
    }
    // Sugestão ainda pendente segura a mensagem (mesma regra da retenção).
    sqlx::query(
        "DELETE FROM mail_messages m
          WHERE m.account_id = $1 AND m.folder = $2 AND m.uidvalidity = $3 AND m.uid >= $5 AND NOT (m.uid = ANY($4))
            AND NOT EXISTS (SELECT 1 FROM mail_suggestions s WHERE s.message_id = m.id AND s.status = 'pending')
            AND NOT EXISTS (SELECT 1 FROM mail_money_suggestions d WHERE d.message_id = m.id AND d.status = 'pending')",
    )
    .bind(&acc.id)
    .bind(folder)
    .bind(uv)
    .bind(&present)
    .bind(min_uid)
    .execute(&state.db)
    .await
    .map_err(|e| e.to_string())?;
    Ok(())
}

async fn load_rules(state: &AppState, account_id: &str) -> Result<Vec<triage::RuleRow>, sqlx::Error> {
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT kind, match_type, pattern FROM mail_rules WHERE account_id = $1")
            .bind(account_id)
            .fetch_all(&state.db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(kind, match_type, pattern)| triage::RuleRow {
            kind,
            match_type,
            pattern,
        })
        .collect())
}

#[derive(Debug, FromRow)]
struct PendingMail {
    id: String,
    account_id: String,
    user_id: String,
    from_email: String,
    from_name: Option<String>,
    subject: String,
    body_text: String,
    triage_tries: i32,
    received_at: NaiveDateTime,
}

/// Classifica as mensagens pendentes (uma de cada vez: o Ollama local é o gargalo). Devolve quantas processou.
pub async fn triage_pending(state: &AppState) -> usize {
    // Vigias e ciclo periódico chamam isto; só um de cada vez conversa com o modelo.
    let Some(_guard) = BusyGuard::acquire(state, TRIAGE_LOCK) else {
        return 0;
    };
    let rows: Vec<PendingMail> = match sqlx::query_as(
        "SELECT id, account_id, user_id, from_email, from_name, subject, body_text, triage_tries, received_at
           FROM mail_messages WHERE triage_state = 'pending' AND triage_tries < $1
          ORDER BY received_at DESC LIMIT $2",
    )
    .bind(MAX_TRIES)
    .bind(TRIAGE_BATCH)
    .fetch_all(&state.db)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(erro = %e, "triagem: leitura falhou");
            return 0;
        }
    };

    let tz: Tz = state
        .config
        .calendar_tz
        .parse()
        .unwrap_or(chrono_tz::America::Sao_Paulo);
    let today = Utc::now().with_timezone(&tz).date_naive();
    let mut done = 0;
    for m in rows {
        let llm_on: bool =
            sqlx::query_scalar("SELECT llm_enabled FROM mail_account_settings WHERE account_id = $1")
                .bind(&m.account_id)
                .fetch_optional(&state.db)
                .await
                .ok()
                .flatten()
                .unwrap_or(true);
        let rules = load_rules(state, &m.account_id).await.unwrap_or_default();
        let hit = triage::match_rules(&rules, &m.from_email);
        let injecao = triage::looks_like_injection(&format!("{} {}", m.subject, m.body_text));
        // O mesmo filtro vale para as duas perguntas ao modelo: LLM ligado, remetente não ignorado
        // e texto sem cara de injeção de prompt.
        let pode_ir_ao_modelo = llm_on && hit != triage::RuleHit::Ignore && !injecao;

        let verdict = if !llm_on {
            Ok(triage::Verdict {
                category: triage::CAT_FYI,
                suggestion: None,
            })
        } else if hit == triage::RuleHit::Ignore {
            Ok(triage::Verdict {
                category: triage::CAT_NOISE,
                suggestion: None,
            })
        } else if injecao {
            tracing::warn!(mensagem = %m.id, "e-mail com cara de injeção de prompt: não vai ao modelo");
            Ok(triage::Verdict {
                category: triage::CAT_FYI,
                suggestion: None,
            })
        } else {
            let from = m
                .from_name
                .as_deref()
                .map_or(m.from_email.clone(), |n| format!("{n} <{}>", m.from_email));
            let mail = triage::EmailForLlm {
                from: &from,
                subject: &m.subject,
                body: &m.body_text,
                vip: hit == triage::RuleHit::Vip,
            };
            triage::ask_llm(
                &state.http,
                &state.config.ollama_url,
                &state.config.mail_llm_model,
                &mail,
                today,
            )
            .await
            .map(|out| triage::validate(out, today))
        };

        match verdict {
            Ok(v) => {
                if save_verdict(state, &m, &v).await.is_ok() {
                    done += 1;
                }
                if pode_ir_ao_modelo {
                    propor_dinheiro(state, &m, today).await;
                }
            }
            Err(e) => {
                tracing::warn!(mensagem = %m.id, erro = %e, "triagem falhou, tenta de novo depois");
                let last = m.triage_tries + 1 >= MAX_TRIES;
                let _ = sqlx::query(
                    "UPDATE mail_messages SET triage_tries = triage_tries + 1,
                            triage_state = CASE WHEN $2 THEN 'error' ELSE triage_state END,
                            category = CASE WHEN $2 THEN 'fyi' ELSE category END
                      WHERE id = $1",
                )
                .bind(&m.id)
                .bind(last)
                .execute(&state.db)
                .await;
                // Ollama fora do ar: não adianta insistir nas outras agora.
                break;
            }
        }
    }
    done
}

async fn save_verdict(
    state: &AppState,
    m: &PendingMail,
    v: &triage::Verdict,
) -> Result<(), sqlx::Error> {
    let mut tx = state.db.begin().await?;
    sqlx::query("UPDATE mail_messages SET category = $2, triage_state = 'done' WHERE id = $1")
        .bind(&m.id)
        .bind(v.category)
        .execute(&mut *tx)
        .await?;
    if let Some(s) = &v.suggestion {
        sqlx::query(
            "INSERT INTO mail_suggestions (id, user_id, message_id, title, due_at, priority, summary, confidence)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT (message_id) DO NOTHING",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&m.user_id)
        .bind(&m.id)
        .bind(&s.title)
        .bind(s.due_at)
        .bind(s.priority)
        .bind(&s.summary)
        .bind(s.confidence)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

/// Segunda pergunta ao modelo, só para e-mail que cheira a dinheiro: nasce uma proposta de
/// lançamento em `mail_money_suggestions`. Nada vira transação aqui — quem confirma é o dono,
/// pelo bot do Telegram. Falha de rede/modelo é só log: a triagem da tarefa já foi gravada.
async fn propor_dinheiro(state: &AppState, m: &PendingMail, today: chrono::NaiveDate) {
    // 1) E-mail antigo não vira aviso (histórico não deve virar enxurrada no Telegram).
    let limite = Utc::now().naive_utc() - chrono::Duration::hours(DINHEIRO_JANELA_HORAS);
    if m.received_at < limite {
        return;
    }
    // 2) Só quem tem o módulo financeiro contratado.
    let Ok(loginhub_id) = m.user_id.parse::<i32>() else {
        return;
    };
    let tem_dinheiro: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_modulos um WHERE um.loginhub_id = $1 AND um.ativo
                         AND (um.ate IS NULL OR um.ate > now()) AND 'dinheiro' = ANY(um.modulos))",
    )
    .bind(loginhub_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    if !tem_dinheiro {
        return;
    }
    // 3) Heurística barata antes de gastar o Ollama (que é o gargalo da fila).
    //    O gate, o prompt e a conferência do valor olham EXATAMENTE o mesmo texto: senão o modelo
    //    é chamado por um valor que ele nem vai ver, e `valor_confere` validaria contra o invisível.
    let corpo: String = m.body_text.chars().take(money::PROMPT_BODY_CHARS).collect();
    if !money::parece_movimentacao(&m.subject, &corpo) {
        return;
    }
    let from = m
        .from_name
        .as_deref()
        .map_or(m.from_email.clone(), |n| format!("{n} <{}>", m.from_email));
    let mail = money::EmailForMoney {
        from: &from,
        subject: &m.subject,
        body: &corpo,
    };
    let out = match money::ask_llm(
        &state.http,
        &state.config.ollama_url,
        &state.config.mail_llm_model,
        &mail,
        today,
    )
    .await
    {
        Ok(o) => o,
        Err(e) => {
            tracing::warn!(mensagem = %m.id, erro = %e, "triagem financeira falhou");
            return;
        }
    };
    // O valor é conferido contra o texto do próprio e-mail (anti-alucinação e anti-injeção).
    let texto = format!("{}\n{}", m.subject, corpo);
    let Some(s) = money::validate(&out, today, &texto) else {
        return;
    };

    // 4) Já existe proposta parecida? Banco e loja avisam o mesmo Pix com nomes diferentes de
    //    contraparte (e às vezes sem data), então o índice único não pega. Aqui a comparação
    //    ignora a contraparte e aceita a data com folga — e o desfecho NÃO é engolir o aviso:
    //    ele sai marcado, para o dono conferir antes de lançar duas vezes a mesma coisa.
    let gemea: Option<(String, String)> = sqlx::query_as(
        "SELECT id, status FROM mail_money_suggestions
          WHERE user_id = $1 AND direcao = $2 AND valor_centavos = $3
            AND status IN ('pending', 'approved')
            AND created_at > now() - interval '3 days'
            AND ($4::date IS NULL OR data IS NULL OR abs(data - $4::date) <= 3)
          ORDER BY created_at DESC LIMIT 1",
    )
    .bind(&m.user_id)
    .bind(s.direcao)
    .bind(s.valor_centavos)
    .bind(s.data)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);
    if let Some((outra, status)) = &gemea {
        tracing::warn!(
            mensagem = %m.id, gemea = %outra, status = %status,
            "proposta financeira parecida com outra: vai avisada como possível duplicata"
        );
    }

    let account_label: String = sqlx::query_scalar("SELECT label FROM mail_accounts WHERE id = $1")
        .bind(&m.account_id)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or_default();

    let res = sqlx::query(
        "INSERT INTO mail_money_suggestions
            (id, user_id, message_id, from_email, from_name, subject, account_label, received_at,
             direcao, meio, valor_centavos, contraparte, data, ja_ocorreu, descricao, confidence, possivel_duplicata)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17)
         ON CONFLICT DO NOTHING",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(&m.user_id)
    .bind(&m.id)
    .bind(&m.from_email)
    .bind(&m.from_name)
    .bind(&m.subject)
    .bind(&account_label)
    .bind(m.received_at)
    .bind(s.direcao)
    .bind(s.meio)
    .bind(s.valor_centavos)
    .bind(&s.contraparte)
    .bind(s.data)
    .bind(s.ja_ocorreu)
    .bind(&s.descricao)
    .bind(s.confidence)
    .bind(gemea.is_some())
    .execute(&state.db)
    .await;
    match res {
        Ok(r) if r.rows_affected() > 0 => tracing::info!(
            mensagem = %m.id, direcao = s.direcao, meio = s.meio, centavos = s.valor_centavos,
            "proposta de lançamento financeiro criada"
        ),
        // Conflito = a mesma movimentação já virou aviso (mensagem repetida ou aviso do banco + da
        // loja). Fica em `warn` para a supressão ser visível: é ela que poderia silenciar um aviso.
        Ok(_) => tracing::warn!(mensagem = %m.id, "proposta financeira repetida, aviso suprimido"),
        Err(e) => tracing::warn!(mensagem = %m.id, erro = %e, "não consegui gravar a proposta financeira"),
    }
}

async fn tick(state: &AppState) {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM mail_accounts WHERE enabled ORDER BY last_sync_at NULLS FIRST",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();
    futures_util::stream::iter(ids)
        .for_each_concurrent(PARALLEL_ACCOUNTS, |id| async move {
            sync_account(state, &id).await;
        })
        .await;
    while triage_pending(state).await > 0 {}
    // Proposta financeira esquecida expira (o dono não decidiu em 30 dias): nenhuma transação é
    // criada por isto — só deixa de segurar a mensagem e a chave de dedupe.
    match sqlx::query(
        "UPDATE mail_money_suggestions SET status = 'expired', decided_at = now()
          WHERE status = 'pending' AND created_at < now() - make_interval(days => $1)",
    )
    .bind(i32::try_from(DINHEIRO_EXPIRA_DIAS).unwrap_or(30))
    .execute(&state.db)
    .await
    {
        Ok(r) if r.rows_affected() > 0 => {
            tracing::info!(quantas = r.rows_affected(), "propostas financeiras expiradas sem decisão");
        }
        Err(e) => tracing::warn!(erro = %e, "não consegui expirar propostas financeiras"),
        _ => {}
    }
    let cutoff: NaiveDateTime = (Utc::now() - chrono::Duration::days(RETENTION_DAYS)).naive_utc();
    let _ = sqlx::query(
        "DELETE FROM mail_messages m WHERE m.received_at < $1
            AND NOT EXISTS (SELECT 1 FROM mail_suggestions s WHERE s.message_id = m.id AND s.status = 'pending')
            AND NOT EXISTS (SELECT 1 FROM mail_money_suggestions d WHERE d.message_id = m.id AND d.status = 'pending')",
    )
    .bind(cutoff)
    .execute(&state.db)
    .await;
    crate::sync::podar(&state.db).await;
}

fn backoff(falhas: u32) -> Duration {
    BACKOFF_MIN
        .saturating_mul(2u32.saturating_pow(falhas.saturating_sub(1).min(10)))
        .min(BACKOFF_MAX)
}

/// Vigia da Caixa de entrada de uma conta: espera o aviso do servidor (IMAP IDLE) e sincroniza na hora. Erro de
/// rede ou servidor sem IDLE: espera com recuo crescente; o ciclo periódico continua cobrindo a conta.
async fn vigiar(state: AppState, account_id: String) {
    let mut falhas = 0u32;
    loop {
        let esperar = match load_target(&state, &account_id).await {
            Err(e) => {
                falhas += 1;
                tracing::debug!(account = %account_id, erro = %e, "vigia sem conta utilizável");
                backoff(falhas)
            }
            Ok((_, target)) => match imap::idle_wait(&target, FOLDER, IDLE_MAX).await {
                Ok(novidade) => {
                    falhas = 0;
                    if novidade {
                        sync_account(&state, &account_id).await;
                        while triage_pending(&state).await > 0 {}
                    }
                    IDLE_MIN_GAP
                }
                Err(e) => {
                    falhas += 1;
                    tracing::debug!(account = %account_id, erro = %e, falhas, "IDLE falhou");
                    backoff(falhas)
                }
            },
        };
        tokio::time::sleep(esperar).await;
    }
}

/// Mantém um vigia por conta ligada: conta nova ganha, conta removida ou desligada perde.
/// De quanto em quanto tempo a lista de contas é conferida: conta nova ganha o vigia em até esse tempo.
const WATCHERS_REVISAO_SEG: u64 = 15;

fn start_watchers(state: AppState) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut ativos: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();
        loop {
            let ids: HashSet<String> = sqlx::query_scalar::<_, String>("SELECT id FROM mail_accounts WHERE enabled")
                .fetch_all(&state.db)
                .await
                .unwrap_or_default()
                .into_iter()
                .collect();
            ativos.retain(|id, h| {
                let manter = ids.contains(id) && !h.is_finished();
                if !manter {
                    h.abort();
                }
                manter
            });
            for id in ids {
                ativos
                    .entry(id.clone())
                    .or_insert_with(|| tokio::spawn(vigiar(state.clone(), id)));
            }
            tokio::time::sleep(Duration::from_secs(WATCHERS_REVISAO_SEG)).await;
        }
    });
}

/// Liga o ciclo periódico e os vigias IDLE. Sem `MAIL_SECRET_KEY` o módulo inteiro fica desligado.
pub fn start(state: AppState) {
    if state.config.mail_secret_key.is_none() {
        tracing::info!("módulo de e-mail desligado (MAIL_SECRET_KEY ausente)");
        return;
    }
    start_watchers(state.clone());
    let every = Duration::from_secs(state.config.mail_sync_minutes * 60);
    tokio::spawn(async move {
        // Dá tempo do servidor subir antes da primeira rodada.
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            tick(&state).await;
            tokio::time::sleep(every).await;
        }
    });
}

#[cfg(test)]
mod tests {
    //! Precisam de Postgres: `DATABASE_URL=postgres://… cargo test worker -- --ignored`.
    use sqlx::PgPool;

    use super::*;
    use crate::sync::tests::estado;

    #[test]
    fn recuo_dobra_e_para_no_teto() {
        assert_eq!(backoff(1), BACKOFF_MIN);
        assert_eq!(backoff(2), BACKOFF_MIN * 2);
        assert_eq!(backoff(40), BACKOFF_MAX);
    }

    async fn conta_com_mensagens(db: &PgPool, n: i64) -> AccountToSync {
        sqlx::query("INSERT INTO mail_accounts (id, user_id, label, email, imap_host, imap_user, secret_enc) VALUES ('a1','7','L','e@x.com','h','u','s')")
            .execute(db)
            .await
            .unwrap();
        for uid in 1..=n {
            sqlx::query(
                "INSERT INTO mail_messages (id, account_id, user_id, folder, uidvalidity, uid, received_at)
                 VALUES ($1, 'a1', '7', 'INBOX', 5, $2, now())",
            )
            .bind(format!("m{uid}"))
            .bind(uid)
            .execute(db)
            .await
            .unwrap();
        }
        AccountToSync {
            id: "a1".into(),
            user_id: "7".into(),
            imap_host: "h".into(),
            imap_port: 993,
            imap_user: "u".into(),
            secret_enc: String::new(),
            sync_days: 30,
        }
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn leitura_e_exclusao_feitas_fora_chegam_ao_banco(db: PgPool) {
        let acc = conta_com_mensagens(&db, 5).await;
        let st = estado(db.clone());
        // No servidor: 1 e 2 lidas, 4 apagada.
        let w = imap::Window { min_uid: 1, present: vec![1, 2, 3, 5], seen: vec![1, 2] };
        reconcile_window(&st, &acc, "INBOX", 5, &w).await.unwrap();
        let lidas: Vec<String> = sqlx::query_scalar("SELECT id FROM mail_messages WHERE is_read ORDER BY id").fetch_all(&db).await.unwrap();
        assert_eq!(lidas, ["m1", "m2"]);
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM mail_messages ORDER BY id").fetch_all(&db).await.unwrap();
        assert_eq!(ids, ["m1", "m2", "m3", "m5"]);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn resposta_estranha_nao_esvazia_a_caixa(db: PgPool) {
        let acc = conta_com_mensagens(&db, 30).await;
        let st = estado(db.clone());
        // Servidor "diz" que só existe 1 de 30: mais da metade some de uma vez, então nada é apagado.
        let w = imap::Window { min_uid: 1, present: vec![1], seen: vec![] };
        reconcile_window(&st, &acc, "INBOX", 5, &w).await.unwrap();
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_messages").fetch_one(&db).await.unwrap();
        assert_eq!(total, 30);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "precisa de DATABASE_URL"]
    async fn sugestao_pendente_segura_a_mensagem(db: PgPool) {
        let acc = conta_com_mensagens(&db, 3).await;
        sqlx::query("INSERT INTO mail_suggestions (id, user_id, message_id, title) VALUES ('s1','7','m2','t')").execute(&db).await.unwrap();
        let st = estado(db.clone());
        let w = imap::Window { min_uid: 1, present: vec![1], seen: vec![] };
        reconcile_window(&st, &acc, "INBOX", 5, &w).await.unwrap();
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM mail_messages ORDER BY id").fetch_all(&db).await.unwrap();
        assert_eq!(ids, ["m1", "m2"]);
    }
}
