//! E-mail no bot: resumo diário das propostas de tarefa, /emails, /novos (não lidos) e os botões
//! [✅ Criar tarefa] [🚫 Ignorar].
//!
//! Remetente, assunto e título vêm de e-mail de terceiros: tudo que entra no
//! texto passa por `esc_html`. Aprovar/ignorar é do backend (`api.rs`); o bot só
//! apresenta, avisa e repassa o clique.

use anyhow::Result;
use chrono::NaiveDate;
use teloxide::types::{ChatId, InlineKeyboardButton, InlineKeyboardMarkup, MessageId};

use crate::app::{App, inline};
use crate::db_mail::{DestinoResumoMail, EmailCompleto, EmailNovo, EmailParaAvisar, PropostaMail};
use crate::fmt::{data_hora_br, esc_html};
use crate::tempo::carimbo_para_parede;

/// Quantas propostas vão no resumo diário e na lista de /emails.
const LIMITE_RESUMO: i64 = 5;
const LIMITE_LISTA: i64 = 10;
/// Quantos não lidos o `/novos` mostra.
const LIMITE_NOVOS: i64 = 10;
/// Quantos e-mails (lidos ou não) o "Todos os E-mails" mostra.
const LIMITE_TODOS: i64 = 15;
const LIMITE_TITULO: usize = 120;
const LIMITE_RESUMO_TEXTO: usize = 300;
const LIMITE_ASSUNTO: usize = 100;

/// Prefixo do `callback_data` (limite do Telegram: 64 bytes). Formato:
/// `ml:a:<id>` aprova, `ml:d:<id>` ignora; o id é o uuid de 36 caracteres.
const PREFIXO_CALLBACK: &str = "ml:";

// ── lógica pura ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acao {
    Aprovar,
    Ignorar,
    /// Botão "Exibir e-mail": mostra o e-mail inteiro no chat.
    Ver,
    /// Botão "Marcar como spam": ignora o remetente daqui em diante (regra `ignore`).
    Spam,
}

impl Acao {
    fn rota(self) -> &'static str {
        match self {
            Acao::Aprovar => "approve",
            Acao::Ignorar => "dismiss",
            Acao::Ver => "view",
            Acao::Spam => "spam",
        }
    }
}

pub fn callback_data(acao: Acao, id: &str) -> String {
    let letra = match acao {
        Acao::Aprovar => 'a',
        Acao::Ignorar => 'd',
        Acao::Ver => 'v',
        Acao::Spam => 's',
    };
    format!("{PREFIXO_CALLBACK}{letra}:{id}")
}

/// Só ids no formato de uuid (hex e hífens) passam: o id vai para o caminho da
/// URL do backend e o `callback_data` é entrada de quem clica.
fn id_valido(id: &str) -> bool {
    (1..=36).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

pub fn ler_callback(data: &str) -> Option<(Acao, &str)> {
    let resto = data.strip_prefix(PREFIXO_CALLBACK)?;
    let (letra, id) = resto.split_once(':')?;
    let acao = match letra {
        "a" => Acao::Aprovar,
        "d" => Acao::Ignorar,
        "v" => Acao::Ver,
        "s" => Acao::Spam,
        _ => return None,
    };
    id_valido(id).then_some((acao, id))
}

pub fn teclado_da_proposta(id: &str) -> InlineKeyboardMarkup {
    inline(vec![vec![
        ("✅ Criar tarefa", callback_data(Acao::Aprovar, id)),
        ("🚫 Ignorar", callback_data(Acao::Ignorar, id)),
    ]])
}

fn cortar(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max {
        return s;
    }
    let mut c: String = s.chars().take(max.saturating_sub(1)).collect();
    c.push('…');
    c
}

fn icone_prioridade(p: &str) -> &'static str {
    match p {
        "high" => "🔴",
        "low" => "🟢",
        _ => "🟡",
    }
}

fn remetente(p: &PropostaMail) -> String {
    match p.from_name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => format!("{} &lt;{}&gt;", esc_html(&cortar(n, 60)), esc_html(&cortar(&p.from_email, 80))),
        None => esc_html(&cortar(&p.from_email, 80)),
    }
}

pub fn texto_da_proposta(p: &PropostaMail) -> String {
    let mut t = format!("{} <b>{}</b>", icone_prioridade(&p.priority), esc_html(&cortar(&p.title, LIMITE_TITULO)));
    if let Some(due) = p.due_at {
        t += &format!("\n📅 {}", data_hora_br(carimbo_para_parede(due)));
    }
    let resumo = cortar(&p.summary, LIMITE_RESUMO_TEXTO);
    if !resumo.is_empty() {
        t += &format!("\n{}", esc_html(&resumo));
    }
    t += &format!(
        "\n\n📧 <i>{}</i>\nDe: {}\n📥 {} · 🎯 {}%",
        esc_html(&cortar(&p.subject, LIMITE_ASSUNTO)),
        remetente(p),
        esc_html(&cortar(&p.account_label, 40)),
        (p.confidence.clamp(0.0, 1.0) * 100.0).round(),
    );
    t
}

pub fn cabecalho_do_resumo(n: i64, mostradas: usize) -> String {
    let plural = if n == 1 { "proposta de tarefa" } else { "propostas de tarefa" };
    let mut t = format!("📧 <b>Resumo de e-mail</b>\n{n} {plural} esperando a sua decisão.");
    if n > mostradas as i64 {
        t += &format!("\n<i>Mostrando as {mostradas} mais prováveis; veja o resto com /emails.</i>");
    }
    t
}

/// Hora do resumo (HH:MM de São Paulo) e uma vez por dia. A reivindicação no
/// banco é a segunda trava (dois processos, ou reinício dentro do minuto).
pub fn deve_enviar_resumo(d: &DestinoResumoMail, hhmm: &str, hoje: NaiveDate) -> bool {
    d.digest_enabled && d.digest_time == hhmm && d.last_digest_on != Some(hoje)
}

pub fn texto_confirmado(acao: Acao, titulo_da_tarefa: Option<&str>) -> String {
    match (acao, titulo_da_tarefa) {
        (Acao::Aprovar, Some(t)) => format!("✅ Tarefa criada: <b>{}</b>", esc_html(&cortar(t, LIMITE_TITULO))),
        (Acao::Aprovar, None) => "✅ Tarefa criada.".to_string(),
        (Acao::Ignorar, _) => "🚫 Proposta ignorada.".to_string(),
        (Acao::Ver | Acao::Spam, _) => String::new(),
    }
}

// ── envio ───────────────────────────────────────────────────────────────────

async fn enviar_propostas(app: &App, chat: ChatId, propostas: &[PropostaMail]) -> Result<()> {
    for p in propostas {
        app.html_inline(chat, &texto_da_proposta(p), teclado_da_proposta(&p.id)).await?;
    }
    Ok(())
}

/// `/emails`: as propostas pendentes agora, com os mesmos botões do resumo.
pub async fn listar(app: &App, chat: ChatId, tg: i64) -> Result<()> {
    let Some(user_id) = app.user_id(tg).await? else { return Ok(()) };
    let (propostas, total) = match (
        app.db.propostas_de_email(&user_id, false, LIMITE_LISTA).await,
        app.db.total_de_propostas_pendentes(&user_id, false).await,
    ) {
        (Ok(p), Ok(t)) => (p, t),
        (Err(e), _) | (_, Err(e)) => {
            tracing::error!("[mail] erro ao listar propostas: {e:#}");
            app.plain(chat, "⚠️ Não consegui buscar as propostas agora. Tente de novo em instantes.").await?;
            return Ok(());
        }
    };
    if propostas.is_empty() {
        app.plain(chat, "📧 Nenhuma proposta de tarefa pendente.\n\nConecte uma caixa na visão E-mail do Não Te Esquece.").await?;
        return Ok(());
    }
    app.html(chat, &cabecalho_do_resumo(total, propostas.len())).await?;
    enviar_propostas(app, chat, &propostas).await
}

fn icone_categoria(c: &str) -> &'static str {
    match c {
        "action_needed" => "🟠",
        "fyi" => "🔵",
        "newsletter" => "🟣",
        "noise" => "⚪",
        _ => "✉️",
    }
}

fn linha_do_novo(e: &EmailNovo) -> String {
    let de = match e.from_name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => cortar(n, 50),
        None => cortar(&e.from_email, 50),
    };
    let assunto = cortar(&e.subject, LIMITE_ASSUNTO);
    let assunto = if assunto.is_empty() { "(sem assunto)".to_string() } else { assunto };
    format!(
        "{} <b>{}</b>\n{}\n<i>{} · {}</i>",
        icone_categoria(&e.category),
        esc_html(&de),
        esc_html(&assunto),
        data_hora_br(carimbo_para_parede(e.received_at)),
        esc_html(&cortar(&e.account_label, 40)),
    )
}

pub fn texto_dos_novos(total: i64, emails: &[EmailNovo]) -> String {
    let plural = if total == 1 { "e-mail não lido" } else { "e-mails não lidos" };
    let mut t = format!("📬 <b>{total} {plural}</b> na caixa de entrada\n");
    for e in emails {
        t += &format!("\n{}\n", linha_do_novo(e));
    }
    if total > emails.len() as i64 {
        t += &format!("\n<i>Mostrando os {} mais recentes; o resto está na visão E-mail do Não Te Esquece.</i>", emails.len());
    }
    t
}

const URL_APP: &str = "https://naoteesquece.astralwavelabel.com";
/// Corpo do e-mail no chat: o resto fica no app (o Telegram aceita 4096 caracteres por mensagem).
const LIMITE_CORPO: usize = 3500;
const LIMITE_PREVIA: usize = 200;
/// Acima disto, os avisos de uma rodada viram uma mensagem só (não enche o chat numa rajada).
const MAX_AVISOS_SOLTOS: usize = 3;

fn nome_do_remetente(nome: Option<&str>, email: &str) -> String {
    match nome.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => format!("{} &lt;{}&gt;", esc_html(&cortar(n, 60)), esc_html(&cortar(email, 80))),
        None => esc_html(&cortar(email, 80)),
    }
}

/// O e-mail inteiro, com os dados de terceiros escapados e o corpo limitado.
pub fn texto_do_email(e: &EmailCompleto) -> String {
    let assunto = cortar(&e.subject, LIMITE_ASSUNTO);
    let assunto = if assunto.is_empty() { "(sem assunto)".to_string() } else { assunto };
    let mut t = format!(
        "📧 <b>{}</b>\nDe: {}\n",
        esc_html(&assunto),
        nome_do_remetente(e.from_name.as_deref(), &e.from_email)
    );
    if let Some(para) = e.to_text.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        t += &format!("Para: {}\n", esc_html(&cortar(para, 120)));
    }
    t += &format!("📥 {} · {}\n\n", esc_html(&cortar(&e.account_label, 40)), data_hora_br(carimbo_para_parede(e.received_at)));
    let corpo = e.body_text.trim();
    if corpo.is_empty() {
        t += "<i>(e-mail sem texto: abra no app para ver o original)</i>";
    } else if corpo.chars().count() > LIMITE_CORPO {
        let cortado: String = corpo.chars().take(LIMITE_CORPO).collect();
        t += &format!("{}…\n\n<i>Texto cortado: veja o e-mail completo no app.</i>", esc_html(&cortado));
    } else {
        t += &esc_html(corpo);
    }
    t
}

/// Botão de link (o Telegram só aceita http/https aqui; `mailto:` e o resto ficam de fora).
fn botao_link(texto: &str, url: &str) -> Option<InlineKeyboardButton> {
    let u = reqwest::Url::parse(url).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| InlineKeyboardButton::url(texto, u))
}

fn teclado_do_email(e: &EmailCompleto, id: &str) -> InlineKeyboardMarkup {
    let mut linha = Vec::new();
    linha.extend(botao_link("🌐 Abrir no app", URL_APP));
    if let Some(u) = e.unsubscribe_url.as_deref() {
        linha.extend(botao_link("🚫 Cancelar inscrição", u));
    }
    let spam = InlineKeyboardButton::callback("🗑 Marcar como spam", callback_data(Acao::Spam, id));
    InlineKeyboardMarkup::new(vec![linha, vec![spam]])
}

/// Botão "Exibir e-mail": manda o e-mail inteiro em mensagem nova e marca como lido (só no app).
async fn exibir(app: &App, chat: ChatId, tg: i64, id: &str) -> Result<()> {
    let Some(user_id) = app.user_id(tg).await? else { return Ok(()) };
    match app.db.email_para_exibir(&user_id, id).await {
        Ok(Some(e)) => {
            app.longo(chat, &texto_do_email(&e), Some(teclado_do_email(&e, id).into())).await?;
            if let Err(err) = app.db.marcar_email_lido(&user_id, id).await {
                tracing::warn!("[mail] não consegui marcar {id} como lido: {err:#}");
            }
        }
        Ok(None) => {
            app.plain(chat, "📭 Não encontrei esse e-mail (pode ter sido removido).").await?;
        }
        Err(err) => {
            tracing::error!("[mail] erro ao abrir o e-mail {id}: {err:#}");
            app.plain(chat, "⚠️ Não consegui abrir o e-mail agora. Tente de novo em instantes.").await?;
        }
    }
    Ok(())
}

/// Botão "Marcar como spam": cria a regra `ignore` do remetente (os próximos e-mails dele entram
/// como ruído, sem IA nem aviso) e dá por lidos os que já estão no app. Troca a mensagem pelo resultado.
async fn marcar_spam(app: &App, chat: ChatId, msg: MessageId, tg: i64, id: &str) -> Result<()> {
    let Some(user_id) = app.user_id(tg).await? else { return Ok(()) };
    match app.db.marcar_remetente_como_spam(&user_id, id).await {
        Ok(Some(remetente)) => app.editar_html(chat, msg, &texto_spam(&remetente)).await,
        Ok(None) => app.plain(chat, "📭 Não encontrei esse e-mail (pode ter sido removido).").await.map(|_| ()),
        Err(err) => {
            tracing::error!("[mail] erro ao marcar {id} como spam: {err:#}");
            app.plain(chat, "⚠️ Não consegui marcar como spam agora. Tente de novo em instantes.").await.map(|_| ())
        }
    }
}

pub fn texto_spam(remetente: &str) -> String {
    format!("🗑 <b>{}</b> marcado como spam. Não vou mais avisar e-mails dele.", esc_html(remetente))
}

fn texto_do_aviso(e: &EmailParaAvisar) -> String {
    let assunto = cortar(&e.subject, LIMITE_ASSUNTO);
    let assunto = if assunto.is_empty() { "(sem assunto)".to_string() } else { assunto };
    let mut t = format!(
        "📬 <b>Novo e-mail</b>\nDe: {}\n<b>{}</b>",
        nome_do_remetente(e.from_name.as_deref(), &e.from_email),
        esc_html(&assunto)
    );
    let previa = cortar(&e.snippet, LIMITE_PREVIA);
    if !previa.is_empty() {
        t += &format!("\n<i>{}</i>", esc_html(&previa));
    }
    t += &format!("\n📥 {}", esc_html(&cortar(&e.account_label, 40)));
    t
}

fn rotulo_do_botao(nome: Option<&str>, email: &str, assunto: &str) -> String {
    let de = cortar(nome.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(email), 18);
    let assunto = cortar(assunto, 24);
    format!("👁 {de}: {}", if assunto.is_empty() { "(sem assunto)".to_string() } else { assunto })
}

/// Cron de minuto: avisa os e-mails novos da caixa de entrada, cada um com o botão "Exibir e-mail".
pub async fn avisar_novos(app: &App) -> Result<()> {
    let todos = app.db.emails_para_avisar().await?;
    let mut por_usuario: std::collections::BTreeMap<String, Vec<EmailParaAvisar>> = std::collections::BTreeMap::new();
    for e in todos {
        por_usuario.entry(e.user_id.clone()).or_default().push(e);
    }
    for (user_id, lista) in por_usuario {
        let telegram_id = lista[0].telegram_id.clone();
        if !crate::notify::notificacao_ligada(&app.cfg.disabled_notifications_file, &telegram_id) {
            continue;
        }
        let Ok(chat) = telegram_id.parse::<i64>() else { continue };
        // Reivindica antes de enviar: no máximo um aviso por e-mail, mesmo se o envio falhar.
        let ids: Vec<String> = lista.iter().map(|e| e.id.clone()).collect();
        app.db.marcar_emails_avisados(&ids).await?;
        if let Err(e) = enviar_avisos(app, ChatId(chat), &lista).await {
            tracing::error!("[mail] falha ao avisar e-mails novos de {user_id}: {e:#}");
        } else {
            tracing::info!("📬 {} e-mail(s) novo(s) avisado(s) para {telegram_id}", lista.len());
        }
    }
    Ok(())
}

async fn enviar_avisos(app: &App, chat: ChatId, lista: &[EmailParaAvisar]) -> Result<()> {
    if lista.len() <= MAX_AVISOS_SOLTOS {
        for e in lista {
            let teclado = inline(vec![vec![
                ("👁 Exibir e-mail", callback_data(Acao::Ver, &e.id)),
                ("🗑 Spam", callback_data(Acao::Spam, &e.id)),
            ]]);
            app.html_inline(chat, &texto_do_aviso(e), teclado).await?;
        }
        return Ok(());
    }
    let mut t = format!("📬 <b>{} novos e-mails</b>\n", lista.len());
    for e in lista.iter().rev().take(8) {
        let assunto = cortar(&e.subject, LIMITE_ASSUNTO);
        t += &format!(
            "\n• <b>{}</b>\n  {}",
            esc_html(&cortar(e.from_name.as_deref().filter(|n| !n.trim().is_empty()).unwrap_or(&e.from_email), 50)),
            esc_html(if assunto.is_empty() { "(sem assunto)" } else { &assunto })
        );
    }
    if lista.len() > 8 {
        t += "\n\n<i>Mostrando os 8 mais recentes; o resto está em 📬 Novos E-mails.</i>";
    }
    let rotulos: Vec<(String, String)> = lista
        .iter()
        .rev()
        .take(8)
        .map(|e| (rotulo_do_botao(e.from_name.as_deref(), &e.from_email, &e.subject), callback_data(Acao::Ver, &e.id)))
        .collect();
    let teclado = inline(rotulos.iter().map(|(r, d)| vec![(r.as_str(), d.clone())]).collect());
    app.html_inline(chat, &t, teclado).await?;
    Ok(())
}

/// `/novos`: os não lidos das caixas de entrada de todas as contas.
pub async fn novos(app: &App, chat: ChatId, tg: i64) -> Result<()> {
    let Some(user_id) = app.user_id(tg).await? else { return Ok(()) };
    let (emails, total) = match (
        app.db.emails_novos(&user_id, LIMITE_NOVOS).await,
        app.db.total_de_emails_novos(&user_id).await,
    ) {
        (Ok(e), Ok(t)) => (e, t),
        (Err(e), _) | (_, Err(e)) => {
            tracing::error!("[mail] erro ao buscar e-mails novos: {e:#}");
            app.plain(chat, "⚠️ Não consegui buscar os e-mails agora. Tente de novo em instantes.").await?;
            return Ok(());
        }
    };
    if emails.is_empty() {
        app.plain(chat, "📭 Nenhum e-mail novo na caixa de entrada.").await?;
        return Ok(());
    }
    let rotulos: Vec<(String, String)> = emails
        .iter()
        .map(|e| (rotulo_do_botao(e.from_name.as_deref(), &e.from_email, &e.subject), callback_data(Acao::Ver, &e.id)))
        .collect();
    let teclado = inline(rotulos.iter().map(|(r, d)| vec![(r.as_str(), d.clone())]).collect());
    app.html_inline(chat, &texto_dos_novos(total, &emails), teclado).await?;
    Ok(())
}

/// "Todos os E-mails": os mais recentes da caixa de entrada (lidos ou não), cada um com o botão de exibir.
pub async fn todos(app: &App, chat: ChatId, tg: i64) -> Result<()> {
    let Some(user_id) = app.user_id(tg).await? else { return Ok(()) };
    let emails = match app.db.emails_da_entrada(&user_id, false, LIMITE_TODOS).await {
        Ok(e) => e,
        Err(e) => {
            tracing::error!("[mail] erro ao buscar e-mails: {e:#}");
            app.plain(chat, "⚠️ Não consegui buscar os e-mails agora. Tente de novo em instantes.").await?;
            return Ok(());
        }
    };
    if emails.is_empty() {
        app.plain(chat, "📭 Nenhum e-mail na caixa de entrada.").await?;
        return Ok(());
    }
    let mut t = format!("📥 <b>Últimos {} e-mails</b> da caixa de entrada\n", emails.len());
    for e in &emails {
        t += &format!("\n{}\n", linha_do_novo(e));
    }
    t += "\n<i>Toque num botão para exibir. Os mais antigos estão no app.</i>";
    let rotulos: Vec<(String, String)> = emails
        .iter()
        .map(|e| (rotulo_do_botao(e.from_name.as_deref(), &e.from_email, &e.subject), callback_data(Acao::Ver, &e.id)))
        .collect();
    let teclado = inline(rotulos.iter().map(|(r, d)| vec![(r.as_str(), d.clone())]).collect());
    app.html_inline(chat, &t, teclado).await?;
    Ok(())
}

/// Cron de minuto: no horário de cada usuário, um resumo por dia.
pub async fn resumos(app: &App) -> Result<()> {
    let agora = crate::tempo::agora_local();
    let hhmm = crate::fmt::hora_minuto(agora);
    let hoje = agora.date();
    for d in app.db.destinos_de_resumo_de_email().await? {
        if !deve_enviar_resumo(&d, &hhmm, hoje)
            || !crate::notify::notificacao_ligada(&app.cfg.disabled_notifications_file, &d.telegram_id)
        {
            continue;
        }
        let Ok(chat) = d.telegram_id.parse::<i64>() else { continue };
        // Reivindica antes de enviar: no máximo um resumo por dia.
        if !app.db.reivindicar_resumo_de_email(&d.user_id, hoje).await? {
            continue;
        }
        if let Err(e) = enviar_resumo(app, ChatId(chat), &d.user_id).await {
            tracing::error!("[mail] falha no resumo de {}: {e:#}", d.user_id);
        } else {
            tracing::info!("📧 Resumo de e-mail enviado para {}", d.telegram_id);
        }
    }
    Ok(())
}

async fn enviar_resumo(app: &App, chat: ChatId, user_id: &str) -> Result<()> {
    let propostas = app.db.propostas_de_email(user_id, true, LIMITE_RESUMO).await?;
    if propostas.is_empty() {
        return Ok(());
    }
    let total = app.db.total_de_propostas_pendentes(user_id, true).await?;
    app.html(chat, &cabecalho_do_resumo(total, propostas.len())).await?;
    enviar_propostas(app, chat, &propostas).await?;
    let ids: Vec<String> = propostas.into_iter().map(|p| p.id).collect();
    app.db.marcar_propostas_avisadas(&ids).await
}

// ── botões ──────────────────────────────────────────────────────────────────

/// Clique em [✅ Criar tarefa] / [🚫 Ignorar]: repassa ao backend e troca a
/// mensagem pelo resultado (sem teclado, então não dá para clicar duas vezes).
pub async fn clique(app: &App, chat: ChatId, msg: MessageId, tg: i64, acao: Acao, id: &str) -> Result<()> {
    if acao == Acao::Ver {
        return exibir(app, chat, tg, id).await;
    }
    if acao == Acao::Spam {
        return marcar_spam(app, chat, msg, tg, id).await;
    }
    match crate::api::decidir_proposta_de_email(&app.http, &app.cfg, &tg.to_string(), id, acao.rota()).await {
        Ok(titulo) => app.editar_html(chat, msg, &texto_confirmado(acao, titulo.as_deref())).await,
        Err(e) => {
            tracing::error!("[mail] falha ao decidir a proposta {id}: {e:#}");
            app.editar_html(chat, msg, "⚠️ Não deu para concluir (a proposta pode já ter sido decidida). Veja /emails.")
                .await
        }
    }
}

// ── testes ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod testes {
    use super::*;
    use chrono::NaiveDate;

    const UUID: &str = "123e4567-e89b-12d3-a456-426614174000";

    #[test]
    fn novos_escapa_html_e_avisa_do_resto() {
        let e = EmailNovo {
            id: UUID.into(),
            from_name: Some("<b>Loja</b>".into()),
            from_email: "x@loja.com".into(),
            subject: String::new(),
            account_label: "Pessoal".into(),
            category: "action_needed".into(),
            received_at: NaiveDate::from_ymd_opt(2026, 12, 4).unwrap().and_hms_opt(12, 0, 0).unwrap(),
        };
        let t = texto_dos_novos(15, &[e]);
        assert!(t.contains("15 e-mails não lidos"));
        assert!(t.contains("&lt;b&gt;Loja"));
        assert!(t.contains("(sem assunto)") && t.contains("🟠") && t.contains("Mostrando os 1"));
        assert!(texto_dos_novos(1, &[]).contains("1 e-mail não lido"));
    }

    fn proposta() -> PropostaMail {
        PropostaMail {
            id: UUID.into(),
            title: "Pagar <boleto> & enviar".into(),
            summary: "  Vence\n sexta  ".into(),
            priority: "high".into(),
            confidence: 0.9,
            due_at: NaiveDate::from_ymd_opt(2026, 12, 4).and_then(|d| d.and_hms_opt(15, 0, 0)),
            from_name: Some("Fulano <x>".into()),
            from_email: "fulano@ex.com".into(),
            subject: "Re: <b>urgente</b>".into(),
            account_label: "Pessoal & CIA".into(),
        }
    }

    fn destino(enabled: bool, hora: &str, ultimo: Option<NaiveDate>) -> DestinoResumoMail {
        DestinoResumoMail {
            user_id: "1".into(),
            telegram_id: "2".into(),
            digest_enabled: enabled,
            digest_time: hora.into(),
            last_digest_on: ultimo,
        }
    }

    #[test]
    fn callback_cabe_no_limite_e_vai_e_volta() {
        let a = callback_data(Acao::Aprovar, UUID);
        let d = callback_data(Acao::Ignorar, UUID);
        assert!(a.len() < 64 && d.len() < 64, "{} {}", a.len(), d.len());
        assert_eq!(ler_callback(&a), Some((Acao::Aprovar, UUID)));
        assert_eq!(ler_callback(&d), Some((Acao::Ignorar, UUID)));
    }

    #[test]
    fn callback_de_exibir_vai_e_volta() {
        let v = callback_data(Acao::Ver, UUID);
        assert!(v.len() < 64);
        assert_eq!(ler_callback(&v), Some((Acao::Ver, UUID)));
    }

    #[test]
    fn email_exibido_escapa_corta_e_so_aceita_link_http() {
        let mut e = EmailCompleto {
            from_name: Some("<b>Loja</b>".into()),
            from_email: "x@loja.com".into(),
            to_text: Some("eu@gmail.com".into()),
            subject: String::new(),
            body_text: "Oi <script>alert(1)</script> & tchau".into(),
            received_at: NaiveDate::from_ymd_opt(2026, 12, 4).unwrap().and_hms_opt(12, 0, 0).unwrap(),
            unsubscribe_url: Some("mailto:sair@loja.com".into()),
            account_label: "Pessoal".into(),
        };
        let t = texto_do_email(&e);
        assert!(t.contains("(sem assunto)") && t.contains("&lt;script&gt;") && t.contains("&amp; tchau") && !t.contains("<script>"));
        assert!(!t.contains("Texto cortado"));
        e.body_text = "a".repeat(LIMITE_CORPO + 10);
        assert!(texto_do_email(&e).contains("Texto cortado"));
        e.body_text.clear();
        assert!(texto_do_email(&e).contains("sem texto"));
        // mailto: não vira botão de link (o Telegram só aceita http/https); https vira.
        assert_eq!(teclado_do_email(&e, UUID).inline_keyboard[0].len(), 1);
        e.unsubscribe_url = Some("https://loja.com/sair".into());
        assert_eq!(teclado_do_email(&e, UUID).inline_keyboard[0].len(), 2);
        e.unsubscribe_url = Some("javascript:alert(1)".into());
        assert_eq!(teclado_do_email(&e, UUID).inline_keyboard[0].len(), 1);
    }

    #[test]
    fn aviso_de_email_novo_tem_remetente_assunto_e_previa() {
        let e = EmailParaAvisar {
            id: UUID.into(),
            user_id: "1".into(),
            telegram_id: "2".into(),
            from_name: None,
            from_email: "a@b.com".into(),
            subject: "Reunião <hoje>".into(),
            snippet: "Posso   confirmar?".into(),
            account_label: "Contato".into(),
        };
        let t = texto_do_aviso(&e);
        assert!(t.contains("Novo e-mail") && t.contains("a@b.com") && t.contains("Reunião &lt;hoje&gt;") && t.contains("Posso confirmar?"));
    }

    #[test]
    fn callback_invalido_e_rejeitado() {
        assert_eq!(ler_callback("cancel"), None);
        assert_eq!(ler_callback("ml:x:abc"), None);
        assert_eq!(ler_callback("ml:a:"), None);
        assert_eq!(ler_callback("ml:a:../../admin"), None);
        assert_eq!(ler_callback("ml:a:abc?telegramId=9"), None);
        assert_eq!(ler_callback(&format!("ml:a:{}", "a".repeat(37))), None);
    }

    #[test]
    fn texto_escapa_dados_externos_e_formata() {
        let t = texto_da_proposta(&proposta());
        assert!(t.starts_with("🔴 <b>Pagar &lt;boleto&gt; &amp; enviar</b>"), "{t}");
        assert!(t.contains("📅 04/12/2026, 12:00:00"), "{t}");
        assert!(t.contains("\nVence sexta"), "{t}");
        assert!(t.contains("<i>Re: &lt;b&gt;urgente&lt;/b&gt;</i>"), "{t}");
        assert!(t.contains("De: Fulano &lt;x&gt; &lt;fulano@ex.com&gt;"), "{t}");
        assert!(t.contains("📥 Pessoal &amp; CIA · 🎯 90%"), "{t}");
        assert!(!t.contains("<boleto>") && !t.contains("<b>urgente"), "{t}");
    }

    #[test]
    fn texto_sem_prazo_nem_resumo_nem_nome() {
        let mut p = proposta();
        (p.due_at, p.summary, p.from_name, p.priority) = (None, String::new(), None, "low".into());
        let t = texto_da_proposta(&p);
        assert!(t.starts_with("🟢 "), "{t}");
        assert!(!t.contains("📅"), "{t}");
        assert!(t.contains("De: fulano@ex.com"), "{t}");
    }

    #[test]
    fn titulo_longo_e_cortado_em_caracteres() {
        let mut p = proposta();
        p.title = "ã".repeat(300);
        let t = texto_da_proposta(&p);
        assert!(t.contains(&format!("{}…", "ã".repeat(LIMITE_TITULO - 1))), "{t}");
    }

    #[test]
    fn cabecalho_pluraliza_e_avisa_do_resto() {
        assert!(cabecalho_do_resumo(1, 1).contains("1 proposta de tarefa esperando"));
        assert!(cabecalho_do_resumo(8, 5).contains("8 propostas de tarefa"));
        assert!(cabecalho_do_resumo(8, 5).contains("Mostrando as 5"));
        assert!(!cabecalho_do_resumo(3, 3).contains("Mostrando"));
    }

    #[test]
    fn resumo_so_na_hora_ligado_e_uma_vez_por_dia() {
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap_or_default();
        let ontem = hoje.pred_opt();
        assert!(deve_enviar_resumo(&destino(true, "08:30", None), "08:30", hoje));
        assert!(deve_enviar_resumo(&destino(true, "08:30", ontem), "08:30", hoje));
        assert!(!deve_enviar_resumo(&destino(true, "08:30", Some(hoje)), "08:30", hoje));
        assert!(!deve_enviar_resumo(&destino(true, "08:30", None), "08:31", hoje));
        assert!(!deve_enviar_resumo(&destino(false, "08:30", None), "08:30", hoje));
    }

    #[test]
    fn confirmacao_por_acao() {
        assert_eq!(texto_confirmado(Acao::Aprovar, Some("a<b")), "✅ Tarefa criada: <b>a&lt;b</b>");
        assert_eq!(texto_confirmado(Acao::Aprovar, None), "✅ Tarefa criada.");
        assert_eq!(texto_confirmado(Acao::Ignorar, Some("x")), "🚫 Proposta ignorada.");
    }

    #[test]
    fn callback_de_spam_vai_e_volta() {
        let s = callback_data(Acao::Spam, UUID);
        assert!(s.len() <= 64);
        assert_eq!(ler_callback(&s), Some((Acao::Spam, UUID)));
        assert_eq!(texto_spam("a<b@x.com"), "🗑 <b>a&lt;b@x.com</b> marcado como spam. Não vou mais avisar e-mails dele.");
    }

    #[test]
    fn rotas_do_backend() {
        assert_eq!(Acao::Aprovar.rota(), "approve");
        assert_eq!(Acao::Ignorar.rota(), "dismiss");
    }
}
