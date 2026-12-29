//! Leitura de comprovante pela API do Gemini (nuvem), no lugar do Ollama na GPU do servidor.
//!
//! Fluxo: PDF com texto digital → o texto é extraído aqui e só ele vai ao modelo; imagem ou PDF
//! escaneado → o arquivo vai ao modelo principal (Flash-Lite) com schema JSON fixo. A resposta é
//! validada em código (valor, data, CPF/CNPJ completo, ID E2E do PIX); se falhar, repete uma vez
//! com o modelo de reserva (Flash). Se ainda falhar, devolve erro e o usuário preenche à mão.
//!
//! LGPD: comprovante tem CPF/CNPJ e nome. Use chave de projeto com faturamento ligado (a camada
//! gratuita do AI Studio pode usar o conteúdo para melhorar produtos). Nada do conteúdo vai para o log.
use axum::http::StatusCode;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Utc};
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock as Lazy;
use std::time::Duration as Espera;

use crate::money::error::{AppError, AppResult};

const URL_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const ESPERA_MAX: Espera = Espera::from_secs(90);
/// Abaixo disso o PDF é tratado como escaneado (sem camada de texto útil).
const TEXTO_MIN: usize = 40;
/// Texto de PDF enviado ao modelo: comprovante de app cabe com folga.
const TEXTO_MAX: usize = 20_000;

static E2E_PIX: Lazy<Regex> = Lazy::new(|| Regex::new(r"^E[0-9A-Za-z]{31}$").expect("regex fixa"));

/// Arquivo do comprovante que vai ao modelo.
pub enum Entrada {
    /// Imagem (base64 puro, sem `data:`).
    Imagem { mime: String, base64: String },
    /// PDF com texto digital já extraído.
    Texto(String),
    /// PDF sem texto (escaneado): o próprio PDF vai ao modelo.
    Pdf { base64: String },
}

pub struct Modelos<'a> {
    pub chave: &'a str,
    pub principal: &'a str,
    pub reserva: &'a str,
}

/// Lê o comprovante. `prompt_base` é o mesmo texto do fluxo local (contas, categorias, data de hoje).
pub async fn ler(
    http: &reqwest::Client,
    modelos: &Modelos<'_>,
    prompt_base: &str,
    entrada: &Entrada,
) -> AppResult<Value> {
    let prompt = montar_prompt(prompt_base, entrada);
    for (tentativa, modelo) in [modelos.principal, modelos.reserva].into_iter().enumerate() {
        if tentativa == 1 && modelos.reserva == modelos.principal {
            break;
        }
        match chamar(http, modelos.chave, modelo, &prompt, entrada).await {
            Ok(v) => match validar(&v) {
                Ok(()) => return Ok(v),
                Err(motivo) => {
                    tracing::warn!(modelo, motivo, "leitura do comprovante reprovada na validação")
                }
            },
            Err(e) => tracing::warn!(modelo, erro = %e, "chamada ao Gemini falhou"),
        }
    }
    Err(AppError::code(
        StatusCode::UNPROCESSABLE_ENTITY,
        "receipt_unreadable",
    ))
}

/// Texto digital do PDF, ou `None` se for escaneado/ilegível. Roda fora do runtime (parser síncrono).
pub async fn texto_do_pdf(bytes: Vec<u8>) -> Option<String> {
    let lido = tokio::task::spawn_blocking(move || {
        std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(&bytes).ok())
            .ok()
            .flatten()
    })
    .await
    .ok()
    .flatten()?;
    let limpo = lido.split_whitespace().collect::<Vec<_>>().join(" ");
    (limpo.chars().count() >= TEXTO_MIN).then(|| limpo.chars().take(TEXTO_MAX).collect())
}

fn montar_prompt(base: &str, entrada: &Entrada) -> String {
    let origem = match entrada {
        Entrada::Texto(t) => format!(
            "O comprovante veio como TEXTO extraído de um PDF (não há imagem). Texto:\n\"\"\"\n{t}\n\"\"\"\n"
        ),
        _ => String::new(),
    };
    format!(
        "{origem}{base}
Além dos campos acima, preencha quando existirem no comprovante:
- \"favorecido\": nome de quem recebeu (ou de quem pagou, se for recebimento).
- \"documento\": CPF ou CNPJ só com dígitos, SOMENTE se aparecer completo; se vier mascarado (***.123.456-**), use null.
- \"idTransacao\": o ID da transação PIX (ID E2E, 32 caracteres começando com E); null se não houver.
Use null no que não estiver visível. Nunca invente."
    )
}

fn schema() -> Value {
    let texto = json!({ "type": "STRING", "nullable": true });
    json!({
        "type": "OBJECT",
        "properties": {
            "description": { "type": "STRING" },
            "amount": { "type": "NUMBER" },
            "type": { "type": "STRING", "enum": ["expense", "income"] },
            "categoryName": texto,
            "accountName": texto,
            "occurredAt": { "type": "STRING" },
            "favorecido": texto,
            "documento": texto,
            "idTransacao": texto
        },
        "required": ["description", "amount", "type", "occurredAt"]
    })
}

async fn chamar(
    http: &reqwest::Client,
    chave: &str,
    modelo: &str,
    prompt: &str,
    entrada: &Entrada,
) -> Result<Value, String> {
    let mut partes = vec![json!({ "text": prompt })];
    match entrada {
        Entrada::Imagem { mime, base64 } => {
            partes.push(json!({ "inline_data": { "mime_type": mime, "data": base64 } }))
        }
        Entrada::Pdf { base64 } => {
            partes.push(json!({ "inline_data": { "mime_type": "application/pdf", "data": base64 } }))
        }
        Entrada::Texto(_) => {}
    }
    let corpo = json!({
        "contents": [{ "role": "user", "parts": partes }],
        "generationConfig": {
            "temperature": 0.1,
            "responseMimeType": "application/json",
            "responseSchema": schema()
        }
    });
    let r = http
        .post(format!("{URL_BASE}/{modelo}:generateContent"))
        .header("x-goog-api-key", chave)
        .timeout(ESPERA_MAX)
        .json(&corpo)
        .send()
        .await
        .map_err(|e| format!("rede: {}", e.without_url()))?;
    if !r.status().is_success() {
        return Err(format!("Gemini respondeu {}", r.status()));
    }
    let dados: Value = r.json().await.map_err(|e| format!("resposta ilegível: {e}"))?;
    let texto = dados
        .pointer("/candidates/0/content/parts/0/text")
        .and_then(Value::as_str)
        .ok_or("Gemini sem conteúdo (bloqueio ou resposta vazia)")?;
    serde_json::from_str(texto).map_err(|e| format!("JSON inválido: {e}"))
}

/// Confere o que dá para conferir sem o modelo. `Err` leva a repetir com o modelo de reserva.
pub fn validar(v: &Value) -> Result<(), &'static str> {
    let valor = v.get("amount").and_then(Value::as_f64).ok_or("valor ausente")?;
    if !valor.is_finite() || valor <= 0.0 || valor > 100_000_000.0 {
        return Err("valor fora do intervalo");
    }
    if !matches!(v.get("type").and_then(Value::as_str), Some("expense" | "income")) {
        return Err("tipo inválido");
    }
    let quando = v.get("occurredAt").and_then(Value::as_str).ok_or("data ausente")?;
    data_valida(quando)?;
    if let Some(id) = texto_preenchido(v, "idTransacao") {
        if !E2E_PIX.is_match(id) {
            return Err("ID E2E do PIX inválido");
        }
    }
    if let Some(doc) = texto_preenchido(v, "documento") {
        let digitos: String = doc.chars().filter(char::is_ascii_digit).collect();
        let ok = match digitos.len() {
            11 => cpf_valido(&digitos),
            14 => cnpj_valido(&digitos),
            _ => false,
        };
        if !ok {
            return Err("CPF/CNPJ inválido");
        }
    }
    Ok(())
}

fn texto_preenchido<'a>(v: &'a Value, campo: &str) -> Option<&'a str> {
    v.get(campo)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Data real do calendário, não mais de 1 dia no futuro (fuso -3) nem de 10 anos no passado.
fn data_valida(s: &str) -> Result<(), &'static str> {
    let dia = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S")
        .map(|d| d.date())
        .or_else(|_| NaiveDate::parse_from_str(s.get(..10).unwrap_or(""), "%Y-%m-%d"))
        .map_err(|_| "data inválida")?;
    let hoje = (Utc::now() - Duration::hours(3)).date_naive();
    if dia > hoje + Duration::days(1) {
        return Err("data no futuro");
    }
    if dia.year() < hoje.year() - 10 {
        return Err("data muito antiga");
    }
    Ok(())
}

fn cpf_valido(d: &str) -> bool {
    let n: Vec<u32> = d.chars().filter_map(|c| c.to_digit(10)).collect();
    if n.len() != 11 || n.iter().all(|&x| x == n[0]) {
        return false;
    }
    let dv = |ate: usize| {
        let soma: u32 = n[..ate].iter().enumerate().map(|(i, &x)| x * (ate as u32 + 1 - i as u32)).sum();
        let r = (soma * 10) % 11;
        if r == 10 { 0 } else { r }
    };
    dv(9) == n[9] && dv(10) == n[10]
}

fn cnpj_valido(d: &str) -> bool {
    let n: Vec<u32> = d.chars().filter_map(|c| c.to_digit(10)).collect();
    if n.len() != 14 || n.iter().all(|&x| x == n[0]) {
        return false;
    }
    let dv = |ate: usize| {
        let pesos: &[u32] = if ate == 12 {
            &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
        } else {
            &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]
        };
        let soma: u32 = n[..ate].iter().zip(pesos).map(|(x, p)| x * p).sum();
        let r = soma % 11;
        if r < 2 { 0 } else { 11 - r }
    };
    dv(12) == n[12] && dv(13) == n[13]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bom() -> Value {
        let hoje = (Utc::now() - Duration::hours(3)).format("%Y-%m-%dT12:00:00").to_string();
        json!({ "description": "Mercado", "amount": 45.8, "type": "expense", "occurredAt": hoje })
    }

    #[test]
    fn aceita_leitura_basica() {
        assert!(validar(&bom()).is_ok());
    }

    #[test]
    fn rejeita_valor_zero_negativo_ou_ausente() {
        for v in [json!(0), json!(-3.5), json!("12,50"), Value::Null] {
            let mut x = bom();
            x["amount"] = v;
            assert!(validar(&x).is_err());
        }
    }

    #[test]
    fn rejeita_data_impossivel_futura_ou_antiga() {
        for d in ["2026-02-30T10:00:00", "2099-01-01T10:00:00", "2001-01-01T10:00:00", "ontem"] {
            let mut x = bom();
            x["occurredAt"] = json!(d);
            assert!(validar(&x).is_err(), "{d}");
        }
    }

    #[test]
    fn confere_id_e2e_do_pix() {
        let mut x = bom();
        x["idTransacao"] = json!("E18236120202612291432s0ac5b3f6d1");
        assert!(validar(&x).is_ok());
        x["idTransacao"] = json!("ABC123");
        assert!(validar(&x).is_err());
        x["idTransacao"] = Value::Null;
        assert!(validar(&x).is_ok());
    }

    #[test]
    fn confere_digitos_de_cpf_e_cnpj() {
        assert!(cpf_valido("52998224725"));
        assert!(!cpf_valido("52998224726"));
        assert!(!cpf_valido("11111111111"));
        assert!(cnpj_valido("11222333000181"));
        assert!(!cnpj_valido("11222333000182"));
        let mut x = bom();
        x["documento"] = json!("529.982.247-25");
        assert!(validar(&x).is_ok());
        x["documento"] = json!("529.982.247-26");
        assert!(validar(&x).is_err());
    }

    #[test]
    fn schema_exige_so_o_que_o_formulario_usa() {
        let s = schema();
        let req: Vec<_> = s["required"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert_eq!(req, ["description", "amount", "type", "occurredAt"]);
    }
}
