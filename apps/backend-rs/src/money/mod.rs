//! Módulo financeiro (ex-MoneyAPP) fundido no TodoAPP. Veja `docs/money-fusao.md` na raiz do projeto.
//!
//! - rotas do usuário em `/api/money/*` (sessão do LoginHUB app 4, como o resto do TodoAPP);
//! - rotas públicas (link compartilhado, cadastro de cliente) em `/api/money/public/*`;
//! - rotas do bot do Telegram em `/api/bot/money/*` (chave de serviço);
//! - tabelas `money_*` no banco do TodoAPP (migrações 0010 em diante).

pub mod auth;
pub mod comprovante_ia;
pub mod config;
pub mod error;
pub mod routes;
pub mod services;
pub mod util;
pub mod validate;
