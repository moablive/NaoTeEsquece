//! Cliente IMAP: leitura com EXAMINE + BODY.PEEK (não marca nada como lido no servidor); as únicas escritas são
//! mover e apagar uma mensagem a pedido do usuário (`move_one`).
//!
//! O host vem do usuário, então a conexão só vai para endereço público (mesma regra do feed de
//! calendário). TLS é obrigatório; o modo sem TLS existe só para teste local, ligado por variável.

use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_imap::Client;
use chrono::{NaiveDateTime, Utc};
use futures_util::TryStreamExt;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;

use crate::calendar::fetch::is_private;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const OP_TIMEOUT: Duration = Duration::from_secs(90);
const FETCH_CHUNK: usize = 25;
/// Só o começo da mensagem: texto e cabeçalhos bastam, anexos grandes ficam de fora.
const PARTIAL_BYTES: u32 = 262_144;

#[derive(Debug, Clone)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    /// Só teste local: aceita endereço privado e conexão sem TLS.
    pub test_plain: bool,
}

#[derive(Debug)]
pub enum ImapError {
    /// Servidor recusou o login (senha errada, senha de app ausente, IMAP desligado).
    Login(String),
    Network(String),
}

impl std::fmt::Display for ImapError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Login(m) => write!(f, "login recusado: {m}"),
            Self::Network(m) => write!(f, "{m}"),
        }
    }
}

#[derive(Debug)]
pub struct RawMail {
    pub uid: u32,
    pub internal_date: Option<NaiveDateTime>,
    pub seen: bool,
    pub raw: Vec<u8>,
}

#[derive(Debug)]
pub struct Batch {
    pub uidvalidity: u32,
    /// Os UIDs antigos deixaram de valer (ou primeira sincronização): descartar o que havia da pasta.
    pub reset: bool,
    pub mails: Vec<RawMail>,
    /// Maior UID existente na pasta agora: o cursor pode ir até aqui se nada ficou para trás.
    pub highest_uid: u32,
    /// Estado atual da janela de sincronização no servidor (só quando não é a primeira carga): serve para
    /// refletir leituras e exclusões feitas fora do app.
    pub window: Option<Window>,
}

/// UIDs que existem no servidor desde `min_uid`, e quais deles estão marcados como lidos.
#[derive(Debug)]
pub struct Window {
    pub min_uid: u32,
    pub present: Vec<u32>,
    pub seen: Vec<u32>,
}

/// Acima disto a conferência da janela fica para depois (caixa enorme: o custo de listar não compensa).
const WINDOW_MAX: usize = 5000;

fn net<E: std::fmt::Display>(e: E) -> ImapError {
    ImapError::Network(e.to_string())
}

fn imap_err(e: async_imap::error::Error) -> ImapError {
    match e {
        async_imap::error::Error::No(m) | async_imap::error::Error::Bad(m) => ImapError::Login(m),
        other => ImapError::Network(other.to_string()),
    }
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    static CFG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CFG.get_or_init(|| {
        let roots = rustls::RootCertStore {
            roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
        };
        let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .expect("versões TLS")
        .with_root_certificates(roots)
        .with_no_client_auth();
        Arc::new(cfg)
    })
    .clone()
}

pub(super) async fn resolve(t: &Target) -> Result<SocketAddr, ImapError> {
    let addrs = timeout(
        CONNECT_TIMEOUT,
        tokio::net::lookup_host((t.host.as_str(), t.port)),
    )
    .await
    .map_err(|_| net("DNS demorou demais"))?
    .map_err(|e| net(format!("DNS: {e}")))?;
    let mut any = false;
    for a in addrs {
        any = true;
        if t.test_plain || !is_private(a.ip()) {
            return Ok(a);
        }
    }
    Err(net(if any {
        "endereço do servidor não é público"
    } else {
        "servidor não encontrado"
    }))
}

async fn tcp_connect(t: &Target) -> Result<TcpStream, ImapError> {
    let addr = resolve(t).await?;
    timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| net("conexão demorou demais"))?
        .map_err(|e| net(format!("conexão: {e}")))
}

async fn tls_connect(
    tcp: TcpStream,
    t: &Target,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, ImapError> {
    let name = rustls::pki_types::ServerName::try_from(t.host.clone())
        .map_err(|_| net("nome do servidor inválido"))?;
    timeout(
        CONNECT_TIMEOUT,
        TlsConnector::from(tls_config()).connect(name, tcp),
    )
    .await
    .map_err(|_| net("TLS demorou demais"))?
    .map_err(|e| net(format!("TLS: {e}")))
}

type Sess<S> = async_imap::Session<S>;

async fn open<S>(stream: S, t: &Target) -> Result<Sess<S>, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    let mut client = Client::new(stream);
    // Saudação do servidor (`* OK ...`): sem ler, o login espera para sempre.
    match timeout(CONNECT_TIMEOUT, client.read_response()).await {
        Ok(Ok(Some(_))) => {}
        Ok(Ok(None)) => return Err(net("servidor fechou a conexão")),
        Ok(Err(e)) => return Err(net(format!("saudação: {e}"))),
        Err(_) => return Err(net("servidor não respondeu")),
    }
    match timeout(OP_TIMEOUT, client.login(&t.user, &t.password)).await {
        Ok(Ok(s)) => Ok(s),
        Ok(Err((e, _))) => Err(imap_err(e)),
        Err(_) => Err(net("login demorou demais")),
    }
}

/// Confere usuário e senha (usado ao cadastrar a conta).
pub async fn test_login(t: &Target) -> Result<(), ImapError> {
    let tcp = tcp_connect(t).await?;
    if t.test_plain {
        let mut s = open(tcp, t).await?;
        let _ = s.logout().await;
    } else {
        let mut s = open(tls_connect(tcp, t).await?, t).await?;
        let _ = s.logout().await;
    }
    Ok(())
}

/// Nome de pasta IMAP (UTF-7 modificado, RFC 3501: "&2D3czA-" = 📁) para texto normal. Se algo não decodifica, devolve o original.
pub fn decode_utf7(s: &str) -> String {
    use base64::Engine;
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let Some(j) = after.find('-') else {
            return s.to_string();
        };
        let chunk = &after[..j];
        if chunk.is_empty() {
            out.push('&');
        } else {
            let b64 = chunk.replace(',', "/");
            let Ok(bytes) =
                base64::engine::general_purpose::STANDARD_NO_PAD.decode(b64.trim_end_matches('='))
            else {
                return s.to_string();
            };
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            let Ok(txt) = String::from_utf16(&units) else {
                return s.to_string();
            };
            out.push_str(&txt);
        }
        rest = &after[j + 1..];
    }
    out.push_str(rest);
    out
}

#[derive(Debug, Clone)]
pub struct FolderInfo {
    pub name: String,
    /// inbox, sent, drafts, junk, trash, archive, all, flagged, important ou other.
    pub role: &'static str,
}

fn role_of(name: &str, attrs: &[async_imap::types::NameAttribute<'_>]) -> &'static str {
    use async_imap::types::NameAttribute as A;
    if name.eq_ignore_ascii_case("INBOX") {
        return "inbox";
    }
    for a in attrs {
        match a {
            A::Sent => return "sent",
            A::Drafts => return "drafts",
            A::Junk => return "junk",
            A::Trash => return "trash",
            A::Archive => return "archive",
            A::All => return "all",
            A::Flagged => return "flagged",
            A::Extension(x) if x.eq_ignore_ascii_case("\\Important") => return "important",
            _ => {}
        }
    }
    // Servidores sem SPECIAL-USE (ex.: o próprio nome da pasta diz o papel).
    let n = name.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| n.contains(w));
    if has(&["sent", "enviad"]) {
        "sent"
    } else if has(&["draft", "rascunho"]) {
        "drafts"
    } else if has(&["spam", "junk", "lixo eletr"]) {
        "junk"
    } else if has(&["trash", "lixeira", "deleted", "excluíd", "excluid"]) {
        "trash"
    } else if has(&["archive", "arquiv"]) {
        "archive"
    } else {
        "other"
    }
}

/// Lista as pastas selecionáveis da conta (sem as `\Noselect`).
pub async fn list_folders(t: &Target) -> Result<Vec<FolderInfo>, ImapError> {
    let tcp = tcp_connect(t).await?;
    if t.test_plain {
        list_inner(open(tcp, t).await?).await
    } else {
        list_inner(open(tls_connect(tcp, t).await?, t).await?).await
    }
}

async fn list_inner<S>(mut s: Sess<S>) -> Result<Vec<FolderInfo>, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    let result = async {
        let stream = timeout(OP_TIMEOUT, s.list(Some(""), Some("*")))
            .await
            .map_err(|_| net("LIST demorou"))?
            .map_err(imap_err)?;
        let names: Vec<_> = timeout(OP_TIMEOUT, stream.try_collect())
            .await
            .map_err(|_| net("LIST demorou"))?
            .map_err(imap_err)?;
        Ok(names
            .iter()
            .filter(|n| {
                !n.attributes()
                    .iter()
                    .any(|a| matches!(a, async_imap::types::NameAttribute::NoSelect))
            })
            .map(|n| FolderInfo {
                name: n.name().to_string(),
                role: role_of(n.name(), n.attributes()),
            })
            .collect())
    }
    .await;
    let _ = s.logout().await;
    result
}

/// Baixa uma mensagem pelo UID, só leitura (usado para exibir mensagens guardadas antes do HTML existir).
/// `None` = a pasta mudou de UIDVALIDITY ou a mensagem não existe mais no servidor.
pub async fn fetch_one(t: &Target, folder: &str, uidvalidity: u32, uid: u32) -> Result<Option<Vec<u8>>, ImapError> {
    let tcp = tcp_connect(t).await?;
    if t.test_plain {
        one_inner(open(tcp, t).await?, folder, uidvalidity, uid).await
    } else {
        one_inner(open(tls_connect(tcp, t).await?, t).await?, folder, uidvalidity, uid).await
    }
}

async fn one_inner<S>(mut s: Sess<S>, folder: &str, uidvalidity: u32, uid: u32) -> Result<Option<Vec<u8>>, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    let result = async {
        let mailbox = timeout(OP_TIMEOUT, s.examine(folder)).await.map_err(|_| net("EXAMINE demorou"))?.map_err(imap_err)?;
        if mailbox.uid_validity != Some(uidvalidity) {
            return Ok(None);
        }
        let query = format!("(UID BODY.PEEK[]<0.{PARTIAL_BYTES}>)");
        let stream = timeout(OP_TIMEOUT, s.uid_fetch(uid.to_string(), &query)).await.map_err(|_| net("FETCH demorou"))?.map_err(imap_err)?;
        let fetched: Vec<_> = timeout(OP_TIMEOUT, stream.try_collect()).await.map_err(|_| net("FETCH demorou"))?.map_err(imap_err)?;
        Ok(fetched.iter().find_map(|f| f.body().map(<[u8]>::to_vec)))
    }
    .await;
    let _ = s.logout().await;
    result
}

/// Guarda uma mensagem na pasta, já lida (a cópia do que o app enviou).
pub async fn append(t: &Target, folder: &str, raw: &[u8]) -> Result<(), ImapError> {
    let tcp = tcp_connect(t).await?;
    if t.test_plain {
        append_inner(open(tcp, t).await?, folder, raw).await
    } else {
        append_inner(open(tls_connect(tcp, t).await?, t).await?, folder, raw).await
    }
}

async fn append_inner<S>(mut s: Sess<S>, folder: &str, raw: &[u8]) -> Result<(), ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    let r = timeout(OP_TIMEOUT, s.append(folder, Some("(\\Seen)"), None, raw)).await.map_err(|_| net("APPEND demorou")).and_then(|r| r.map_err(imap_err));
    let _ = s.logout().await;
    r
}

/// Move uma mensagem para `dest` (UID MOVE; sem a extensão, UID COPY + marca `\Deleted` + UID EXPUNGE) ou, com
/// `dest = None`, apaga de vez (marca `\Deleted` + UID EXPUNGE). Confere o UIDVALIDITY: se a pasta foi recriada
/// no servidor, o UID não vale mais e nada é tocado (`Ok(false)`).
pub async fn move_one(t: &Target, folder: &str, uidvalidity: u32, uid: u32, dest: Option<&str>) -> Result<bool, ImapError> {
    let tcp = tcp_connect(t).await?;
    if t.test_plain {
        move_inner(open(tcp, t).await?, folder, uidvalidity, uid, dest).await
    } else {
        move_inner(open(tls_connect(tcp, t).await?, t).await?, folder, uidvalidity, uid, dest).await
    }
}

async fn move_inner<S>(mut s: Sess<S>, folder: &str, uidvalidity: u32, uid: u32, dest: Option<&str>) -> Result<bool, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    let result = async {
        let mailbox = timeout(OP_TIMEOUT, s.select(folder)).await.map_err(|_| net("SELECT demorou"))?.map_err(imap_err)?;
        if mailbox.uid_validity != Some(uidvalidity) {
            return Ok(false);
        }
        let set = uid.to_string();
        if let Some(dest) = dest {
            let moved = timeout(OP_TIMEOUT, s.uid_mv(&set, dest)).await.map_err(|_| net("MOVE demorou"))?;
            if moved.is_ok() {
                return Ok(true);
            }
            // Servidor sem MOVE: copia e só então apaga o original.
            timeout(OP_TIMEOUT, s.uid_copy(&set, dest)).await.map_err(|_| net("COPY demorou"))?.map_err(imap_err)?;
        }
        let flagged = timeout(OP_TIMEOUT, s.uid_store(&set, "+FLAGS.SILENT (\\Deleted)")).await.map_err(|_| net("STORE demorou"))?.map_err(imap_err)?;
        let _: Vec<_> = timeout(OP_TIMEOUT, flagged.try_collect()).await.map_err(|_| net("STORE demorou"))?.map_err(imap_err)?;
        let gone = timeout(OP_TIMEOUT, s.uid_expunge(&set)).await.map_err(|_| net("EXPUNGE demorou"))?.map_err(imap_err)?;
        let _: Vec<_> = timeout(OP_TIMEOUT, gone.try_collect()).await.map_err(|_| net("EXPUNGE demorou"))?.map_err(imap_err)?;
        Ok(true)
    }
    .await;
    let _ = s.logout().await;
    result
}

/// Traz as mensagens novas da pasta. `cursor` = (uidvalidity, último uid já processado).
pub async fn fetch_new(
    t: &Target,
    folder: &str,
    cursor: Option<(u32, u32)>,
    since_days: i64,
    max: usize,
) -> Result<Batch, ImapError> {
    let tcp = tcp_connect(t).await?;
    if t.test_plain {
        fetch_inner(open(tcp, t).await?, folder, cursor, since_days, max).await
    } else {
        fetch_inner(
            open(tls_connect(tcp, t).await?, t).await?,
            folder,
            cursor,
            since_days,
            max,
        )
        .await
    }
}

async fn fetch_inner<S>(
    mut s: Sess<S>,
    folder: &str,
    cursor: Option<(u32, u32)>,
    since_days: i64,
    max: usize,
) -> Result<Batch, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    let result = fetch_folder(&mut s, folder, cursor, since_days, max).await;
    let _ = s.logout().await;
    result
}

/// Uma pasta a buscar: nome e cursor (uidvalidity, último uid).
pub type FolderJob = (String, Option<(u32, u32)>);

/// Busca várias pastas numa conexão só (um login para a conta inteira, em vez de um por pasta). O erro de uma
/// pasta não derruba as outras; falha de conexão ou de login devolve `Err` para a conta toda.
pub async fn fetch_many(
    t: &Target,
    jobs: &[FolderJob],
    since_days: i64,
    max: usize,
) -> Result<Vec<(String, Result<Batch, ImapError>)>, ImapError> {
    let tcp = tcp_connect(t).await?;
    if t.test_plain {
        many_inner(open(tcp, t).await?, jobs, since_days, max).await
    } else {
        many_inner(
            open(tls_connect(tcp, t).await?, t).await?,
            jobs,
            since_days,
            max,
        )
        .await
    }
}

async fn many_inner<S>(
    mut s: Sess<S>,
    jobs: &[FolderJob],
    since_days: i64,
    max: usize,
) -> Result<Vec<(String, Result<Batch, ImapError>)>, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    let mut out = Vec::with_capacity(jobs.len());
    for (folder, cursor) in jobs {
        let r = fetch_folder(&mut s, folder, *cursor, since_days, max).await;
        // Conexão caída no meio: não adianta tentar as próximas pastas.
        let dead = matches!(&r, Err(ImapError::Network(_)));
        out.push((folder.clone(), r));
        if dead {
            break;
        }
    }
    let _ = s.logout().await;
    Ok(out)
}

async fn fetch_folder<S>(
    s: &mut Sess<S>,
    folder: &str,
    cursor: Option<(u32, u32)>,
    since_days: i64,
    max: usize,
) -> Result<Batch, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    async {
        let mailbox = timeout(OP_TIMEOUT, s.examine(folder))
            .await
            .map_err(|_| net("EXAMINE demorou"))?
            .map_err(imap_err)?;
        let uidvalidity = mailbox
            .uid_validity
            .ok_or_else(|| net("servidor sem UIDVALIDITY"))?;
        let reset = cursor.is_none_or(|(v, _)| v != uidvalidity);

        let query = if reset {
            let since = (Utc::now() - chrono::Duration::days(since_days.max(1))).format("%d-%b-%Y");
            format!("SINCE {since}")
        } else {
            format!(
                "UID {}:*",
                cursor.map_or(1, |(_, last)| last.saturating_add(1))
            )
        };
        let found = timeout(OP_TIMEOUT, s.uid_search(&query))
            .await
            .map_err(|_| net("SEARCH demorou"))?
            .map_err(imap_err)?;
        let floor = if reset {
            0
        } else {
            cursor.map_or(0, |(_, l)| l)
        };
        let mut uids: Vec<u32> = found.into_iter().filter(|u| *u > floor).collect();
        uids.sort_unstable();
        let highest_uid = uids.last().copied().unwrap_or(floor);
        // Primeira sincronização: as mais recentes. Depois: as mais antigas primeiro, o resto vem no próximo ciclo.
        if reset && uids.len() > max {
            uids = uids.split_off(uids.len() - max);
        } else {
            uids.truncate(max);
        }

        let mut mails = Vec::with_capacity(uids.len());
        for chunk in uids.chunks(FETCH_CHUNK) {
            let set = chunk
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let query = format!("(UID FLAGS INTERNALDATE BODY.PEEK[]<0.{PARTIAL_BYTES}>)");
            let stream = timeout(OP_TIMEOUT, s.uid_fetch(&set, &query))
                .await
                .map_err(|_| net("FETCH demorou"))?
                .map_err(imap_err)?;
            let fetched: Vec<_> = timeout(OP_TIMEOUT, stream.try_collect())
                .await
                .map_err(|_| net("FETCH demorou"))?
                .map_err(imap_err)?;
            for f in fetched {
                let (Some(uid), Some(body)) = (f.uid, f.body()) else {
                    continue;
                };
                mails.push(RawMail {
                    uid,
                    internal_date: f.internal_date().map(|d| d.naive_utc()),
                    seen: f
                        .flags()
                        .any(|fl| matches!(fl, async_imap::types::Flag::Seen)),
                    raw: body.to_vec(),
                });
            }
        }
        let window = if reset {
            None
        } else {
            read_window(s, since_days).await?
        };
        Ok(Batch {
            uidvalidity,
            reset,
            mails,
            highest_uid,
            window,
        })
    }
    .await
}

/// Lista os UIDs da janela (`since_days`) com as flags de cada um. `None` se a janela é grande demais ou vazia.
async fn read_window<S>(s: &mut Sess<S>, since_days: i64) -> Result<Option<Window>, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    let since = (Utc::now() - chrono::Duration::days(since_days.max(1))).format("%d-%b-%Y");
    let found = timeout(OP_TIMEOUT, s.uid_search(format!("SINCE {since}")))
        .await
        .map_err(|_| net("SEARCH demorou"))?
        .map_err(imap_err)?;
    let Some(min_uid) = found.iter().copied().min() else {
        return Ok(None);
    };
    if found.len() > WINDOW_MAX {
        return Ok(None);
    }
    let stream = timeout(OP_TIMEOUT, s.uid_fetch(format!("{min_uid}:*"), "(UID FLAGS)"))
        .await
        .map_err(|_| net("FETCH demorou"))?
        .map_err(imap_err)?;
    let fetched: Vec<_> = timeout(OP_TIMEOUT, stream.try_collect())
        .await
        .map_err(|_| net("FETCH demorou"))?
        .map_err(imap_err)?;
    let mut present = Vec::with_capacity(fetched.len());
    let mut seen = Vec::new();
    for f in &fetched {
        let Some(uid) = f.uid else { continue };
        if uid < min_uid {
            continue;
        }
        present.push(uid);
        if f.flags().any(|fl| matches!(fl, async_imap::types::Flag::Seen)) {
            seen.push(uid);
        }
    }
    Ok(Some(Window { min_uid, present, seen }))
}

/// Fica de olho na pasta com IMAP IDLE. Volta com `true` quando o servidor avisa de novidade e com `false` se
/// passou `max` sem nada. Servidor sem IDLE devolve erro (quem chama espera e o ciclo periódico cobre).
/// Abre uma conexão por espera: simples e sem estado preso numa sessão velha.
pub async fn idle_wait(t: &Target, folder: &str, max: Duration) -> Result<bool, ImapError> {
    let tcp = tcp_connect(t).await?;
    if t.test_plain {
        idle_inner(open(tcp, t).await?, folder, max).await
    } else {
        idle_inner(open(tls_connect(tcp, t).await?, t).await?, folder, max).await
    }
}

async fn idle_inner<S>(mut s: Sess<S>, folder: &str, max: Duration) -> Result<bool, ImapError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + std::fmt::Debug,
{
    use async_imap::extensions::idle::IdleResponse;
    timeout(OP_TIMEOUT, s.examine(folder))
        .await
        .map_err(|_| net("EXAMINE demorou"))?
        .map_err(imap_err)?;
    let mut idle = s.idle();
    timeout(OP_TIMEOUT, idle.init())
        .await
        .map_err(|_| net("IDLE demorou"))?
        .map_err(imap_err)?;
    let novidade = {
        // `_parar` precisa viver até o fim da espera: largá-lo interrompe o IDLE na hora.
        let (espera, _parar) = idle.wait_with_timeout(max);
        matches!(espera.await.map_err(imap_err)?, IdleResponse::NewData(_))
    };
    if let Ok(mut s) = idle.done().await {
        let _ = s.logout().await;
    }
    Ok(novidade)
}

#[cfg(test)]
mod tests {
    use super::decode_utf7;

    #[test]
    fn decodifica_utf7_do_imap() {
        assert_eq!(decode_utf7("INBOX"), "INBOX");
        assert_eq!(decode_utf7("01 &2D3csA- Finan&AOc-as/Bancos antigos"), "01 💰 Finanças/Bancos antigos");
        assert_eq!(decode_utf7("Tom &- Jerry"), "Tom & Jerry");
        assert!(decode_utf7("12 &2D3dEA- Contas e Seguran&AOc-a/Google").ends_with(" Contas e Segurança/Google"));
        assert_eq!(decode_utf7("quebrado &abc"), "quebrado &abc");
    }
}
