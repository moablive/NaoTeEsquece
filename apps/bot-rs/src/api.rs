//! Única chamada HTTP ao backend: troca o passe do deep link pelo vínculo
//! `telegram_id → loginhub_id`. A regra do passe (hash, validade, uso único)
//! mora no backend, que é o dono do schema.

use anyhow::{Result, anyhow};
use serde::Deserialize;
use serde_json::json;

use crate::config::Config;

#[derive(Deserialize)]
struct Vinculo {
    #[serde(rename = "loginhubId")]
    loginhub_id: i64,
}

#[derive(Deserialize)]
struct CorpoErro {
    message: Option<String>,
}

pub async fn consumir_passe_de_vinculo(
    http: &reqwest::Client,
    cfg: &Config,
    token: &str,
    telegram_id: &str,
) -> Result<i64> {
    let resp = http
        .post(format!("{}/bot/consume-link-token", cfg.backend_api_url.trim_end_matches('/')))
        .header("x-api-key", &cfg.bot_service_key)
        .json(&json!({ "token": token, "telegramId": telegram_id }))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let msg = resp.json::<CorpoErro>().await.ok().and_then(|c| c.message);
        return Err(anyhow!(msg.unwrap_or_else(|| format!("HTTP {status}"))));
    }
    Ok(resp.json::<Vinculo>().await?.loginhub_id)
}

/// Aprova (`approve`) ou ignora (`dismiss`) uma proposta de tarefa de e-mail pelo
/// backend, em nome do dono deste Telegram. Devolve o título da tarefa criada
/// (só na aprovação). O `id` já vem validado por `mail::ler_callback`.
pub async fn decidir_proposta_de_email(
    http: &reqwest::Client,
    cfg: &Config,
    telegram_id: &str,
    id: &str,
    rota: &str,
) -> Result<Option<String>> {
    // O telegram_id é numérico (id do usuário); nada de texto livre na URL.
    if telegram_id.is_empty() || !telegram_id.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Err(anyhow!("telegram_id inválido"));
    }
    let resp = http
        .post(format!(
            "{}/bot/mail/suggestions/{id}/{rota}?telegramId={telegram_id}",
            cfg.backend_api_url.trim_end_matches('/')
        ))
        .header("x-api-key", &cfg.bot_service_key)
        .json(&json!({}))
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let msg = resp.json::<CorpoErro>().await.ok().and_then(|c| c.message);
        return Err(anyhow!(msg.unwrap_or_else(|| format!("HTTP {status}"))));
    }
    let corpo: serde_json::Value = resp.json().await.unwrap_or_default();
    Ok(corpo["task"]["description"].as_str().map(str::to_string))
}

/// Resultado de um clique: o valor para a confirmação, a conta em que o lançamento caiu (quando
/// o backend casou sozinho) e as contas do dono, para oferecer a escolha quando não casou.
#[derive(Debug, Default)]
pub struct DecisaoDinheiro {
    pub valor: Option<String>,
    /// `true` quando o lançamento ficou sem conta (aí vale perguntar ao dono).
    pub sem_conta: bool,
    /// Nome da conta casada automaticamente (quando houve).
    pub conta: Option<String>,
    pub contas: Vec<crate::mail_money::ContaEscolha>,
}

/// Lança (pago ou pendente) ou ignora uma proposta de movimentação financeira vinda de e-mail,
/// pelo backend, em nome do dono deste Telegram. Devolve o valor lançado, para a confirmação no
/// chat. O `id` já vem validado por `mail_money::ler_callback`.
pub async fn decidir_proposta_de_dinheiro(
    http: &reqwest::Client,
    cfg: &Config,
    telegram_id: &str,
    id: &str,
    acao: crate::mail_money::Acao,
) -> Result<DecisaoDinheiro> {
    // O telegram_id é numérico (id do usuário); nada de texto livre na URL.
    if telegram_id.is_empty() || !telegram_id.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Err(anyhow!("telegram_id inválido"));
    }
    let corpo = match acao.status() {
        Some(s) => json!({ "status": s }),
        None => json!({}),
    };
    let resp = http
        .post(format!(
            "{}/bot/mail/money-suggestions/{id}/{}?telegramId={telegram_id}",
            cfg.backend_api_url.trim_end_matches('/'),
            acao.rota()
        ))
        .header("x-api-key", &cfg.bot_service_key)
        .json(&corpo)
        .send()
        .await?;

    if !resp.status().is_success() {
        let status = resp.status();
        let msg = resp.json::<CorpoErro>().await.ok().and_then(|c| c.message);
        return Err(anyhow!(msg.unwrap_or_else(|| format!("HTTP {status}"))));
    }
    let corpo: serde_json::Value = resp.json().await.unwrap_or_default();
    // `amount` vem como texto numérico ("-45.80"); mostramos em reais.
    let valor = corpo["transaction"]["amount"]
        .as_str()
        .and_then(|a| a.trim_start_matches('-').parse::<f64>().ok())
        .map(|v| crate::mail_money::brl_centavos((v * 100.0).round() as i64));
    let conta_id = corpo["transaction"]["accountId"].as_str().map(str::to_string);
    let contas: Vec<crate::mail_money::ContaEscolha> = corpo["accounts"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    Some(crate::mail_money::ContaEscolha {
                        id: c.get("id")?.as_str()?.to_string(),
                        nome: c.get("name")?.as_str()?.to_string(),
                        tipo: c.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let conta = conta_id.as_deref().and_then(|cid| {
        contas
            .iter()
            .find(|c| c.id == cid)
            .map(|c| format!("{} {}", c.icone(), c.nome))
    });
    Ok(DecisaoDinheiro {
        valor,
        sem_conta: conta_id.is_none(),
        conta,
        contas,
    })
}

/// Vincula a conta escolhida nos botões ao lançamento que nasceu da proposta. Devolve o nome da
/// conta, como o backend confirmou. Tanto a proposta quanto a conta são conferidas lá.
pub async fn escolher_conta_da_proposta(
    http: &reqwest::Client,
    cfg: &Config,
    telegram_id: &str,
    id: &str,
    conta_id: &str,
) -> Result<String> {
    if telegram_id.is_empty() || !telegram_id.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Err(anyhow!("telegram_id inválido"));
    }
    let resp = http
        .post(format!(
            "{}/bot/mail/money-suggestions/{id}/account?telegramId={telegram_id}",
            cfg.backend_api_url.trim_end_matches('/')
        ))
        .header("x-api-key", &cfg.bot_service_key)
        .json(&json!({ "accountId": conta_id }))
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let msg = resp.json::<CorpoErro>().await.ok().and_then(|c| c.message);
        return Err(anyhow!(msg.unwrap_or_else(|| format!("HTTP {status}"))));
    }
    let corpo: serde_json::Value = resp.json().await.unwrap_or_default();
    Ok(corpo["accountName"].as_str().unwrap_or("").to_string())
}
