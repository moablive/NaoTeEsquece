//! Roteamento dos updates: vínculo híbrido → autenticação → wizard ativo →
//! botões do menu e comandos. Equivale ao `index.ts` + `auth.ts` do bot em TS.

use std::sync::Arc;

use anyhow::Result;
use teloxide::prelude::*;
use teloxide::types::{CallbackQuery, ChatId, InlineKeyboardButton, InlineKeyboardMarkup, Message, Update, UpdateKind};

use crate::app::App;
use crate::wizard::{self, Cena, Entrada};
use crate::{api, handlers, mail, mail_money, money, notas, plano};

/// Ponto único de entrada, usado tanto pelo polling quanto pelo gateway.
pub async fn handle_update(app: Arc<App>, update: Update) {
    let chat = match &update.kind {
        UpdateKind::Message(m) => m.chat.id.0,
        UpdateKind::CallbackQuery(q) => q.message.as_ref().map_or(q.from.id.0 as i64, |m| m.chat().id.0),
        _ => return,
    };

    // Um update por vez em cada chat: o wizard depende da ordem.
    let trava = app.lock_do_chat(chat);
    let _guarda = trava.lock().await;

    let resultado = match update.kind {
        UpdateKind::Message(m) => on_message(&app, m).await,
        UpdateKind::CallbackQuery(q) => on_callback(&app, q).await,
        _ => Ok(()),
    };
    if let Err(e) = resultado {
        tracing::error!("[bot] erro ao processar update: {e:#}");
    }
}

/// Vínculo híbrido: `/start <passe>` vindo do deep link emitido no app.
///
/// Vem ANTES do `auth` de propósito: quem chega por aqui ainda não tem vínculo
/// — é o que veio criar. A autenticação de verdade (com 2FA) já aconteceu no PC.
fn passe_do_start(texto: &str) -> Option<&str> {
    let resto = texto.strip_prefix("/start")?;
    // exige separador: "/startx" não é o comando
    if !resto.starts_with(char::is_whitespace) {
        return None;
    }
    resto.split_whitespace().next()
}

async fn vincular(app: &App, msg: &Message, passe: &str, tg: i64) -> Result<()> {
    let chat = msg.chat.id;
    let telegram_id = tg.to_string();
    match api::consumir_passe_de_vinculo(&app.http, &app.cfg, passe, &telegram_id).await {
        Ok(loginhub_id) => {
            app.marcar_vinculado(&telegram_id);
            // O passe some do chat: já morreu no consumo, mas deixá-lo à vista
            // convida a reenviar e a receber "não vale mais" sem entender.
            let _ = app.bot.delete_message(chat, msg.id).await;
            app.html_menu(
                chat,
                &format!(
                    "✅ <b>Telegram vinculado!</b>\n\n\
                     Sua conta do Não Te Esquece (#{loginhub_id}) agora fala com este chat. \
                     Suas tarefas do site e do bot andam juntas, e os lembretes chegam por aqui.\n\n\
                     O que deseja fazer?"
                ),
            )
            .await?;
        }
        Err(e) => {
            tracing::error!("[vinculo] falha ao consumir o passe: {e:#}");
            let _ = app.bot.delete_message(chat, msg.id).await;
            app.html(
                chat,
                "❌ <b>Este link de vínculo não vale mais.</b>\n\n\
                 Ele serve uma vez só e expira em 10 minutos. Abra o Não Te Esquece no navegador, \
                 entre na sua conta e gere outro em <b>Vincular Telegram</b>.",
            )
            .await?;
        }
    }
    Ok(())
}

const URL_APP: &str = "https://naoteesquece.astralwavelabel.com";

const TEXTO_SEM_VINCULO: &str = "🔒 <b>Este bot precisa da sua conta do Não Te Esquece.</b>\n\n\
     1. Abra <b>https://naoteesquece.astralwavelabel.com</b> e entre na sua conta (ou assine em <b>/assine</b>).\n\
     2. Vá em <b>Configurações → Vincular Telegram</b>.\n\
     3. Toque no link que aparecer: ele abre esta conversa e conclui sozinho.\n\n\
     Depois, <b>👤 Minha Conta</b> mostra o seu plano e a validade.\n\
     <i>Senha e código do autenticador nunca são digitados aqui.</i>";

/// "👤 Minha Conta": o login (vínculo feito no app, com 2FA) e a situação da assinatura. Vale para quem ainda não vinculou.
async fn minha_conta(app: &App, chat: ChatId, tg: i64) -> Result<()> {
    let conta = match app.db.conta_por_telegram(&tg.to_string()).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("[conta] erro ao consultar a conta: {e:#}");
            app.plain(chat, "⚠️ Erro interno. Tente novamente em instantes.").await?;
            return Ok(());
        }
    };
    let Some(conta) = conta else {
        app.html_menu(chat, TEXTO_SEM_VINCULO).await?;
        return Ok(());
    };
    app.marcar_vinculado(&tg.to_string());

    let nome = match app.db.reminder_settings(&conta.id.to_string()).await {
        Ok(s) => s.display_name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string),
        Err(_) => None,
    };
    let texto = plano::texto_da_conta(&conta, nome.as_deref(), chrono::Utc::now());
    let url = |s: &str| reqwest::Url::parse(s).ok();
    let mut botoes = Vec::new();
    if let Some(u) = url(URL_APP) {
        botoes.push(InlineKeyboardButton::url("🌐 Abrir o app", u));
    }
    if let Some(u) = url(&format!("{URL_APP}/assine")) {
        botoes.push(InlineKeyboardButton::url("💳 Ver planos", u));
    }
    app.html_inline(chat, &texto, InlineKeyboardMarkup::new(vec![botoes])).await?;
    Ok(())
}

/// Vale quem tem a conta do LoginHub vinculada a este Telegram. O vínculo nasce
/// no app, com 2FA cumprido — nunca por senha digitada no chat.
///
/// `Ok(true)` = pode seguir; `Ok(false)` = já respondeu e deve parar.
async fn autenticar(app: &App, chat: ChatId, tg: i64) -> Result<bool> {
    let telegram_id = tg.to_string();
    if app.vinculo_em_cache(&telegram_id) {
        return Ok(true);
    }

    match app.db.user_by_telegram(&telegram_id).await {
        Ok(Some(_)) => {
            app.marcar_vinculado(&telegram_id);
            return Ok(true);
        }
        Ok(None) => {}
        Err(e) => {
            // Falha fechada e sem gravar nada: backend fora do ar nega o acesso,
            // mas a negativa não entra no cache.
            tracing::error!("[auth] erro ao consultar vínculo: {e:#}");
            app.plain(chat, "⚠️ Erro interno. Tente novamente em instantes.").await?;
            return Ok(false);
        }
    }

    app.html_menu(chat, TEXTO_SEM_VINCULO).await?;
    Ok(false)
}

async fn on_message(app: &Arc<App>, msg: Message) -> Result<()> {
    let Some(from) = msg.from.as_ref() else { return Ok(()) };
    let tg = from.id.0 as i64;
    let chat = msg.chat.id;
    let texto = msg.text().unwrap_or("").to_string();

    if let Some(passe) = passe_do_start(&texto) {
        return vincular(app, &msg, passe, tg).await;
    }

    if !msg.chat.is_private() {
        return Ok(()); // bot é de uso privado
    }
    // Minha Conta vem antes da autenticação: é por ela que quem ainda não vinculou descobre como entrar.
    let primeira = texto.split_whitespace().next().unwrap_or("");
    let primeira = primeira.split('@').next().unwrap_or(primeira);
    if texto == plano::BTN_CONTA || primeira == "/conta" {
        app.leave_wizard(chat.0);
        app.money.take_scene(chat.0);
        app.money.desarmar_voz(chat.0);
        return minha_conta(app, chat, tg).await;
    }
    if !autenticar(app, chat, tg).await? {
        return Ok(());
    }

    // Plano: só vale o que a conta contratou. Falha fechada se o banco não responder.
    let modulos = match app.db.modulos_por_telegram(&tg.to_string()).await {
        Ok(m) => m,
        Err(e) => {
            tracing::error!("[plano] erro ao consultar módulos: {e:#}");
            app.plain(chat, "⚠️ Erro interno. Tente novamente em instantes.").await?;
            return Ok(());
        }
    };
    let comando_do_plano = texto.split_whitespace().next().unwrap_or("");
    let comando_do_plano = comando_do_plano.split('@').next().unwrap_or(comando_do_plano);
    if comando_do_plano != "/start" && modulos.is_empty() {
        app.leave_wizard(chat.0);
        app.money.take_scene(chat.0);
        app.html_menu(chat, plano::AVISO_SEM_PLANO).await?;
        return Ok(());
    }
    if let Some(exigido) = plano::modulo_do_texto(&texto, comando_do_plano)
        && !plano::tem(&modulos, exigido)
    {
        app.leave_wizard(chat.0);
        app.html(chat, &plano::aviso_sem_modulo(exigido)).await?;
        return Ok(());
    }
    // Fluxos que ficaram abertos de um módulo que a conta não tem (plano trocado no meio) são descartados.
    if !plano::tem(&modulos, plano::DINHEIRO) {
        app.money.take_scene(chat.0);
        app.money.desarmar_voz(chat.0);
    }
    if !plano::tem(&modulos, plano::TAREFAS) {
        app.leave_wizard(chat.0);
    }

    // Navegação: entrar num módulo abre o teclado dele; "Menu principal" volta. Abandona qualquer fluxo aberto.
    if plano::eh_navegacao(&texto) {
        app.leave_wizard(chat.0);
        app.money.take_scene(chat.0);
        app.money.desarmar_voz(chat.0);
        let modulo = match texto.as_str() {
            plano::BTN_TAREFAS => Some(plano::TAREFAS),
            plano::BTN_NOTAS => Some(plano::NOTAS),
            plano::BTN_EMAIL => Some(plano::EMAIL),
            _ => None,
        };
        if let Some(m) = modulo {
            app.abrir_submenu(chat.0, m);
            app.html_menu(chat, plano::boas_vindas_do_modulo(m)).await?;
            return Ok(());
        }
        app.fechar_submenu(chat.0);
        if texto == plano::BTN_VOLTAR {
            app.plain_menu(chat, "🏠 Menu principal").await?;
            return Ok(());
        }
    }

    // Financeiro (porte do bot do MoneyAPP): cenas, botões do "💰 Dinheiro", comandos e áudio armado.
    if plano::tem(&modulos, plano::DINHEIRO) && money::router::mensagem(app, &msg).await? {
        return Ok(());
    }
    if msg.voice().is_some() && !plano::tem(&modulos, plano::TAREFAS) {
        app.html(chat, &plano::aviso_sem_modulo(plano::TAREFAS)).await?;
        return Ok(());
    }

    // Wizard ativo consome o update. Comando (`/…`) abandona o fluxo e segue.
    if let Some(w) = app.wizard(chat.0) {
        if texto.starts_with('/') {
            app.leave_wizard(chat.0);
        } else {
            let entrada = match (msg.voice(), texto.is_empty()) {
                (Some(v), _) => Entrada::Voz(v.file.id.clone()),
                (None, false) => Entrada::Texto(texto),
                (None, true) => Entrada::Outro,
            };
            return wizard::passo(app, chat, tg, w, entrada).await;
        }
    }

    if let Some(v) = msg.voice() {
        return handlers::voz(app, chat, tg, v.file.id.clone()).await;
    }

    let comando = texto.split_whitespace().next().unwrap_or("");
    let comando = comando.split('@').next().unwrap_or(comando);
    match (texto.as_str(), comando) {
        ("✅ Concluir Tarefa", _) => wizard::entrar(app, chat, tg, Cena::CompleteTask).await,
        ("📋 Listar Tarefas" | "📂 Minhas Listas", _) | (_, "/list") => handlers::listar(app, chat, tg).await,
        ("📁 Nova Lista", _) => wizard::entrar(app, chat, tg, Cena::AddGroup).await,
        ("📝 Adicionar Tarefa", _) => wizard::entrar(app, chat, tg, Cena::AddTask).await,
        ("❌ Remover Tarefa", _) => wizard::entrar(app, chat, tg, Cena::RemoveTask).await,
        ("🎤 Reunião por Áudio", _) | (_, "/reuniao") => wizard::entrar(app, chat, tg, Cena::Meeting).await,
        ("📝 Minhas Notas", _) | (_, "/notas") => notas::listar(app, chat, tg).await,
        ("🗂️ Meus Workspaces", _) | (_, "/workspaces") => notas::workspaces(app, chat, tg).await,
        ("📧 Propostas de E-mail", _) | (_, "/emails") => mail::listar(app, chat, tg).await,
        ("📬 Novos E-mails", _) | (_, "/novos") => mail::novos(app, chat, tg).await,
        ("📥 Todos os E-mails", _) | (_, "/todos") => mail::todos(app, chat, tg).await,
        (_, "/nota") => notas::criar(app, chat, tg, &texto).await,
        (_, "/buscar") => notas::buscar(app, chat, tg, &texto).await,
        (_, "/add") => handlers::adicionar(app, chat, tg, &texto).await,
        (_, "/remove") => handlers::remover(app, chat, tg, &texto).await,
        (_, "/start") => start(app, chat, tg).await,
        _ => Ok(()),
    }
}

async fn start(app: &App, chat: ChatId, tg: i64) -> Result<()> {
    app.fechar_submenu(chat.0);
    let mut nome = "Patrão".to_string();
    if let Ok(Some(user_id)) = app.user_id(tg).await
        && let Ok(s) = app.db.reminder_settings(&user_id).await
            && let Some(n) = s.display_name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                nome = n.to_string();
            }
    app.plain_menu(
        chat,
        &format!("👋 Fala, {nome}! Aqui é o seu Assistente Pessoal.\n\nToque em 👤 Minha Conta para ver o seu plano, ou escolha um módulo."),
    )
    .await?;
    Ok(())
}

async fn on_callback(app: &Arc<App>, q: CallbackQuery) -> Result<()> {
    let tg = q.from.id.0 as i64;
    let Some(msg) = q.message.as_ref() else {
        let _ = app.bot.answer_callback_query(q.id.clone()).await;
        return Ok(());
    };
    let chat = msg.chat().id;
    if !msg.chat().is_private() || !autenticar(app, chat, tg).await? {
        let _ = app.bot.answer_callback_query(q.id.clone()).await;
        return Ok(());
    }

    let modulos = app.db.modulos_por_telegram(&tg.to_string()).await.unwrap_or_default();

    // Botões do resumo de e-mail valem fora de qualquer wizard ou cena.
    if let Some((acao, id)) = q.data.as_deref().and_then(mail::ler_callback) {
        let _ = app.bot.answer_callback_query(q.id.clone()).await;
        if !plano::tem(&modulos, plano::EMAIL) {
            return app.html(chat, &plano::aviso_sem_modulo(plano::EMAIL)).await.map(|_| ());
        }
        return mail::clique(app, chat, msg.id(), tg, acao, id).await;
    }

    // Botões do aviso de dinheiro vindo por e-mail: exigem os dois módulos (e-mail e dinheiro).
    if let Some((acao, id)) = q.data.as_deref().and_then(mail_money::ler_callback) {
        let _ = app.bot.answer_callback_query(q.id.clone()).await;
        for m in [plano::EMAIL, plano::DINHEIRO] {
            if !plano::tem(&modulos, m) {
                return app.html(chat, &plano::aviso_sem_modulo(m)).await.map(|_| ());
            }
        }
        return mail_money::clique(app, chat, msg.id(), tg, acao, id).await;
    }

    // Escolha da conta do lançamento que veio de e-mail (segundo toque, depois de lançar).
    if let Some((proposta, conta)) = q.data.as_deref().and_then(mail_money::ler_callback_conta) {
        let _ = app.bot.answer_callback_query(q.id.clone()).await;
        for m in [plano::EMAIL, plano::DINHEIRO] {
            if !plano::tem(&modulos, m) {
                return app.html(chat, &plano::aviso_sem_modulo(m)).await.map(|_| ());
            }
        }
        return mail_money::clique_conta(app, chat, msg.id(), tg, &proposta, &conta).await;
    }

    // Financeiro: responde o clique sozinho (alguns avisos saem como toast).
    if plano::tem(&modulos, plano::DINHEIRO) && money::router::callback(app, &q).await? {
        return Ok(());
    }

    // Tira o "relógio" do botão, haja o que houver.
    let _ = app.bot.answer_callback_query(q.id.clone()).await;

    if !plano::tem(&modulos, plano::TAREFAS) {
        app.leave_wizard(chat.0);
        return Ok(());
    }
    let (Some(w), Some(data)) = (app.wizard(chat.0), q.data) else {
        return Ok(());
    };
    wizard::passo(app, chat, tg, w, Entrada::Callback(data)).await
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn passe_do_start_so_com_payload() {
        assert_eq!(passe_do_start("/start abc_DEF-123"), Some("abc_DEF-123"));
        assert_eq!(passe_do_start("/start   xyz  resto"), Some("xyz"));
        assert_eq!(passe_do_start("/start"), None);
        assert_eq!(passe_do_start("/startx abc"), None);
        assert_eq!(passe_do_start("oi /start abc"), None);
    }
}
