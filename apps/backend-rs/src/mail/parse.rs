//! Leitura de uma mensagem RFC 5322/MIME já baixada: remetente, assunto, corpo em texto puro limpo.
//!
//! Tudo aqui é dado de terceiros e não confiável: nada de HTML, sem NUL (o Postgres recusa),
//! tamanhos limitados.

use chrono::{DateTime, NaiveDateTime};
use base64::Engine;
use mail_parser::{Message, MessageParser, MimeHeaders, PartType};

pub const MAX_BODY_CHARS: usize = 20_000;
/// Teto do HTML guardado para exibição (depois de limpo).
const MAX_HTML_CHARS: usize = 300_000;
const SNIPPET_CHARS: usize = 200;
/// Imagens embutidas (`cid:`) viram `data:` no HTML: teto por imagem e no total da mensagem.
const MAX_CID_IMG_BYTES: usize = 400_000;
const MAX_CID_TOTAL_BYTES: usize = 800_000;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedMail {
    pub message_id: Option<String>,
    pub from_name: Option<String>,
    pub from_email: String,
    pub to_text: Option<String>,
    pub subject: String,
    pub body_text: String,
    /// HTML limpo para exibir a mensagem como no original (vazio se não coube ou não há corpo).
    pub body_html: String,
    pub snippet: String,
    pub sent_at: Option<NaiveDateTime>,
    /// Lista, newsletter ou resposta automática (cabeçalhos List-*, Precedence, Auto-Submitted).
    pub is_bulk: bool,
    /// Onde cancelar a inscrição (cabeçalho List-Unsubscribe): https de preferência, senão mailto.
    pub unsubscribe_url: Option<String>,
}

/// `List-Unsubscribe: <mailto:x@y>, <https://z/sair>` → o melhor destino. Só http(s) e mailto: nada de `javascript:` etc.
pub fn escolher_unsubscribe(cabecalho: &str) -> Option<String> {
    let opcoes: Vec<&str> = cabecalho
        .split('<')
        .skip(1)
        .filter_map(|p| p.split('>').next())
        .map(str::trim)
        .filter(|u| u.len() <= 2000 && !u.chars().any(char::is_control))
        .collect();
    let com = |prefixo: &str| opcoes.iter().find(|u| u.to_ascii_lowercase().starts_with(prefixo));
    com("https://").or_else(|| com("http://")).or_else(|| com("mailto:")).map(|u| (*u).to_string())
}

fn clip(s: &str, max: usize) -> String {
    s.chars().filter(|c| *c != '\0').take(max).collect()
}

/// Colapsa espaços, tira controles e limita o tamanho.
fn one_line(s: &str, max: usize) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    clip(&joined, max)
}

/// Limpa o HTML de terceiros para exibição: sem scripts, formulários, quadros, objetos nem manipuladores de evento; só
/// http, https, mailto e tel nos links. Estilos (bloco e atributo) ficam para o layout parecer com o original — quem exibe
/// isola o resultado num quadro sem scripts e com CSP que bloqueia rede (imagens remotas só se o usuário pedir).
pub fn sanitize_html(raw: &str) -> String {
    let raw: String = raw.chars().filter(|c| *c != '\0').take(MAX_HTML_CHARS * 2).collect();
    let mut b = ammonia::Builder::default();
    b.add_tags(["style", "center", "font", "u", "s", "strike", "big", "small", "caption", "colgroup", "col", "thead", "tbody", "tfoot", "hr"])
        .rm_clean_content_tags(["style"])
        .add_clean_content_tags(["title"])
        .add_generic_attributes(["style", "class", "id", "align", "valign", "width", "height", "bgcolor", "color", "border", "cellpadding", "cellspacing", "colspan", "rowspan", "dir", "lang", "face", "size", "title"])
        .add_tag_attributes("img", ["src", "alt"])
        .url_schemes(["http", "https", "mailto", "tel"].into_iter().collect())
        .link_rel(Some("noopener noreferrer nofollow"));
    let clean = b.clean(&raw).to_string();
    if clean.chars().count() > MAX_HTML_CHARS {
        // Cortar no meio deixaria tags abertas: mensagens enormes caem na versão em texto.
        return String::new();
    }
    clean
}

/// Troca `cid:<id>` das imagens embutidas por um marcador https (que o `sanitize_html` aceita) e devolve, ao lado, o
/// `data:` de cada marcador. Só PNG, JPEG, GIF e WebP (nada de SVG) e com teto de tamanho; o resto fica sem imagem.
fn marcar_cids(html: &str, msg: &Message) -> (String, Vec<(String, String)>) {
    let mut out = html.to_string();
    let mut dados = Vec::new();
    let mut total = 0usize;
    for part in msg.attachments() {
        let Some(cid) = part.content_id().map(|c| c.trim().trim_matches(|ch| ch == '<' || ch == '>')) else { continue };
        let tipo = part.content_type().map(|t| format!("{}/{}", t.ctype(), t.subtype().unwrap_or("")).to_ascii_lowercase());
        let Some(tipo) = tipo.filter(|t| matches!(t.as_str(), "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp")) else { continue };
        let bytes = part.contents();
        if cid.is_empty() || bytes.is_empty() || bytes.len() > MAX_CID_IMG_BYTES || total + bytes.len() > MAX_CID_TOTAL_BYTES {
            continue;
        }
        let alvo = format!("cid:{cid}");
        if !out.contains(&alvo) {
            continue;
        }
        total += bytes.len();
        let marcador = format!("https://cid.invalid/{}", dados.len());
        out = out.replace(&alvo, &marcador);
        dados.push((marcador, format!("data:{tipo};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))));
    }
    (out, dados)
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Mensagem só de texto: mostra o texto inteiro (com citação e assinatura), em um bloco que preserva as quebras.
fn text_as_html(text: &str) -> String {
    let t: String = text.chars().filter(|c| *c == '\n' || *c == '\t' || !c.is_control()).take(MAX_HTML_CHARS / 2).collect();
    format!("<pre style=\"white-space:pre-wrap;word-wrap:break-word;font-family:inherit;margin:0\">{}</pre>", escape_html(&t))
}

/// Remove citação (`>`), assinatura (`-- `), linhas em excesso e controles. Limita o tamanho.
pub fn clean_body(raw: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut blank = 0;
    for line in raw.lines() {
        let l = line.trim_end();
        if l == "--" || l == "-- " || line.starts_with("-- ") && line.trim() == "--" {
            break;
        }
        if l.trim_start().starts_with('>') {
            continue;
        }
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push(l);
    }
    let text: String = out
        .join("\n")
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect();
    clip(text.trim(), MAX_BODY_CHARS)
}

pub fn parse(raw: &[u8]) -> Option<ParsedMail> {
    let msg = MessageParser::default().parse(raw)?;

    let (from_name, from_email) = msg
        .from()
        .and_then(|a| a.first())
        .map(|a| {
            (
                a.name().map(|n| one_line(n, 120)).filter(|n| !n.is_empty()),
                a.address().unwrap_or("").to_lowercase(),
            )
        })
        .unwrap_or((None, String::new()));

    let to_text = msg.to().map(|a| {
        a.iter()
            .filter_map(|x| x.address())
            .collect::<Vec<_>>()
            .join(", ")
    });

    let body = msg.body_text(0).map(|b| b.into_owned()).unwrap_or_default();
    let body_text = clean_body(&body);
    let has_html = msg.html_body.iter().any(|i| matches!(msg.parts.get(*i as usize).map(|p| &p.body), Some(PartType::Html(_))));
    let body_html = if has_html {
        msg.body_html(0)
            .map(|h| {
                let (marcado, dados) = marcar_cids(&h, &msg);
                dados.iter().fold(sanitize_html(&marcado), |html, (m, d)| html.replace(m.as_str(), d))
            })
            .unwrap_or_default()
    } else if body.trim().is_empty() {
        String::new()
    } else {
        text_as_html(&body)
    };

    let header = |name: &str| msg.header_raw(name).map(|v| v.trim().to_lowercase());
    let is_bulk = msg.header_raw("List-Unsubscribe").is_some()
        || msg.header_raw("List-Id").is_some()
        || header("Precedence").is_some_and(|p| p == "bulk" || p == "list" || p == "junk")
        || header("Auto-Submitted").is_some_and(|v| v != "no");

    let unsubscribe_url = msg.header_raw("List-Unsubscribe").and_then(escolher_unsubscribe);

    Some(ParsedMail {
        message_id: msg.message_id().map(|m| clip(m, 300)),
        from_name,
        from_email: clip(&from_email, 320),
        to_text: to_text.filter(|t| !t.is_empty()).map(|t| clip(&t, 500)),
        subject: one_line(msg.subject().unwrap_or(""), 300),
        snippet: one_line(&body_text, SNIPPET_CHARS),
        body_text,
        body_html,
        sent_at: msg
            .date()
            .and_then(|d| DateTime::from_timestamp(d.to_timestamp(), 0))
            .map(|d| d.naive_utc()),
        is_bulk,
        unsubscribe_url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = "From: \"Maria Souza\" <Maria@Exemplo.com>\r\nTo: eu@gmail.com\r\nSubject: Reunião   amanhã\r\nDate: Wed, 02 Dec 2026 10:00:00 -0300\r\nMessage-ID: <abc@exemplo.com>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nOi,\r\n\r\nPreciso do relatório até sexta.\r\n\r\n> citação antiga\r\n-- \r\nMaria\r\n";

    #[test]
    fn parses_basic_fields() {
        let p = parse(SIMPLE.as_bytes()).unwrap();
        assert_eq!(p.from_email, "maria@exemplo.com");
        assert_eq!(p.from_name.as_deref(), Some("Maria Souza"));
        assert_eq!(p.subject, "Reunião amanhã");
        assert_eq!(p.message_id.as_deref(), Some("abc@exemplo.com"));
        assert!(p.body_text.contains("relatório até sexta"));
        assert!(!p.body_text.contains("citação"));
        assert!(!p.body_text.contains("Maria\n"));
        assert!(!p.is_bulk);
        assert_eq!(p.sent_at.unwrap().to_string(), "2026-12-02 13:00:00");
    }

    #[test]
    fn list_headers_mark_bulk() {
        let raw = "From: n@loja.com\r\nSubject: Promo\r\nList-Unsubscribe: <mailto:x@loja.com>\r\n\r\nOferta\r\n";
        assert!(parse(raw.as_bytes()).unwrap().is_bulk);
    }

    #[test]
    fn unsubscribe_prefere_https_e_ignora_esquemas_perigosos() {
        assert_eq!(
            escolher_unsubscribe("<mailto:sair@loja.com>, <https://loja.com/sair?u=1>").as_deref(),
            Some("https://loja.com/sair?u=1")
        );
        assert_eq!(escolher_unsubscribe("<mailto:sair@loja.com?subject=unsubscribe>").as_deref(), Some("mailto:sair@loja.com?subject=unsubscribe"));
        assert_eq!(escolher_unsubscribe("<javascript:alert(1)>"), None);
        assert_eq!(escolher_unsubscribe("sem colchetes https://x.com"), None);
    }

    #[test]
    fn html_is_sanitized_but_keeps_layout() {
        let raw = "From: a@b.com\r\nSubject: h\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><head><title>Titulo do assunto</title><style>p{color:red}</style></head><body onload=\"x()\"><script>alert(1)</script><table bgcolor=\"#fff\"><tr><td style=\"color:blue\"><a href=\"javascript:alert(1)\">ruim</a> <a href=\"https://ok.com\">bom</a><img src=\"https://t.com/p.gif\" onerror=\"y()\"></td></tr></table><form action=\"x\"><input></form><iframe src=\"https://x\"></iframe></body></html>\r\n";
        let h = parse(raw.as_bytes()).unwrap().body_html;
        assert!(h.contains("<table") && h.contains("color:blue") && h.contains("p{color:red}"));
        assert!(!h.contains("Titulo do assunto"));
        assert!(h.contains("https://ok.com") && h.contains("https://t.com/p.gif"));
        for ruim in ["<script", "alert(1)", "onload", "onerror", "javascript:", "<form", "<iframe", "<input"] {
            assert!(!h.contains(ruim), "sobrou {ruim}: {h}");
        }
    }

    #[test]
    fn cid_image_becomes_data_uri() {
        let raw = "From: a@b.com\r\nSubject: h\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>oi</p><img src=\"cid:logo1\" alt=\"Logo\"><img src=\"cid:nao-existe\">\r\n--B\r\nContent-Type: image/png\r\nContent-Transfer-Encoding: base64\r\nContent-ID: <logo1>\r\nContent-Disposition: inline\r\n\r\niVBORw0KGgo=\r\n--B--\r\n";
        let h = parse(raw.as_bytes()).unwrap().body_html;
        assert!(h.contains("src=\"data:image/png;base64,iVBORw0KGgo=\""), "{h}");
        assert!(!h.contains("cid:logo1") && !h.contains("cid.invalid"), "{h}");
    }

    #[test]
    fn plain_text_shows_whole_message_in_pre() {
        let p = parse(SIMPLE.as_bytes()).unwrap();
        assert!(p.body_html.starts_with("<pre") && p.body_html.contains("citação antiga") && p.body_html.contains("Maria"));
        let raw = "From: a@b.com\r\nSubject: h\r\n\r\n<script>x</script> oi\r\n";
        assert!(!parse(raw.as_bytes()).unwrap().body_html.contains("<script"));
    }

    #[test]
    fn html_only_becomes_text_without_tags() {
        let raw = "From: a@b.com\r\nSubject: h\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body><script>alert(1)</script><p>Olá <b>mundo</b></p></body></html>\r\n";
        let p = parse(raw.as_bytes()).unwrap();
        assert!(p.body_text.contains("Olá"));
        assert!(!p.body_text.contains('<'));
    }

    #[test]
    fn nul_and_controls_are_stripped_and_size_capped() {
        let big = "x".repeat(MAX_BODY_CHARS * 2);
        let cleaned = clean_body(&format!("a\0b\u{7}c\n{big}"));
        assert!(!cleaned.contains('\0') && !cleaned.contains('\u{7}'));
        assert!(cleaned.chars().count() <= MAX_BODY_CHARS);
    }

    #[test]
    fn garbage_does_not_panic() {
        let _ = parse(&[0xff, 0xfe, 0x00, 0x01]);
        let _ = parse(b"");
    }
}
