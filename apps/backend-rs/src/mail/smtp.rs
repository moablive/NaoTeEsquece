//! Envio por SMTP com a mesma senha da caixa. Como no IMAP, o servidor vem do usuário: a conexão só vai para
//! endereço público (o IP conferido é o IP usado) e com TLS; sem TLS, só em teste local.

use std::net::SocketAddr;
use std::time::Duration;

use lettre::message::header::ContentType;
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use tokio::net::TcpStream;
use tokio::time::timeout;

use super::imap::{self, ImapError, Target};

const PROBE: Duration = Duration::from_secs(8);
const SMTP_TIMEOUT: Duration = Duration::from_secs(40);

#[derive(Debug, Clone, Default)]
pub struct Carta {
    pub de: String,
    pub para: Vec<String>,
    pub cc: Vec<String>,
    pub cco: Vec<String>,
    pub assunto: String,
    pub texto: String,
}

#[derive(Debug, PartialEq)]
pub enum SmtpError {
    Login,
    /// O servidor respondeu que não aceita (destinatário inexistente, limite do dia…): não saiu.
    Recusado(String),
    /// Nem chegou a conectar: não saiu.
    Conexao(String),
    /// Caiu no meio: pode ter saído.
    Incerto(String),
}

/// Servidor de envio a partir do de leitura. Fora da lista vale o costume: `imap.` vira `smtp.`.
pub fn servidor(imap_host: &str) -> String {
    let h = imap_host.trim().to_lowercase();
    match h.as_str() {
        "outlook.office365.com" => "smtp-mail.outlook.com".into(),
        "imap.uol.com.br" => "smtps.uol.com.br".into(),
        "imap.bol.com.br" => "smtps.bol.com.br".into(),
        "imap.email-ssl.com.br" => "email-ssl.com.br".into(),
        _ => h.strip_prefix("imap.").map_or(h.clone(), |resto| format!("smtp.{resto}")),
    }
}

/// Gmail e Outlook põem sozinhos a cópia em Enviados; nos demais quem guarda é o app.
pub fn guarda_copia_sozinho(imap_host: &str) -> bool {
    matches!(imap_host.trim().to_lowercase().as_str(), "imap.gmail.com" | "outlook.office365.com")
}

pub fn montar(c: &Carta) -> Result<Message, String> {
    let caixa = |e: &str| e.parse::<Address>().map(|a| Mailbox::new(None, a)).map_err(|_| format!("Confira o endereço: {e}"));
    let dominio = c.de.split('@').nth(1).unwrap_or("localhost");
    let mut b = Message::builder()
        .from(caixa(&c.de)?)
        .message_id(Some(format!("<{}@{dominio}>", uuid::Uuid::new_v4())))
        .subject(c.assunto.split_whitespace().collect::<Vec<_>>().join(" "));
    for e in &c.para {
        b = b.to(caixa(e)?);
    }
    for e in &c.cc {
        b = b.cc(caixa(e)?);
    }
    for e in &c.cco {
        b = b.bcc(caixa(e)?);
    }
    b.header(ContentType::TEXT_PLAIN).body(c.texto.clone()).map_err(|e| e.to_string())
}

/// Porta 465 (TLS direto) e, se ela não abre, 587 (STARTTLS obrigatório). `t.host` é o servidor de envio.
pub async fn enviar(t: &Target, msg: Message) -> Result<(), SmtpError> {
    let mut falha = String::new();
    for porta in [465u16, 587] {
        let alvo = Target { port: porta, ..t.clone() };
        let addr = match imap::resolve(&alvo).await {
            Ok(a) => a,
            Err(ImapError::Network(m) | ImapError::Login(m)) => return Err(SmtpError::Conexao(m)),
        };
        match timeout(PROBE, TcpStream::connect(addr)).await {
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                falha = e.to_string();
                continue;
            }
            Err(_) => {
                falha = "o servidor não respondeu".into();
                continue;
            }
        }
        let tls = TlsParameters::new(t.host.clone()).map_err(|e| SmtpError::Conexao(e.to_string()))?;
        return entregar(t, addr, if porta == 465 { Tls::Wrapper(tls) } else { Tls::Required(tls) }, msg).await;
    }
    Err(SmtpError::Conexao(falha))
}

async fn entregar(t: &Target, addr: SocketAddr, tls: Tls, msg: Message) -> Result<(), SmtpError> {
    let transporte = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(addr.ip().to_string())
        .port(addr.port())
        .tls(tls)
        .credentials(Credentials::new(t.user.clone(), t.password.clone()))
        .timeout(Some(SMTP_TIMEOUT))
        .build();
    let r = transporte.send(msg).await;
    transporte.shutdown().await;
    r.map(|_| ()).map_err(|e| {
        let codigo = e.status().map(|c| c.to_string());
        match codigo.as_deref() {
            Some("530" | "534" | "535") => SmtpError::Login,
            Some(_) => SmtpError::Recusado(e.to_string()),
            None => SmtpError::Incerto(e.to_string()),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    fn carta() -> Carta {
        Carta {
            de: "eu@x.com".into(),
            para: vec!["ana@y.com".into()],
            cc: vec!["bia@y.com".into()],
            cco: vec!["oculto@z.com".into()],
            assunto: "Orçamento\r\nBcc: invasor@z.com".into(),
            texto: "Olá, segue o preço.\n.\nAté já".into(),
        }
    }

    #[test]
    fn servidor_de_envio() {
        for (imap, smtp) in [("imap.gmail.com", "smtp.gmail.com"), ("IMAP.hostinger.com", "smtp.hostinger.com"), ("mail.loja.com.br", "mail.loja.com.br"), ("outlook.office365.com", "smtp-mail.outlook.com")] {
            assert_eq!(servidor(imap), smtp);
        }
    }

    #[test]
    fn mensagem_sem_injecao_e_sem_revelar_o_oculto() {
        let m = montar(&carta()).unwrap();
        let bruto = String::from_utf8(m.formatted()).unwrap();
        assert!(!bruto.contains("oculto@z.com"));
        assert!(!bruto.lines().any(|l| l.starts_with("Bcc:")));
        assert_eq!(m.envelope().to().len(), 3);
        let lida = crate::mail::parse::parse(bruto.as_bytes()).unwrap();
        assert_eq!(lida.subject, "Orçamento Bcc: invasor@z.com");
        assert!(lida.body_text.contains("Olá, segue o preço."));
        assert!(montar(&Carta { para: vec!["torto".into()], ..carta() }).is_err());
    }

    /// Servidor de mentira: responde ao diálogo e devolve o que recebeu.
    async fn servidor_falso(login: &'static str, rcpt: &'static str) -> (SocketAddr, tokio::task::JoinHandle<Vec<String>>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let h = tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let (r, mut w) = s.into_split();
            let mut linhas = BufReader::new(r).lines();
            let (mut vistas, mut corpo) = (Vec::new(), false);
            w.write_all(b"220 ola\r\n").await.unwrap();
            while let Ok(Some(l)) = linhas.next_line().await {
                let resposta = if corpo {
                    if l == "." { corpo = false; "250 ok\r\n" } else { "" }
                } else if l.starts_with("EHLO") {
                    "250-teste\r\n250 AUTH PLAIN LOGIN\r\n"
                } else if l.starts_with("AUTH") {
                    login
                } else if l.starts_with("RCPT") {
                    rcpt
                } else if l == "DATA" {
                    corpo = true;
                    "354 manda\r\n"
                } else {
                    "250 ok\r\n"
                };
                vistas.push(l);
                if w.write_all(resposta.as_bytes()).await.is_err() {
                    break;
                }
            }
            vistas
        });
        (addr, h)
    }

    fn alvo() -> Target {
        Target { host: "127.0.0.1".into(), port: 0, user: "eu@x.com".into(), password: uuid::Uuid::new_v4().to_string(), test_plain: true }
    }

    #[tokio::test]
    async fn entrega_a_todos_os_destinatarios() {
        let (addr, h) = servidor_falso("235 ok\r\n", "250 ok\r\n").await;
        entregar(&alvo(), addr, Tls::None, montar(&carta()).unwrap()).await.unwrap();
        let vistas = timeout(Duration::from_secs(5), h).await.unwrap().unwrap();
        assert_eq!(vistas.iter().filter(|l| l.starts_with("RCPT TO:")).count(), 3);
    }

    #[tokio::test]
    async fn separa_senha_recusada_de_destinatario_recusado() {
        let (addr, _h) = servidor_falso("535 nao\r\n", "250 ok\r\n").await;
        assert_eq!(entregar(&alvo(), addr, Tls::None, montar(&carta()).unwrap()).await, Err(SmtpError::Login));
        let (addr, _h) = servidor_falso("235 ok\r\n", "550 nao existe\r\n").await;
        assert!(matches!(entregar(&alvo(), addr, Tls::None, montar(&carta()).unwrap()).await, Err(SmtpError::Recusado(_))));
    }
}
