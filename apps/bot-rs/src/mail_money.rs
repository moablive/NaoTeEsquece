//! Dinheiro vindo por e-mail: aviso na hora no Telegram do dono, com os botões de confirmar.
//!
//! Contraparte, assunto e descrição vêm de e-mail de terceiros: **tudo** que entra no texto passa
//! por `esc_html`. Lançar ou ignorar é do backend (`api.rs`), que confere dono, módulo e estado;
//! o bot só apresenta, avisa e repassa o clique. Nada é lançado sem o toque do dono.

use anyhow::Result;
use teloxide::types::{ChatId, InlineKeyboardMarkup, MessageId};

use crate::app::{inline, App};
use crate::db_mail::PropostaDinheiro;
use crate::fmt::esc_html;

/// Prefixo do `callback_data` (limite do Telegram: 64 bytes). Formato:
/// `mm:p:<id>` lança pago, `mm:e:<id>` lança pendente, `mm:d:<id>` ignora. O id é um uuid (36).
const PREFIXO_CALLBACK: &str = "mm:";
/// Acima disto, os avisos de uma rodada saem mesmo assim — mas em lote o chat vira spam, então
/// paramos de mandar e deixamos o resto para a próxima rodada (1 min depois).
const MAX_POR_RODADA: usize = 5;
/// Tentativas de aviso antes de desistir (dono que bloqueou o bot não gera erro eterno).
const MAX_TENTATIVAS_AVISO: i32 = 3;
const LIMITE_ASSUNTO: usize = 100;
const LIMITE_CONTRAPARTE: usize = 60;
const LIMITE_DESCRICAO: usize = 140;

// ── lógica pura ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Acao {
    /// Lançar já como pago (dinheiro que já se moveu).
    LancarPago,
    /// Lançar como pendente (conta a pagar / a receber).
    LancarPendente,
    Ignorar,
}

impl Acao {
    /// Rota do backend.
    pub fn rota(self) -> &'static str {
        match self {
            Acao::Ignorar => "dismiss",
            _ => "approve",
        }
    }

    /// `status` do lançamento pedido ao backend (`None` para ignorar).
    pub fn status(self) -> Option<&'static str> {
        match self {
            Acao::LancarPago => Some("paid"),
            Acao::LancarPendente => Some("pending"),
            Acao::Ignorar => None,
        }
    }
}

/// Prefixo do clique que escolhe a conta: `mm:a:<proposta sem hífens>:<8 do id da conta>`
/// = 5 + 32 + 1 + 8 = 46 bytes, dentro dos 64 do Telegram. O id da conta vai curto de propósito
/// (não cabem dois uuids); o bot casa o prefixo com a lista de contas do dono e, se der mais de
/// uma, não faz nada — dinheiro não aceita chute.
const PREFIXO_CONTA: &str = "mm:a:";
/// Quantas contas cabem no teclado de escolha (o resto fica para a aba Dinheiro).
pub const MAX_CONTAS_NO_TECLADO: usize = 12;

/// Conta do dono como o backend devolve na aprovação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContaEscolha {
    pub id: String,
    pub nome: String,
    pub tipo: String,
}

impl ContaEscolha {
    /// 💳 para cartão, 💵 para dinheiro vivo, 🏦 para o resto.
    pub fn icone(&self) -> &'static str {
        match self.tipo.as_str() {
            "credit_card" => "💳",
            "cash" => "💵",
            _ => "🏦",
        }
    }
}

pub fn callback_conta(sugestao: &str, conta_id: &str) -> Option<String> {
    let sem_hifen: String = sugestao.chars().filter(|c| *c != '-').collect();
    if sem_hifen.len() != 32 || !sem_hifen.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let curto: String = conta_id.chars().take(8).collect();
    if curto.len() != 8 || !curto.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("{PREFIXO_CONTA}{sem_hifen}:{curto}"))
}

/// Volta o uuid com hífen (8-4-4-4-12) a partir dos 32 hex do callback.
fn uuid_com_hifen(hex: &str) -> Option<String> {
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// `(id da proposta, prefixo de 8 do id da conta)`.
pub fn ler_callback_conta(data: &str) -> Option<(String, String)> {
    let resto = data.strip_prefix(PREFIXO_CONTA)?;
    let (sugestao, conta) = resto.split_once(':')?;
    if conta.len() != 8 || !conta.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some((uuid_com_hifen(sugestao)?, conta.to_string()))
}

pub fn callback_data(acao: Acao, id: &str) -> String {
    let letra = match acao {
        Acao::LancarPago => 'p',
        Acao::LancarPendente => 'e',
        Acao::Ignorar => 'd',
    };
    format!("{PREFIXO_CALLBACK}{letra}:{id}")
}

/// Só id com cara de uuid passa: ele vai para o caminho da URL do backend e o `callback_data`
/// é entrada de quem clica.
fn id_valido(id: &str) -> bool {
    (1..=36).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

pub fn ler_callback(data: &str) -> Option<(Acao, &str)> {
    let resto = data.strip_prefix(PREFIXO_CALLBACK)?;
    let (letra, id) = resto.split_once(':')?;
    let acao = match letra {
        "p" => Acao::LancarPago,
        "e" => Acao::LancarPendente,
        "d" => Acao::Ignorar,
        _ => return None,
    };
    id_valido(id).then_some((acao, id))
}

/// "R$ 1.234,56" a partir de centavos, sem passar por float.
pub fn brl_centavos(centavos: i64) -> String {
    let sinal = if centavos < 0 { "-" } else { "" };
    let abs = centavos.unsigned_abs();
    let inteiro = (abs / 100).to_string();
    let mut com_pontos = String::new();
    for (i, c) in inteiro.chars().enumerate() {
        if i > 0 && (inteiro.len() - i).is_multiple_of(3) {
            com_pontos.push('.');
        }
        com_pontos.push(c);
    }
    format!("{sinal}R$ {com_pontos},{:02}", abs % 100)
}

/// Nome do meio para mostrar (espelha `meio_legivel` do backend).
pub fn meio_legivel(meio: &str) -> &'static str {
    match meio {
        "pix" => "Pix",
        "boleto" => "Boleto",
        "cartao_credito" => "Cartão de crédito",
        "cartao_debito" => "Cartão de débito",
        "transferencia" => "Transferência/TED",
        "debito_automatico" => "Débito automático",
        _ => "Outro",
    }
}

fn entrada(direcao: &str) -> bool {
    direcao == "entrada"
}

fn cortar(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max {
        return s;
    }
    let mut c: String = s.chars().take(max.saturating_sub(1)).collect();
    c.push('…');
    c
}

pub fn texto_da_proposta(p: &PropostaDinheiro) -> String {
    let (icone, rotulo) = if entrada(&p.direcao) {
        ("🟢", "Entrada")
    } else {
        ("🔴", "Saída")
    };
    let mut t = format!(
        "{icone} <b>{rotulo} · {}</b>\n💰 <b>{}</b>",
        esc_html(meio_legivel(&p.meio)),
        esc_html(&brl_centavos(p.valor_centavos))
    );
    if p.possivel_duplicata {
        t += "\n⚠️ <b>Parece repetida</b> — já houve proposta igual nos últimos dias. Confira antes de lançar.";
    }
    let quem = cortar(p.contraparte.trim(), LIMITE_CONTRAPARTE);
    if !quem.is_empty() {
        let papel = if entrada(&p.direcao) { "de" } else { "para" };
        t += &format!("\n👤 {papel} {}", esc_html(&quem));
    }
    if let Some(d) = p.data {
        let quando = if p.ja_ocorreu { "📅" } else { "⏳ vence em" };
        t += &format!("\n{quando} {}", d.format("%d/%m/%Y"));
    }
    let desc = cortar(p.descricao.trim(), LIMITE_DESCRICAO);
    if !desc.is_empty() {
        t += &format!("\n{}", esc_html(&desc));
    }
    let assunto = cortar(p.subject.trim(), LIMITE_ASSUNTO);
    let assunto = if assunto.is_empty() {
        "(sem assunto)".to_string()
    } else {
        assunto
    };
    // O remetente é a prova contra farsa: quem recebe um e-mail forjado precisa ver de onde veio.
    // O nome é escolhido por quem mandou; o endereço é o que vale, por isso vai em <code>.
    let endereco = cortar(p.from_email.trim(), 60);
    let endereco = if endereco.is_empty() {
        "(sem remetente)".to_string()
    } else {
        endereco
    };
    let nome = p.from_name.as_deref().map(str::trim).unwrap_or("");
    let de = if nome.is_empty() {
        format!("<code>{}</code>", esc_html(&endereco))
    } else {
        format!("{} <code>{}</code>", esc_html(&cortar(nome, 40)), esc_html(&endereco))
    };
    t += &format!(
        "\n\n📧 <i>{}</i>\n✉️ de: {}\n📥 {} · 🎯 {}%\n<i>Confirme para lançar no financeiro.</i>",
        esc_html(&assunto),
        de,
        esc_html(&cortar(&p.account_label, 40)),
        (p.confidence.clamp(0.0, 1.0) * 100.0).round(),
    );
    t
}

/// Já aconteceu → lançar pago é o caminho natural. Ainda vai acontecer → pendente.
pub fn teclado_da_proposta(p: &PropostaDinheiro) -> InlineKeyboardMarkup {
    let id = &p.id;
    let primeira = if p.ja_ocorreu {
        vec![
            ("✅ Lançar (pago)", callback_data(Acao::LancarPago, id)),
            ("⏳ Lançar pendente", callback_data(Acao::LancarPendente, id)),
        ]
    } else {
        vec![
            ("✅ Lançar pendente", callback_data(Acao::LancarPendente, id)),
            ("💸 Já paguei", callback_data(Acao::LancarPago, id)),
        ]
    };
    inline(vec![
        primeira,
        vec![("🚫 Ignorar", callback_data(Acao::Ignorar, id))],
    ])
}

pub fn texto_confirmado(acao: Acao, valor: Option<&str>, conta: Option<&str>) -> String {
    let quanto = valor.map(|v| format!(": <b>{}</b>", esc_html(v))).unwrap_or_default();
    let onde = conta
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(|c| format!("\n{}", esc_html(c)))
        .unwrap_or_default();
    match acao {
        Acao::LancarPago => format!("✅ Lançado como <b>pago</b> no financeiro{quanto}{onde}"),
        Acao::LancarPendente => {
            format!("⏳ Lançado como <b>pendente</b> no financeiro{quanto}{onde}")
        }
        Acao::Ignorar => "🚫 Proposta ignorada.".to_string(),
    }
}

/// Lançado sem conta: pergunta em qual conta ele entra (o dono responde em um toque).
pub fn texto_escolher_conta(acao: Acao, valor: Option<&str>) -> String {
    format!(
        "{}\n\n🏦 <b>Em qual conta?</b>\n<i>Dá para deixar em branco: o lançamento já aparece no calendário e na aba Dinheiro com o selo “sem conta”.</i>",
        texto_confirmado(acao, valor, None)
    )
}

/// Uma conta por linha (nome de conta é longo), no máximo `MAX_CONTAS_NO_TECLADO`.
pub fn teclado_de_contas(id: &str, contas: &[ContaEscolha]) -> Option<InlineKeyboardMarkup> {
    let linhas: Vec<Vec<(String, String)>> = contas
        .iter()
        .take(MAX_CONTAS_NO_TECLADO)
        .filter_map(|c| {
            let dado = callback_conta(id, &c.id)?;
            Some(vec![(format!("{} {}", c.icone(), cortar(&c.nome, 30)), dado)])
        })
        .collect();
    if linhas.is_empty() {
        return None;
    }
    Some(inline(
        linhas
            .iter()
            .map(|l| l.iter().map(|(t, d)| (t.as_str(), d.clone())).collect())
            .collect(),
    ))
}

pub fn texto_conta_escolhida(nome: &str) -> String {
    format!("🏦 Conta do lançamento: <b>{}</b>", esc_html(nome.trim()))
}

// ── envio ───────────────────────────────────────────────────────────────────

/// Cron de minuto: avisa as propostas novas, uma mensagem por proposta.
pub async fn avisar(app: &App) -> Result<()> {
    let todas = app.db.propostas_de_dinheiro_para_avisar().await?;
    for p in todas.into_iter().take(MAX_POR_RODADA) {
        if !crate::notify::notificacao_ligada(&app.cfg.disabled_notifications_file, &p.telegram_id) {
            continue;
        }
        let Ok(chat) = p.telegram_id.parse::<i64>() else {
            continue;
        };
        // Reivindica antes de enviar: no máximo um aviso por proposta, mesmo se o envio falhar.
        app.db
            .marcar_propostas_de_dinheiro_avisadas(std::slice::from_ref(&p.id))
            .await?;
        match app
            .html_inline(ChatId(chat), &texto_da_proposta(&p), teclado_da_proposta(&p))
            .await
        {
            // Valor e telegram_id são a vida financeira do dono: ficam em `debug`.
            Ok(_) => {
                tracing::info!("💰 Proposta de lançamento {} ({}) avisada", p.id, p.direcao);
                tracing::debug!(
                    "💰 Proposta {}: {} centavos, dono {}, chat {}",
                    p.id,
                    p.valor_centavos,
                    p.user_id,
                    p.telegram_id
                );
            }
            Err(e) => {
                tracing::error!("[mail-dinheiro] falha ao avisar {}: {e:#}", p.id);
                match app
                    .db
                    .devolver_proposta_de_dinheiro_para_a_fila(&p.id, MAX_TENTATIVAS_AVISO)
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => tracing::warn!(
                        "[mail-dinheiro] desisti de avisar {} depois de {MAX_TENTATIVAS_AVISO} tentativas (está na aba Dinheiro)",
                        p.id
                    ),
                    Err(e2) => tracing::error!("[mail-dinheiro] e não devolvi {} para a fila: {e2:#}", p.id),
                }
            }
        }
    }
    Ok(())
}

// ── botões ──────────────────────────────────────────────────────────────────

/// Clique em [Lançar] / [Ignorar]: repassa ao backend e troca a mensagem pelo resultado
/// (sem teclado, então não dá para clicar duas vezes).
pub async fn clique(
    app: &App,
    chat: ChatId,
    msg: MessageId,
    tg: i64,
    acao: Acao,
    id: &str,
) -> Result<()> {
    match crate::api::decidir_proposta_de_dinheiro(&app.http, &app.cfg, &tg.to_string(), id, acao)
        .await
    {
        Ok(d) => {
            // Lançou e ficou sem conta: oferece as contas do dono em vez de deixar o lançamento
            // órfão. Ignorar não tem conta nenhuma a escolher.
            let teclado = (acao != Acao::Ignorar && d.sem_conta)
                .then(|| teclado_de_contas(id, &d.contas))
                .flatten();
            match teclado {
                Some(k) => {
                    app.editar_html_inline(chat, msg, &texto_escolher_conta(acao, d.valor.as_deref()), k)
                        .await
                }
                None => {
                    app.editar_html(
                        chat,
                        msg,
                        &texto_confirmado(acao, d.valor.as_deref(), d.conta.as_deref()),
                    )
                    .await
                }
            }
        }
        Err(e) => {
            tracing::error!("[mail-dinheiro] falha ao decidir a proposta {id}: {e:#}");
            app.editar_html(
                chat,
                msg,
                "⚠️ Não deu para concluir (a proposta pode já ter sido decidida). Confira na aba Dinheiro.",
            )
            .await
        }
    }
}

/// Clique em uma das contas oferecidas: o backend resolve o prefixo (entre as contas do dono),
/// vincula e devolve o nome; a mensagem vira a confirmação, sem teclado.
pub async fn clique_conta(
    app: &App,
    chat: ChatId,
    msg: MessageId,
    tg: i64,
    id: &str,
    prefixo_conta: &str,
) -> Result<()> {
    match crate::api::escolher_conta_da_proposta(&app.http, &app.cfg, &tg.to_string(), id, prefixo_conta)
        .await
    {
        Ok(nome) if !nome.trim().is_empty() => {
            app.editar_html(chat, msg, &texto_conta_escolhida(&nome)).await
        }
        Ok(_) => {
            app.editar_html(chat, msg, "🏦 Conta vinculada ao lançamento.")
                .await
        }
        Err(e) => {
            tracing::error!("[mail-dinheiro] falha ao vincular a conta da proposta {id}: {e:#}");
            app.editar_html(
                chat,
                msg,
                "⚠️ Não deu para vincular a conta (talvez já tenha uma). Confira na aba Dinheiro.",
            )
            .await
        }
    }
}

// ── testes ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod testes {
    use super::*;
    use chrono::NaiveDate;

    const UUID: &str = "123e4567-e89b-12d3-a456-426614174000";

    fn proposta() -> PropostaDinheiro {
        PropostaDinheiro {
            id: UUID.into(),
            user_id: "95".into(),
            telegram_id: "2".into(),
            direcao: "saida".into(),
            meio: "pix".into(),
            valor_centavos: 4580,
            contraparte: "Loja <b>X</b> & Cia".into(),
            data: NaiveDate::from_ymd_opt(2026, 12, 14),
            ja_ocorreu: true,
            descricao: "  Pix enviado  pelo PicPay ".into(),
            confidence: 0.93,
            possivel_duplicata: false,
            subject: "Pagamento realizado via <Pix>".into(),
            from_email: "no-reply@picpay.com".into(),
            from_name: Some("PicPay".into()),
            account_label: "Pessoal & CIA".into(),
        }
    }

    #[test]
    fn callback_cabe_no_limite_e_vai_e_volta() {
        for a in [Acao::LancarPago, Acao::LancarPendente, Acao::Ignorar] {
            let d = callback_data(a, UUID);
            assert!(d.len() < 64, "{} bytes", d.len());
            assert_eq!(ler_callback(&d), Some((a, UUID)));
        }
    }

    #[test]
    fn callback_invalido_e_rejeitado() {
        assert_eq!(ler_callback("cancel"), None);
        assert_eq!(ler_callback("mm:x:abc"), None);
        assert_eq!(ler_callback("mm:p:"), None);
        assert_eq!(ler_callback("mm:p:../../admin"), None);
        assert_eq!(ler_callback("mm:p:abc?telegramId=9"), None);
        assert_eq!(ler_callback(&format!("mm:p:{}", "a".repeat(37))), None);
        // o prefixo das propostas de tarefa não é lido por aqui
        assert_eq!(ler_callback(&format!("ml:a:{UUID}")), None);
    }

    #[test]
    fn rota_e_status_por_acao() {
        assert_eq!(Acao::LancarPago.rota(), "approve");
        assert_eq!(Acao::LancarPago.status(), Some("paid"));
        assert_eq!(Acao::LancarPendente.rota(), "approve");
        assert_eq!(Acao::LancarPendente.status(), Some("pending"));
        assert_eq!(Acao::Ignorar.rota(), "dismiss");
        assert_eq!(Acao::Ignorar.status(), None);
    }

    #[test]
    fn valor_em_reais_com_separador_de_milhar() {
        assert_eq!(brl_centavos(4580), "R$ 45,80");
        assert_eq!(brl_centavos(1), "R$ 0,01");
        assert_eq!(brl_centavos(100), "R$ 1,00");
        assert_eq!(brl_centavos(123_456), "R$ 1.234,56");
        assert_eq!(brl_centavos(1_234_567_890), "R$ 12.345.678,90");
        assert_eq!(brl_centavos(-4580), "-R$ 45,80");
    }

    #[test]
    fn texto_escapa_dados_de_terceiros_e_mostra_saida() {
        let t = texto_da_proposta(&proposta());
        assert!(t.starts_with("🔴 <b>Saída · Pix</b>"), "{t}");
        assert!(t.contains("💰 <b>R$ 45,80</b>"), "{t}");
        assert!(t.contains("👤 para Loja &lt;b&gt;X&lt;/b&gt; &amp; Cia"), "{t}");
        assert!(t.contains("📅 14/12/2026"), "{t}");
        assert!(t.contains("Pix enviado pelo PicPay"), "{t}");
        assert!(t.contains("<i>Pagamento realizado via &lt;Pix&gt;</i>"), "{t}");
        assert!(t.contains("✉️ de: PicPay <code>no-reply@picpay.com</code>"), "{t}");
        assert!(t.contains("📥 Pessoal &amp; CIA · 🎯 93%"), "{t}");
        assert!(!t.contains("<b>X</b>") && !t.contains("<Pix>"), "{t}");
    }

    #[test]
    fn possivel_duplicata_avisa_em_vez_de_sumir() {
        let mut p = proposta();
        p.possivel_duplicata = true;
        let t = texto_da_proposta(&p);
        assert!(t.contains("⚠️ <b>Parece repetida</b>"), "{t}");
        // continua sendo uma proposta normal, com os mesmos botões
        assert_eq!(teclado_da_proposta(&p).inline_keyboard[0][0].text, "✅ Lançar (pago)");
        assert!(!texto_da_proposta(&proposta()).contains("Parece repetida"));
    }

    #[test]
    fn texto_de_entrada_futura_mostra_vencimento() {
        let mut p = proposta();
        (p.direcao, p.meio, p.ja_ocorreu) = ("entrada".into(), "boleto".into(), false);
        let t = texto_da_proposta(&p);
        assert!(t.starts_with("🟢 <b>Entrada · Boleto</b>"), "{t}");
        assert!(t.contains("👤 de Loja"), "{t}");
        assert!(t.contains("⏳ vence em 14/12/2026"), "{t}");
    }

    #[test]
    fn texto_sem_contraparte_data_nem_descricao() {
        let mut p = proposta();
        (p.contraparte, p.data, p.descricao, p.subject, p.from_email) =
            (" ".into(), None, String::new(), String::new(), String::new());
        let t = texto_da_proposta(&p);
        assert!(!t.contains("👤") && !t.contains("📅") && !t.contains("⏳"), "{t}");
        assert!(t.contains("(sem assunto)") && t.contains("(sem remetente)"), "{t}");
    }

    #[test]
    fn teclado_muda_conforme_ja_ocorreu() {
        let p = proposta();
        let k = teclado_da_proposta(&p);
        assert_eq!(k.inline_keyboard[0][0].text, "✅ Lançar (pago)");
        assert_eq!(k.inline_keyboard[0][1].text, "⏳ Lançar pendente");
        assert_eq!(k.inline_keyboard[1][0].text, "🚫 Ignorar");
        let mut futura = proposta();
        futura.ja_ocorreu = false;
        let k = teclado_da_proposta(&futura);
        assert_eq!(k.inline_keyboard[0][0].text, "✅ Lançar pendente");
        assert_eq!(k.inline_keyboard[0][1].text, "💸 Já paguei");
    }

    #[test]
    fn confirmacao_por_acao() {
        assert_eq!(
            texto_confirmado(Acao::LancarPago, Some("R$ 45,80"), None),
            "✅ Lançado como <b>pago</b> no financeiro: <b>R$ 45,80</b>"
        );
        assert_eq!(
            texto_confirmado(Acao::LancarPendente, None, None),
            "⏳ Lançado como <b>pendente</b> no financeiro"
        );
        assert_eq!(
            texto_confirmado(Acao::Ignorar, Some("x"), None),
            "🚫 Proposta ignorada."
        );
        // Conta casada aparece na confirmação (é o que o dono quer ver).
        assert_eq!(
            texto_confirmado(Acao::LancarPendente, Some("R$ 199,90"), Some("💳 Mercado Pago")),
            "⏳ Lançado como <b>pendente</b> no financeiro: <b>R$ 199,90</b>\n💳 Mercado Pago"
        );
        assert_eq!(
            texto_confirmado(Acao::LancarPago, None, Some("  ")),
            "✅ Lançado como <b>pago</b> no financeiro"
        );
    }

    #[test]
    fn callback_da_conta_cabe_no_limite_e_vai_e_volta() {
        let conta = "ec51ea3e-771d-4596-9236-d096bda9dc7b";
        let d = callback_conta(UUID, conta).expect("callback");
        assert!(d.len() <= 64, "{} bytes", d.len());
        let (proposta, prefixo) = ler_callback_conta(&d).expect("volta");
        assert_eq!(proposta, UUID);
        assert_eq!(prefixo, "ec51ea3e");
        // nada de id estranho virando callback
        assert!(callback_conta("nao-e-uuid", conta).is_none());
        assert!(callback_conta(UUID, "zzzz").is_none());
        // e nada de callback estranho virando ação
        assert_eq!(ler_callback_conta("mm:a:xx:yy"), None);
        assert_eq!(ler_callback_conta(&format!("mm:a:{}:../../x", "a".repeat(32))), None);
        assert_eq!(ler_callback_conta("mm:p:123"), None);
        // o leitor das ações não confunde o clique de conta com ação
        assert_eq!(ler_callback(&d), None);
    }

    #[test]
    fn teclado_de_contas_tem_uma_por_linha_com_icone() {
        let contas = vec![
            ContaEscolha { id: "ec51ea3e-771d-4596-9236-d096bda9dc7b".into(), nome: "Mercado Pago".into(), tipo: "credit_card".into() },
            ContaEscolha { id: "1be814fb-2073-4cc9-9179-22eb1fff1b3a".into(), nome: "Mercado Pago".into(), tipo: "checking".into() },
            ContaEscolha { id: "5ecf0b96-d3b6-4576-8a3d-af60c40e2363".into(), nome: "Dinheiro".into(), tipo: "cash".into() },
        ];
        let k = teclado_de_contas(UUID, &contas).expect("teclado");
        assert_eq!(k.inline_keyboard.len(), 3);
        assert_eq!(k.inline_keyboard[0][0].text, "💳 Mercado Pago");
        assert_eq!(k.inline_keyboard[1][0].text, "🏦 Mercado Pago");
        assert_eq!(k.inline_keyboard[2][0].text, "💵 Dinheiro");
        assert!(teclado_de_contas(UUID, &[]).is_none());
    }

    #[test]
    fn meio_desconhecido_nao_quebra() {
        assert_eq!(meio_legivel("cripto"), "Outro");
        assert_eq!(meio_legivel("debito_automatico"), "Débito automático");
    }
}
