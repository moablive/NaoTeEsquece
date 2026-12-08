//! Estado compartilhado do bot e helpers de envio.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::Result;
use teloxide::payloads::{EditMessageTextSetters, SendMessageSetters};
use teloxide::prelude::*;
use teloxide::types::{
    ChatId, InlineKeyboardButton, InlineKeyboardMarkup, KeyboardMarkup, Message, MessageId,
    ParseMode, ReplyMarkup,
};

use crate::chunk::partes_para_envio;
use crate::config::Config;
use crate::db::Db;
use crate::money::Money;
use crate::push::Pusher;
use crate::wizard::Wizard;

/// Botão que o hub intercepta para voltar ao menu de módulos.
pub const BOTAO_CASA: &str = "🏠 Moabinho IA";

/// TTL curto, e não infinito: sem prazo, o "Desvincular Telegram" do app não
/// teria efeito sobre o bot até reiniciar o container.
const TTL_VINCULO: Duration = Duration::from_secs(60);

pub struct App {
    pub cfg: Config,
    pub bot: Bot,
    pub db: Db,
    pub http: reqwest::Client,
    pub pusher: Pusher,
    /// Financeiro (porte do bot do MoneyAPP): cliente do back-end, cenas e cache.
    pub money: Money,
    /// telegram_id → instante em que a entrada deixa de valer.
    linked: Mutex<HashMap<String, Instant>>,
    wizards: Mutex<HashMap<i64, Wizard>>,
    /// chat → módulo cujo teclado está aberto (o menu principal volta quando some).
    submenus: Mutex<HashMap<i64, &'static str>>,
    /// Um update por vez em cada chat (como a sessão do Telegraf).
    locks: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
}

fn travar<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl App {
    pub fn new(cfg: Config, bot: Bot, db: Db, http: reqwest::Client, pusher: Pusher) -> Self {
        let money = Money::new(&cfg, http.clone());
        Self {
            cfg,
            bot,
            db,
            http,
            pusher,
            money,
            linked: Mutex::new(HashMap::new()),
            wizards: Mutex::new(HashMap::new()),
            submenus: Mutex::new(HashMap::new()),
            locks: Mutex::new(HashMap::new()),
        }
    }

    pub fn no_moabinhoia(&self) -> bool {
        self.cfg.gateway_secret.is_some()
    }

    // ── vínculo (cache) ────────────────────────────────────────────────────

    pub fn marcar_vinculado(&self, telegram_id: &str) {
        travar(&self.linked).insert(telegram_id.to_string(), Instant::now() + TTL_VINCULO);
    }

    pub fn vinculo_em_cache(&self, telegram_id: &str) -> bool {
        let mut mapa = travar(&self.linked);
        match mapa.get(telegram_id) {
            Some(expira) if *expira > Instant::now() => true,
            Some(_) => {
                mapa.remove(telegram_id);
                false
            }
            None => false,
        }
    }

    /// Dono das linhas: o `loginhub_id` resolvido a partir do Telegram.
    pub async fn user_id(&self, telegram_id: i64) -> Result<Option<String>> {
        Ok(self
            .db
            .user_by_telegram(&telegram_id.to_string())
            .await?
            .map(|id| id.to_string()))
    }

    // ── wizards ────────────────────────────────────────────────────────────

    pub fn wizard(&self, chat: i64) -> Option<Wizard> {
        travar(&self.wizards).get(&chat).cloned()
    }

    pub fn set_wizard(&self, chat: i64, w: Wizard) {
        travar(&self.wizards).insert(chat, w);
    }

    pub fn leave_wizard(&self, chat: i64) {
        travar(&self.wizards).remove(&chat);
    }

    pub fn lock_do_chat(&self, chat: i64) -> Arc<tokio::sync::Mutex<()>> {
        travar(&self.locks).entry(chat).or_default().clone()
    }

    // ── teclados ───────────────────────────────────────────────────────────

    pub fn abrir_submenu(&self, chat: i64, modulo: &'static str) {
        travar(&self.submenus).insert(chat, modulo);
    }

    pub fn fechar_submenu(&self, chat: i64) {
        travar(&self.submenus).remove(&chat);
    }

    /// Teclado do chat privado (id do chat = id do Telegram): o do módulo aberto ou o principal,
    /// sempre só com o que a conta contratou.
    pub async fn menu_do_chat(&self, chat: ChatId) -> KeyboardMarkup {
        let modulos = self.db.modulos_por_telegram(&chat.0.to_string()).await.unwrap_or_default();
        let aberto = travar(&self.submenus).get(&chat.0).copied();
        if let Some(m) = aberto
            && crate::plano::tem(&modulos, m)
            && let Some(teclado) = crate::plano::menu_do_modulo(m)
        {
            return teclado;
        }
        crate::plano::menu_principal(&modulos, self.no_moabinhoia().then_some(BOTAO_CASA))
    }

    // ── envio ──────────────────────────────────────────────────────────────

    pub async fn plain(&self, chat: ChatId, texto: &str) -> Result<Message> {
        Ok(self.bot.send_message(chat, texto).await?)
    }

    pub async fn plain_menu(&self, chat: ChatId, texto: &str) -> Result<Message> {
        Ok(self.bot.send_message(chat, texto).reply_markup(self.menu_do_chat(chat).await).await?)
    }

    pub async fn html(&self, chat: ChatId, texto: &str) -> Result<Message> {
        Ok(self.bot.send_message(chat, texto).parse_mode(ParseMode::Html).await?)
    }

    pub async fn html_menu(&self, chat: ChatId, texto: &str) -> Result<Message> {
        Ok(self
            .bot
            .send_message(chat, texto)
            .parse_mode(ParseMode::Html)
            .reply_markup(self.menu_do_chat(chat).await)
            .await?)
    }

    pub async fn html_inline(&self, chat: ChatId, texto: &str, teclado: InlineKeyboardMarkup) -> Result<Message> {
        Ok(self
            .bot
            .send_message(chat, texto)
            .parse_mode(ParseMode::Html)
            .reply_markup(teclado)
            .await?)
    }

    /// Envia em quantas mensagens forem necessárias (HTML). O teclado vai só na
    /// última — repetir o menu em cada fatia empilharia botões duplicados.
    pub async fn longo(&self, chat: ChatId, texto: &str, teclado: Option<ReplyMarkup>) -> Result<()> {
        let partes = partes_para_envio(texto);
        let total = partes.len();
        for (i, parte) in partes.into_iter().enumerate() {
            let req = self.bot.send_message(chat, parte).parse_mode(ParseMode::Html);
            match (&teclado, i + 1 == total) {
                (Some(t), true) => req.reply_markup(t.clone()).await?,
                _ => req.await?,
            };
        }
        Ok(())
    }

    /// Texto simples com teclado inline (avisos de entrada inválida).
    pub async fn bot_texto_inline(&self, chat: ChatId, texto: &str, teclado: InlineKeyboardMarkup) -> Result<()> {
        self.bot.send_message(chat, texto).reply_markup(teclado).await?;
        Ok(())
    }

    pub async fn editar_html(&self, chat: ChatId, id: MessageId, texto: &str) -> Result<()> {
        self.bot
            .edit_message_text(chat, id, texto)
            .parse_mode(ParseMode::Html)
            .await?;
        Ok(())
    }

    pub async fn editar_html_inline(
        &self,
        chat: ChatId,
        id: MessageId,
        texto: &str,
        teclado: InlineKeyboardMarkup,
    ) -> Result<()> {
        self.bot
            .edit_message_text(chat, id, texto)
            .parse_mode(ParseMode::Html)
            .reply_markup(teclado)
            .await?;
        Ok(())
    }

    pub async fn editar_plain(&self, chat: ChatId, id: MessageId, texto: &str) -> Result<()> {
        self.bot.edit_message_text(chat, id, texto).await?;
        Ok(())
    }
}

/// Teclado inline de uma linha por botão.
pub fn inline(linhas: Vec<Vec<(&str, String)>>) -> InlineKeyboardMarkup {
    InlineKeyboardMarkup::new(linhas.into_iter().map(|l| {
        l.into_iter()
            .map(|(txt, data)| InlineKeyboardButton::callback(txt, data))
            .collect::<Vec<_>>()
    }))
}

pub fn so_cancelar() -> InlineKeyboardMarkup {
    inline(vec![vec![("❌ Cancelar", "cancel".into())]])
}
