//! Entrada do financeiro: `bot.rs` chama `mensagem` e `callback` depois da autenticação do Todo.
//! Devolvem `true` quando o update era do financeiro (e já foi tratado); `false` deixa o Todo seguir.

use teloxide::prelude::*;
use teloxide::types::{
    CallbackQuery, ChatId, InlineKeyboardButton, InlineKeyboardMarkup, Message, MessageId, ReplyMarkup,
};

use crate::app::App;
use crate::money::Ev;
use crate::money::api::texto;
use crate::money::format::encode_uri_component;
use crate::money::handlers::{dashboard, loans, reports, start, upcoming, voice};
use crate::money::scenes::{self, Kind, MD, is_command};
use crate::money::ui::{self, BTN_DINHEIRO, BTN_VOLTAR, cb};

/// Endereço público do link de compartilhamento de categoria.
const URL_COMPARTILHAR: &str = "https://naoteesquece.astralwavelabel.com/share";

/// Botões do teclado principal do Todo (`App::menu`): tocar num deles tira o chat de uma cena financeira.
const BOTOES_DO_TODO: [&str; 16] = [
    crate::plano::BTN_CONTA,
    crate::plano::BTN_TAREFAS,
    crate::plano::BTN_NOTAS,
    crate::plano::BTN_EMAIL,
    "✅ Concluir Tarefa",
    "📋 Listar Tarefas",
    "📁 Nova Lista",
    "📂 Minhas Listas",
    "📝 Adicionar Tarefa",
    "❌ Remover Tarefa",
    "🎤 Reunião por Áudio",
    "📝 Minhas Notas",
    "🗂️ Meus Workspaces",
    "📧 Propostas de E-mail",
    "📬 Novos E-mails",
    "📥 Todos os E-mails",
];

/// Texto que abandona uma cena ou um "voz armado": qualquer comando (menos `/cancelar`, que a cena
/// trata) ou botão de menu, do Todo ou do financeiro.
fn abandona_cena(t: &str) -> bool {
    (t.starts_with('/') && !is_command(t, "cancelar")) || BOTOES_DO_TODO.contains(&t) || ui::eh_botao_do_menu(t)
}

/// Mensagem do chat (já autenticado). `true` = era do financeiro.
pub async fn mensagem(app: &App, msg: &Message) -> anyhow::Result<bool> {
    let Some(ev) = Ev::from_message(msg) else {
        return Ok(false);
    };
    let chat = ev.chat_id;
    let texto_msg = ev.text().unwrap_or("").to_string();

    // 1) Cena ativa: tudo do chat vai para ela, a menos que o usuário tenha tocado em outro menu.
    if app.money.tem_cena(chat) {
        if abandona_cena(&texto_msg) {
            app.money.take_scene(chat);
        } else {
            tratar_cena(app, &ev).await?;
            return Ok(true);
        }
    }
    if abandona_cena(&texto_msg) {
        app.money.desarmar_voz(chat);
    }

    // 2) Áudio depois de "Transação por Voz": vira lançamento (sem o botão, o áudio é tarefa do Todo).
    if ev.msg.as_ref().is_some_and(|m| m.voice.is_some()) {
        if app.money.voz_armada(chat) {
            voice::handle_voice(app, &ev).await?;
            return Ok(true);
        }
        return Ok(false);
    }

    if texto_msg.is_empty() {
        return Ok(false);
    }
    comandos(app, &ev, &texto_msg).await
}

async fn tratar_cena(app: &App, ev: &Ev) -> anyhow::Result<()> {
    let Some(mut cena) = app.money.take_scene(ev.chat_id) else {
        return Ok(());
    };
    match scenes::handle(app, ev, &mut cena).await {
        Ok(scenes::Flow::Leave) => {}
        Ok(scenes::Flow::Stay) => app.money.put_scene(ev.chat_id, cena),
        Err(e) => {
            app.money.put_scene(ev.chat_id, cena);
            return Err(e);
        }
    }
    Ok(())
}

async fn entrar(app: &App, ev: &Ev, tipo: Kind) -> anyhow::Result<bool> {
    app.leave_wizard(ev.chat_id);
    scenes::enter(app, ev, tipo).await?;
    Ok(true)
}

const AJUDA_VOZ: &str = "🎙️ *Nova Transação por Voz*\n\nAgora me envie um **áudio** (mensagem de voz) dizendo o que você gastou ou recebeu. Fica salvo em *Registro por voz* no app, sem mexer no saldo, e lá você categoriza e confirma.\n\n_Exemplo: \"Gastei 150 no mercado\" ou \"30 no pão e 80 na farmácia\"_";

/// Comandos e botões do financeiro.
async fn comandos(app: &App, ev: &Ev, t: &str) -> anyhow::Result<bool> {
    if t == BTN_DINHEIRO || is_command(t, "dinheiro") {
        start::send_main_menu(app, ev).await?;
    } else if t == BTN_VOLTAR {
        app.plain_menu(ChatId(ev.chat_id), "🏠 Menu principal").await?;
    } else if t == ui::btn_register() || is_command(t, "registrar") {
        return entrar(app, ev, Kind::Register).await;
    } else if t == ui::btn_scan() || is_command(t, "comprovante") {
        return entrar(app, ev, Kind::Scan).await;
    } else if is_command(t, "anexar") {
        return entrar(app, ev, Kind::Attach).await;
    } else if t == ui::btn_view_category() || is_command(t, "categoria") {
        return entrar(app, ev, Kind::View).await;
    } else if t == ui::btn_change_category() || is_command(t, "trocar") {
        return entrar(app, ev, Kind::Change).await;
    } else if t == ui::btn_voice() || is_command(t, "voz") {
        app.money.armar_voz(ev.chat_id);
        app.reply(ev.chat_id, AJUDA_VOZ, Some(MD), None).await?;
    } else if t == ui::btn_dashboard() || is_command(t, "dashboard") {
        dashboard::show_dashboard(app, ev).await?;
    } else if t == ui::btn_cards() || is_command(t, "cartoes") {
        dashboard::show_cards(app, ev).await?;
    } else if t == ui::btn_balances() || is_command(t, "saldos") {
        dashboard::show_balances(app, ev).await?;
    } else if t == ui::btn_upcoming() || is_command(t, "vencimentos") {
        upcoming::show_upcoming(app, ev).await?;
    } else if t == ui::btn_reports() || is_command(t, "relatorios") {
        reports::show_reports(app, ev).await?;
    } else if t == ui::btn_loans() || is_command(t, "emprestimos") {
        loans::show_loans(app, ev).await?;
    } else if t == ui::btn_general_report() || is_command(t, "relatorio") {
        reports::generate_text_report(app, ev).await?;
    } else {
        return Ok(false);
    }
    // Tocar num botão do financeiro abandona o fluxo do Todo que estivesse aberto.
    app.leave_wizard(ev.chat_id);
    Ok(true)
}

/// `LOANS_given` / `LOANS_received` → o tipo.
fn tipo_de_emprestimo(dados: &str) -> Option<&str> {
    dados
        .strip_prefix("LOANS_")
        .filter(|t| matches!(*t, "given" | "received"))
}

/// `REL_income` / `REL_expense` → o tipo.
fn tipo_de_relatorio(dados: &str) -> Option<&str> {
    dados
        .strip_prefix("REL_")
        .filter(|t| matches!(*t, "income" | "expense"))
}

/// `voz:undo:<chat>:<mensagem>` → `<chat>:<mensagem>` (só dígitos, com `-` no chat de grupo).
fn chave_de_desfazer(dados: &str) -> Option<&str> {
    let chave = dados.strip_prefix("voz:undo:")?;
    let (chat, mensagem) = chave.split_once(':')?;
    let digitos = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    (digitos(chat.strip_prefix('-').unwrap_or(chat)) && digitos(mensagem)).then_some(chave)
}

/// Clique de botão inline (já autenticado). `true` = era do financeiro; o clique é sempre respondido.
pub async fn callback(app: &App, q: &CallbackQuery) -> anyhow::Result<bool> {
    let Some(ev) = Ev::from_callback(q) else {
        return Ok(false);
    };

    let resultado = if app.money.tem_cena(ev.chat_id) {
        tratar_cena(app, &ev).await.map(|()| true)
    } else {
        acoes(app, &ev).await
    };
    if !matches!(resultado, Ok(false)) {
        app.answer_cb(&ev, None).await; // tira o relógio do botão se o fluxo não respondeu
    }
    resultado
}

async fn acoes(app: &App, ev: &Ev) -> anyhow::Result<bool> {
    let Some(dados) = ev.cb_data() else { return Ok(false) };
    if let Some(chave) = chave_de_desfazer(dados) {
        voice::handle_voice_undo(app, ev, chave).await?;
    } else if let Some(tipo) = tipo_de_emprestimo(dados) {
        loans::show_loan_list(app, ev, tipo).await?;
    } else if let Some(tipo) = tipo_de_relatorio(dados) {
        reports::generate_report_chart(app, ev, tipo).await?;
    } else if dados == "TOGGLE_NOTIFY" {
        alternar_notificacao(app, ev).await?;
    } else if let Some(categoria) = dados.strip_prefix("share_").filter(|c| !c.is_empty()) {
        compartilhar(app, ev, categoria).await?;
    } else {
        return Ok(false);
    }
    Ok(true)
}

async fn alternar_notificacao(app: &App, ev: &Ev) -> anyhow::Result<()> {
    let ativada = app.money.alternar_notificacao(&ev.from_id.to_string());
    app.answer_cb(
        ev,
        Some(if ativada {
            "Notificações ativadas!"
        } else {
            "Notificações desativadas!"
        }),
    )
    .await;
    let kb = InlineKeyboardMarkup::new(vec![vec![cb(
        if ativada {
            "🔕 Desativar Notificações"
        } else {
            "🔔 Ativar Notificações"
        },
        "TOGGLE_NOTIFY",
    )]]);
    if let Some(mid) = ev.cb.as_ref().and_then(|c| c.message_id)
        && let Err(e) = app
            .bot
            .edit_message_reply_markup(ChatId(ev.chat_id), MessageId(mid))
            .reply_markup(kb)
            .await
    {
        tracing::error!("Erro ao atualizar botao de notificacao: {e}");
    }
    Ok(())
}

/// Texto e botão do WhatsApp para o link de compartilhamento.
pub fn montar_compartilhamento(token: &str, senha: &str) -> (String, String) {
    let link = format!("{URL_COMPARTILHAR}/{token}");
    let texto = format!("Confira as movimentações desta categoria no Não Te Esquece:\n\n🔗 {link}\n🔑 Senha: {senha}");
    let wa = format!("https://api.whatsapp.com/send?text={}", encode_uri_component(&texto));
    (texto, wa)
}

async fn compartilhar(app: &App, ev: &Ev, categoria: &str) -> anyhow::Result<()> {
    let r: anyhow::Result<()> = async {
        let Some(id) = app.uid(ev).await else { return Ok(()) };
        app.answer_cb(ev, None).await;
        let s = app.money.api.create_share_link(&id, categoria).await?;
        let token = texto(s.get("token").unwrap_or(&serde_json::Value::Null));
        let senha = texto(s.get("password").unwrap_or(&serde_json::Value::Null));
        let (txt, wa) = montar_compartilhamento(&token, &senha);
        let url = reqwest::Url::parse(&wa)?;
        let kb = InlineKeyboardMarkup::new(vec![vec![InlineKeyboardButton::url(
            "🟢 Compartilhar no WhatsApp",
            url,
        )]]);
        app.reply(
            ev.chat_id,
            &format!("✅ Link de compartilhamento gerado com sucesso!\n\n{txt}\n\nO link expira em 24 horas."),
            None,
            Some(ReplyMarkup::InlineKeyboard(kb)),
        )
        .await?;
        Ok(())
    }
    .await;
    if let Err(e) = r {
        tracing::error!("Erro ao gerar link de compartilhamento: {e:#}");
        app.reply_plain(ev.chat_id, "Ocorreu um erro ao gerar o link de compartilhamento.")
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acoes_dos_botoes() {
        assert_eq!(chave_de_desfazer("voz:undo:-100123:45"), Some("-100123:45"));
        assert_eq!(chave_de_desfazer("voz:undo:99:7"), Some("99:7"));
        assert_eq!(chave_de_desfazer("voz:undo:abc"), None);
        assert_eq!(chave_de_desfazer("voz:undo:1:2:3"), None);
        assert_eq!(chave_de_desfazer("voz:undo:1:"), None);
        assert_eq!(tipo_de_emprestimo("LOANS_given"), Some("given"));
        assert_eq!(tipo_de_emprestimo("LOANS_x"), None);
        assert_eq!(tipo_de_relatorio("REL_expense"), Some("expense"));
        assert_eq!(tipo_de_relatorio("REL_"), None);
    }

    #[test]
    fn compartilhamento() {
        let (t, wa) = montar_compartilhamento("tok", "senha1");
        assert!(t.ends_with("🔗 https://naoteesquece.astralwavelabel.com/share/tok\n🔑 Senha: senha1"));
        assert!(!t.contains("money.astralwavelabel.com"));
        assert!(wa.starts_with("https://api.whatsapp.com/send?text=Confira%20as%20movimenta%C3%A7%C3%B5es"));
    }

    #[test]
    fn abandono_de_cena() {
        assert!(abandona_cena("/start"));
        assert!(abandona_cena("📋 Listar Tarefas"));
        assert!(abandona_cena("💰 Dinheiro"));
        assert!(abandona_cena("💵 Empréstimos"));
        assert!(!abandona_cena("/cancelar"));
        assert!(!abandona_cena("Mercado"));
        assert!(!abandona_cena("150,50"));
    }
}
