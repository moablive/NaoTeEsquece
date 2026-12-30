//! Extração de tarefas e reuniões a partir da transcrição, via OmniRoute
//! (API compatível com OpenAI). Equivale a `vendor/ai/ollama.ts`.
//!
//! A IA NÃO calcula data: ela classifica o que ouviu e `tempo::resolver_quando`
//! faz a conta do calendário, em código.

use anyhow::{Context, Result, bail};
use chrono::Duration;
use serde_json::{Value, json};

use crate::config::Config;
use crate::db::Group;
use crate::tempo::{self, QuandoBruto};

#[derive(Debug, Clone)]
pub struct TarefaExtraida {
    pub description: String,
    pub group_name: Option<String>,
    /// Hora de parede, "2026-09-17 15:00:00".
    pub scheduled_at: Option<String>,
    /// Reunião/compromisso com hora marcada: entra no calendário com duração.
    pub reuniao: bool,
    /// Duração em minutos quando é reunião (padrão 60).
    pub duracao_minutos: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct ReuniaoExtraida {
    pub titulo: String,
    pub group_name: Option<String>,
    /// Hora de parede, "2026-09-17 15:00:00". None = a IA não achou data.
    pub inicio: Option<String>,
    pub duracao_minutos: i64,
}

/// O OmniRoute às vezes cerca o JSON com ```json … ```; tira a cerca.
pub fn limpar_cerca(conteudo: &str) -> String {
    let t = conteudo.trim();
    let t = match t.strip_prefix("```") {
        Some(resto) => {
            let resto = match resto.get(..4) {
                Some(l) if l.eq_ignore_ascii_case("json") => resto.get(4..).unwrap_or(resto),
                _ => resto,
            };
            resto.trim_start()
        }
        None => t,
    };
    t.strip_suffix("```").unwrap_or(t).trim_end().to_string()
}

async fn gerar_json(http: &reqwest::Client, cfg: &Config, prompt: &str) -> Result<Value> {
    let url = format!("{}/chat/completions", cfg.omniroute_url.trim_end_matches('/'));
    let resp = http
        .post(url)
        .bearer_auth(&cfg.omniroute_key)
        .json(&json!({
            "model": cfg.omniroute_model,
            "messages": [{ "role": "user", "content": prompt }],
            "stream": false,
            "response_format": { "type": "json_object" },
        }))
        .send()
        .await
        .context("chamando o OmniRoute")?;

    if !resp.status().is_success() {
        bail!("OmniRoute API error: {}", resp.status());
    }
    let data: Value = resp.json().await.context("resposta do OmniRoute")?;
    let conteudo = data["choices"][0]["message"]["content"].as_str().unwrap_or("");
    serde_json::from_str(&limpar_cerca(conteudo)).context("JSON da IA inválido")
}

fn nomes(grupos: &[Group]) -> String {
    grupos.iter().map(|g| g.name.as_str()).collect::<Vec<_>>().join(", ")
}

fn texto_ou_none(v: &Value, chave: &str) -> Option<String> {
    v.get(chave)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

pub async fn extrair_tarefa(
    http: &reqwest::Client,
    cfg: &Config,
    transcricao: &str,
    grupos: &[Group],
) -> Result<TarefaExtraida> {
    let prompt = format!(
        r#"
Você é um assistente de extração de tarefas que gera respostas EXCLUSIVAMENTE em JSON, sem texto adicional.
Dada a transcrição de áudio do usuário, você deve identificar:
1. A descrição da tarefa (clara e direta).
2. O nome da lista em que a tarefa deve ser salva, baseando-se nestas opções disponíveis: [{grupos}]. Se não se encaixar perfeitamente, retorne null.
3. A data e hora para a tarefa, no formato YYYY-MM-DDTHH:mm:ss, SEM fuso horário (nada de "Z" no fim). Se não for mencionada uma data clara, retorne null.
4. "isMeeting": true se for reunião, encontro, consulta, call, visita ou compromisso com outra pessoa em hora marcada; false para tarefa comum (comprar, pagar, fazer algo).
5. "durationMinutes": duração em minutos se for reunião (use a hora de término quando dita; sem informação, 60). Para tarefa comum, null.
6. Para reunião, a descrição começa por "Reunião" quando fizer sentido (ex.: "Reunião com o contador").

AGORA é {agora} no fuso do usuário (São Paulo).
Use esta referência para resolver "hoje", "amanhã", "depois de amanhã" e dias da semana.
"Sexta-feira" sem mais qualificação é a PRÓXIMA sexta-feira ainda por vir — nunca uma data passada.

Exemplo de saída esperada:
{{
  "description": "Comprar pão",
  "groupName": "Compras",
  "scheduledAt": "2026-09-17T10:00:00",
  "isMeeting": false,
  "durationMinutes": null
}}

Transcrição do usuário: "{transcricao}"
"#,
        grupos = nomes(grupos),
        agora = tempo::descricao_agora(tempo::agora_local()),
    );

    let r = gerar_json(http, cfg, &prompt).await.map_err(|e| {
        tracing::error!("Erro ao conectar à IA: {e:#}");
        anyhow::anyhow!("Falha na IA")
    })?;

    // A IA insiste em carimbar "Z" às vezes; o fuso é descartado, não convertido.
    let quando = texto_ou_none(&r, "scheduledAt")
        .and_then(|s| tempo::para_hora_de_parede(&s))
        .map(tempo::carimbo_nu);

    Ok(TarefaExtraida {
        description: texto_ou_none(&r, "description").unwrap_or_else(|| "Tarefa sem nome".into()),
        group_name: texto_ou_none(&r, "groupName"),
        reuniao: r.get("isMeeting").and_then(serde_json::Value::as_bool).unwrap_or(false) && quando.is_some(),
        duracao_minutos: r
            .get("durationMinutes")
            .and_then(serde_json::Value::as_f64)
            .map(|d| d.round() as i64)
            .filter(|d| (5..=24 * 60).contains(d)),
        scheduled_at: quando,
    })
}

/// "HH:mm" → minutos desde 00:00 (aceita `h:m` solto, como o `Number()` do JS).
fn minutos(s: &str) -> Option<i64> {
    let mut p = s.trim().split(':');
    let h: i64 = p.next()?.trim().parse().ok()?;
    let m: i64 = p.next().map_or(Some(0), |m| m.trim().parse().ok())?;
    Some(h * 60 + m)
}

/// Duração em minutos: a hora de fim, quando existe, vale mais que a conta da IA.
pub fn calcular_duracao(duracao_ia: Option<f64>, hora_inicio: Option<&str>, hora_fim: Option<&str>) -> i64 {
    let mut duracao = duracao_ia.unwrap_or(f64::NAN);
    if let (Some(fim), Some(ini)) = (hora_fim, hora_inicio)
        && let (Some(i), Some(f)) = (minutos(ini), minutos(fim)) {
            let mut diff = f - i;
            if diff <= 0 {
                diff += 24 * 60; // atravessou a meia-noite
            }
            duracao = diff as f64;
        }
    if !duracao.is_finite() || duracao <= 0.0 || duracao > 24.0 * 60.0 {
        duracao = 60.0;
    }
    duracao.round() as i64
}

pub async fn extrair_reuniao(
    http: &reqwest::Client,
    cfg: &Config,
    transcricao: &str,
    grupos: &[Group],
) -> Result<ReuniaoExtraida> {
    let prompt = format!(
        r#"
Você extrai COMPROMISSOS de uma transcrição de áudio e responde EXCLUSIVAMENTE em JSON, sem texto adicional.
NÃO calcule datas. Apenas classifique o que foi dito. Hoje é {agora}.

Campos:
1. "titulo": o compromisso em poucas palavras, começando por "Reunião" quando fizer sentido.
2. "groupName": uma destas listas [{grupos}], ou null se nenhuma servir bem.
3. "quando": objeto com
   - "tipo": um de "hoje", "amanha", "depois_de_amanha", "dia_da_semana", "data".
   - "diaDaSemana": quando tipo for "dia_da_semana", o dia dito ("segunda", "terca", "quarta", "quinta", "sexta", "sabado", "domingo"). Senão null.
   - "data": quando tipo for "data", no formato YYYY-MM-DD. Senão null.
   - "hora": hora de início "HH:mm" em 24h. null se o áudio não disser.
   - "semanaQueVem": true se a pessoa disse "que vem", "da semana que vem" ou "próxima". Senão false.
4. "horaFim": hora de término "HH:mm" se o áudio disser até quando. Senão null.
5. "duracaoMinutos": duração em minutos se dita explicitamente ("uma hora e meia" = 90). Senão null.

Horários: "meio-dia" é 12:00, "meia-noite" é 00:00, "3 da tarde" é 15:00, "8 da manhã" é 08:00.

Exemplo — "reunião com o contador sexta que vem às 3 da tarde, uma hora":
{{
  "titulo": "Reunião com o contador",
  "groupName": "Agenda",
  "quando": {{ "tipo": "dia_da_semana", "diaDaSemana": "sexta", "data": null, "hora": "15:00", "semanaQueVem": true }},
  "horaFim": null,
  "duracaoMinutos": 60
}}

Transcrição do usuário: "{transcricao}"
"#,
        grupos = nomes(grupos),
        agora = tempo::descricao_agora(tempo::agora_local()),
    );

    let r = gerar_json(http, cfg, &prompt).await.map_err(|e| {
        tracing::error!("Erro ao extrair reunião na IA: {e:#}");
        anyhow::anyhow!("Falha na IA")
    })?;

    let bruto = QuandoBruto::from_json(r.get("quando").unwrap_or(&Value::Null));
    let inicio = bruto
        .hora
        .as_ref()
        .and_then(|_| tempo::resolver_quando(&bruto, tempo::agora_local()))
        .map(tempo::carimbo_nu);

    let duracao = calcular_duracao(
        r.get("duracaoMinutos").and_then(Value::as_f64),
        bruto.hora.as_deref(),
        texto_ou_none(&r, "horaFim").as_deref(),
    );

    Ok(ReuniaoExtraida {
        titulo: texto_ou_none(&r, "titulo")
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Reunião".into()),
        group_name: texto_ou_none(&r, "groupName"),
        inicio,
        duracao_minutos: duracao,
    })
}

/// `inicio` + duração, para exibir o fim do compromisso.
pub fn fim_do_compromisso(inicio: chrono::NaiveDateTime, duracao_minutos: i64) -> chrono::NaiveDateTime {
    inicio + Duration::minutes(duracao_minutos)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tira_cerca_de_codigo() {
        assert_eq!(limpar_cerca("```json\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(limpar_cerca("```\n{\"a\":1}\n```"), "{\"a\":1}");
        assert_eq!(limpar_cerca("  {\"a\":1}  "), "{\"a\":1}");
    }

    #[test]
    fn duracao_prefere_hora_de_fim() {
        assert_eq!(calcular_duracao(Some(30.0), Some("09:00"), Some("12:00")), 180);
        assert_eq!(calcular_duracao(Some(90.0), Some("15:00"), None), 90);
        assert_eq!(calcular_duracao(None, None, None), 60);
        assert_eq!(calcular_duracao(Some(5000.0), None, None), 60);
        // atravessou a meia-noite
        assert_eq!(calcular_duracao(None, Some("23:00"), Some("01:00")), 120);
    }
}
