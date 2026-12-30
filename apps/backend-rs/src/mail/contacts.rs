//! Contatos do e-mail: ninguém cadastra, a lista sai de quem já trocou mensagem com as caixas da pessoa.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::PgPool;

/// `to_text` é guardado cortado neste tamanho: o último endereço de um campo cheio pode estar pela metade.
const TO_TEXT_MAX: usize = 500;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub name: Option<String>,
    pub email: String,
    /// Quantos e-mails a pessoa mandou para ele, e quantos chegaram dele.
    pub sent: i64,
    pub received: i64,
}

/// Remetente automático (noreply, mailer-daemon…): escrever para ele não chega a ninguém.
fn automatico(email: &str) -> bool {
    let local: String = email.split('@').next().unwrap_or("").chars().filter(|c| !matches!(c, '-' | '_' | '.')).collect();
    ["noreply", "donotreply", "naoresponda", "naoresponder"].iter().any(|p| local.contains(p))
        || ["mailerdaemon", "postmaster", "bounce", "bounces"].contains(&local.as_str())
        || local.starts_with("bounce+")
        || local.starts_with("bounces+")
}

fn enderecos(to_text: &str) -> Vec<String> {
    let mut partes: Vec<&str> = to_text.split(',').collect();
    if to_text.chars().count() >= TO_TEXT_MAX {
        partes.pop();
    }
    partes.into_iter().map(|p| p.trim().to_lowercase()).filter(|e| valido(e)).collect()
}

pub fn valido(e: &str) -> bool {
    let Some((local, dominio)) = e.split_once('@') else { return false };
    e.len() <= 254
        && !local.is_empty()
        && dominio.contains('.')
        && !dominio.starts_with('.')
        && !dominio.ends_with('.')
        && !e.chars().any(|c| c.is_whitespace() || c.is_control() || "<>,;:\"()[]\\".contains(c))
        && !dominio.contains('@')
}

/// `recebidos`: (nome, e-mail, quantidade). `enviados`: (campo "para", quantidade). Mais usados primeiro.
pub fn juntar(recebidos: Vec<(Option<String>, String, i64)>, enviados: Vec<(String, i64)>, minhas: &[String]) -> Vec<Contact> {
    let mut mapa: HashMap<String, Contact> = HashMap::new();
    let serve = |e: &str| valido(e) && !automatico(e) && !minhas.iter().any(|m| m.eq_ignore_ascii_case(e));
    for (nome, email, n) in recebidos {
        let email = email.to_lowercase();
        if !serve(&email) {
            continue;
        }
        let c = mapa.entry(email.clone()).or_insert(Contact { name: None, email, sent: 0, received: 0 });
        c.received += n;
        if c.name.is_none() {
            c.name = nome.map(|x| x.trim().to_string()).filter(|x| !x.is_empty() && !x.eq_ignore_ascii_case(&c.email));
        }
    }
    for (para, n) in enviados {
        for email in enderecos(&para) {
            if serve(&email) {
                mapa.entry(email.clone()).or_insert(Contact { name: None, email, sent: 0, received: 0 }).sent += n;
            }
        }
    }
    let mut out: Vec<Contact> = mapa.into_values().collect();
    out.sort_by(|a, b| b.sent.cmp(&a.sent).then(b.received.cmp(&a.received)).then_with(|| a.email.cmp(&b.email)));
    out
}

/// Newsletter, spam, lixeira e rascunho não viram contato; mensagem que a própria pessoa enviou conta para quem recebeu.
pub async fn listar(db: &PgPool, owner: &str) -> Result<Vec<Contact>, sqlx::Error> {
    let minhas: Vec<String> = sqlx::query_scalar("SELECT lower(email) FROM mail_accounts WHERE user_id = $1").bind(owner).fetch_all(db).await?;
    let recebidos: Vec<(Option<String>, String, i64)> = sqlx::query_as(
        "SELECT (array_agg(m.from_name ORDER BY m.received_at DESC) FILTER (WHERE m.from_name <> ''))[1], m.from_email, count(*)
           FROM mail_messages m LEFT JOIN mail_folders f ON f.account_id = m.account_id AND f.folder = m.folder
          WHERE m.user_id = $1 AND NOT m.is_bulk AND m.from_email <> ALL($2)
            AND COALESCE(f.role, 'other') NOT IN ('junk', 'trash', 'drafts')
          GROUP BY m.from_email",
    )
    .bind(owner)
    .bind(&minhas)
    .fetch_all(db)
    .await?;
    let enviados: Vec<(String, i64)> = sqlx::query_as(
        "SELECT m.to_text, count(*)
           FROM mail_messages m LEFT JOIN mail_folders f ON f.account_id = m.account_id AND f.folder = m.folder
          WHERE m.user_id = $1 AND m.from_email = ANY($2) AND m.to_text IS NOT NULL
            AND COALESCE(f.role, 'other') NOT IN ('junk', 'trash', 'drafts')
          GROUP BY m.to_text",
    )
    .bind(owner)
    .bind(&minhas)
    .fetch_all(db)
    .await?;
    Ok(juntar(recebidos, enviados, &minhas))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junta_por_endereco_e_ordena_por_uso() {
        let r = juntar(
            vec![(Some("Ana".into()), "Ana@x.com".into(), 3), (Some("bia@x.com".into()), "bia@x.com".into(), 9)],
            vec![("ana@x.com, caio@y.com".into(), 2), ("caio@y.com".into(), 1), ("eu@x.com".into(), 5)],
            &["eu@x.com".into()],
        );
        let c = |n: Option<&str>, e: &str, sent, received| Contact { name: n.map(Into::into), email: e.into(), sent, received };
        assert_eq!(r, vec![c(None, "caio@y.com", 3, 0), c(Some("Ana"), "ana@x.com", 2, 3), c(None, "bia@x.com", 0, 9)]);
    }

    #[test]
    fn ignora_automaticos_e_invalidos() {
        for e in ["no-reply@a.com", "conta_noreply@a.com", "nao-responda@a.com", "mailer-daemon@a.com", "bounces+12@a.com", "sem-arroba", "a@b", "a@@b.com", "a b@c.com"] {
            assert!(juntar(vec![(None, e.into(), 1)], vec![], &[]).is_empty(), "{e}");
        }
        assert_eq!(juntar(vec![(None, "bouncer@bar.com".into(), 1), (None, "reply@loja.com".into(), 1)], vec![], &[]).len(), 2);
    }

    #[test]
    fn campo_cortado_perde_o_ultimo_endereco() {
        let cheio = format!("ana@x.com, {}@y.co", "a".repeat(TO_TEXT_MAX));
        assert_eq!(enderecos(&cheio), vec!["ana@x.com".to_string()]);
    }
}
