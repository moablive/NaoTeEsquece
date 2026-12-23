//! Casamento entre a movimentação vinda de e-mail e a conta/cartão do dono.
//!
//! A regra é conservadora de propósito: só vincula quando a correspondência é **inequívoca**
//! (uma única conta do tipo esperado bate com a instituição do e-mail). Sem isso o lançamento
//! nasce sem conta — adivinhar conta estraga saldo, e saldo errado é pior do que saldo em branco.
//!
//! O texto do e-mail é dado NÃO confiável: nada daqui vira SQL dinâmico nem instrução; o nome
//! da conta é comparado em memória, com normalização, contra a lista de contas do próprio dono.

use sqlx::PgExecutor;
use uuid::Uuid;

/// Conta do dono considerada no casamento.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ContaDoDono {
    pub id: Uuid,
    pub name: String,
    #[sqlx(rename = "tipo")]
    pub tipo: String,
}

/// O que a aprovação deve fazer com conta/cartão.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Vinculo {
    /// Conta a gravar em `account_id` (None = lançamento sem conta).
    pub account_id: Option<Uuid>,
    /// Nome da conta/cartão casado (para descrição e log), mesmo quando não vira `account_id`.
    pub nome: Option<String>,
    /// É a fatura de um cartão (pagamento de fatura, não compra).
    pub fatura_de_cartao: bool,
}

/// Minúsculas, sem acento, só letra/dígito/espaço, espaços colapsados.
pub fn normalizar(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut espaco = false;
    for bruto in s.to_lowercase().chars() {
        let ch = match bruto {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            outro => outro,
        };
        if ch.is_ascii_alphanumeric() {
            if espaco && !out.is_empty() {
                out.push(' ');
            }
            espaco = false;
            out.push(ch);
        } else {
            espaco = true;
        }
    }
    out
}

/// Tipos de conta aceitáveis para o meio de pagamento. Vazio = meio ambíguo (boleto/outro):
/// o boleto é emitido por quem cobra, não pelo banco que paga, então não há o que casar.
///
/// Pix/TED/débito aceita o conjunto todo de contas de saldo — carteira digital costuma estar
/// cadastrada como `cash` ou `savings`, e exigir `checking` deixava PicPay/Mercado Pago de fora.
/// A exigência de "uma só" vale para o conjunto inteiro, não por tipo.
fn tipos_esperados(meio: &str) -> &'static [&'static str] {
    match meio {
        "cartao_credito" => &["credit_card"],
        "pix" | "transferencia" | "cartao_debito" | "debito_automatico" => {
            &["checking", "savings", "cash"]
        }
        _ => &[],
    }
}

/// Nome provável da instituição a partir do endereço do remetente
/// (`nao-responder@mercadopago.com.br` → `mercadopago`).
pub fn instituicao_do_email(from_email: &str) -> Option<String> {
    let dominio = from_email.rsplit_once('@')?.1.trim().to_lowercase();
    let partes: Vec<&str> = dominio
        .split('.')
        .filter(|p| !p.is_empty() && !["com", "br", "net", "org", "www", "email", "mail"].contains(p))
        .collect();
    // O rótulo registrável é o último que sobra (`mercadopago` em mercadopago.com.br).
    partes.last().map(|s| normalizar(s)).filter(|s| s.len() >= 3)
}

/// Os dois textos falam da mesma instituição?
///
/// Nada de "um contém o outro": isso casava conta chamada "Pago" com `mercadopago` e, com piso de
/// 3 letras, deixava "C6", "BB" e "XP" de fora para sempre. A regra é **igualdade** (ignorando
/// espaços, para "mercado pago" = "mercadopago") ou **começo de palavra** do nome da conta dentro
/// do candidato — "nubank" casa "Nubank Ultravioleta", mas "Pago" não casa "mercadopago".
fn casa(nome_conta: &str, candidato: &str) -> bool {
    let (a, b) = (normalizar(nome_conta), normalizar(candidato));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (a_sem, b_sem) = (a.replace(' ', ""), b.replace(' ', ""));
    if a_sem == b_sem {
        return true;
    }
    // Começo de palavra, dos dois lados, e só com nome de 3+ letras (senão "BB" casaria qualquer
    // palavra começada em "bb" dentro de um assunto grande).
    if a_sem.len() < 3 || b_sem.len() < 3 {
        return false;
    }
    comeca_palavra(&b, &a_sem) || comeca_palavra(&a, &b_sem)
}

/// `agulha` é o começo de alguma palavra de `texto` (ambos já normalizados)?
fn comeca_palavra(texto: &str, agulha: &str) -> bool {
    texto
        .split(' ')
        .any(|palavra| palavra.len() >= agulha.len() && palavra.starts_with(agulha))
}

/// Contas do dono (todas, inclusive cartão), na ordem de criação.
pub async fn contas_do_dono<'e, E: PgExecutor<'e>>(
    ex: E,
    loginhub_id: i32,
) -> sqlx::Result<Vec<ContaDoDono>> {
    sqlx::query_as::<_, ContaDoDono>(
        "select id, name, type::text as tipo from money_accounts where loginhub_id = $1 order by created_at, id",
    )
    .bind(loginhub_id)
    .fetch_all(ex)
    .await
}

/// O e-mail fala da **fatura** de um cartão (e não de uma compra)?
pub fn parece_fatura(meio: &str, assunto: &str, descricao: &str) -> bool {
    if meio != "cartao_credito" {
        return false;
    }
    let texto = normalizar(&format!("{assunto} {descricao}"));
    texto.contains("fatura") || texto.contains("invoice")
}

/// Decide conta/cartão para uma proposta de e-mail. Nunca estoura: sem casamento claro devolve
/// `Vinculo::default()` (sem conta), que é o estado seguro.
pub fn decidir(
    contas: &[ContaDoDono],
    meio: &str,
    contraparte: &str,
    from_email: &str,
    assunto: &str,
    descricao: &str,
) -> Vinculo {
    let fatura = parece_fatura(meio, assunto, descricao);
    let tipos = tipos_esperados(meio);
    if tipos.is_empty() {
        return Vinculo {
            account_id: None,
            nome: None,
            fatura_de_cartao: fatura,
        };
    }
    // Candidatos: a contraparte que o modelo extraiu e o domínio de quem mandou o e-mail.
    let mut candidatos: Vec<String> = Vec::new();
    let cp = contraparte.trim();
    if !cp.is_empty() {
        candidatos.push(cp.to_string());
    }
    if let Some(inst) = instituicao_do_email(from_email) {
        candidatos.push(inst);
    }
    let mut achadas: Vec<&ContaDoDono> = contas
        .iter()
        .filter(|c| tipos.contains(&c.tipo.as_str()))
        .filter(|c| candidatos.iter().any(|cand| casa(&c.name, cand)))
        .collect();
    achadas.sort_by_key(|c| c.id);
    // Mais de uma conta do mesmo tipo com o mesmo nome (pessoal e da empresa, por exemplo):
    // ambíguo, e o dono escolhe. Dinheiro não aceita chute.
    if achadas.len() != 1 {
        return Vinculo {
            account_id: None,
            nome: (achadas.len() > 1).then(|| achadas[0].name.clone()),
            fatura_de_cartao: fatura,
        };
    }
    let conta = achadas[0];
    Vinculo {
        account_id: Some(conta.id),
        nome: Some(conta.name.clone()),
        fatura_de_cartao: fatura,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conta(nome: &str, tipo: &str) -> ContaDoDono {
        ContaDoDono {
            id: Uuid::new_v4(),
            name: nome.into(),
            tipo: tipo.into(),
        }
    }

    fn carteira() -> Vec<ContaDoDono> {
        vec![
            conta("Dinheiro", "cash"),
            conta("Mercado Pago", "checking"),
            conta("PicPay", "checking"),
            conta("Mercado Pago", "credit_card"),
            conta("PicPay", "credit_card"),
        ]
    }

    #[test]
    fn normaliza_tira_acento_e_pontuacao() {
        assert_eq!(normalizar("Mercado Pago!"), "mercado pago");
        assert_eq!(normalizar("CARTÃO · Crédito"), "cartao credito");
        assert_eq!(normalizar("  a  b  "), "a b");
        assert_eq!(normalizar("—"), "");
    }

    #[test]
    fn instituicao_sai_do_dominio() {
        assert_eq!(
            instituicao_do_email("nao-responder@mercadopago.com.br").as_deref(),
            Some("mercadopago")
        );
        assert_eq!(
            instituicao_do_email("no-reply@picpay.com").as_deref(),
            Some("picpay")
        );
        assert_eq!(instituicao_do_email("sem-arroba").as_deref(), None);
        assert_eq!(instituicao_do_email("a@b.com").as_deref(), None);
    }

    #[test]
    fn fatura_de_cartao_so_com_cartao_de_credito() {
        assert!(parece_fatura(
            "cartao_credito",
            "A fatura de dezembro do seu cartão venceu",
            ""
        ));
        assert!(parece_fatura("cartao_credito", "", "Fatura de cartão vencida"));
        assert!(!parece_fatura("cartao_credito", "Compra aprovada", "Compra no débito"));
        assert!(!parece_fatura("pix", "Fatura", "Fatura"));
    }

    #[test]
    fn fatura_do_mercado_pago_casa_com_o_cartao() {
        let contas = carteira();
        let v = decidir(
            &contas,
            "cartao_credito",
            "Mercado Pago",
            "nao-responder@mercadopago.com.br",
            "A fatura de dezembro do seu cartão de crédito venceu dia 21/dezembro",
            "Fatura de cartão de crédito vencida",
        );
        let cartao = contas
            .iter()
            .find(|c| c.name == "Mercado Pago" && c.tipo == "credit_card")
            .expect("cartão");
        assert!(v.fatura_de_cartao);
        assert_eq!(v.nome.as_deref(), Some("Mercado Pago"));
        assert_eq!(v.account_id, Some(cartao.id), "o cartão, não a conta corrente");
    }

    #[test]
    fn pix_casa_com_a_conta_corrente_do_banco_que_avisou() {
        let contas = carteira();
        let v = decidir(
            &contas,
            "pix",
            "Guilherme Ferraz Bonato",
            "no-reply@picpay.com",
            "Pagamento realizado via Pix",
            "Pix enviado pelo PicPay",
        );
        let picpay = contas
            .iter()
            .find(|c| c.name == "PicPay" && c.tipo == "checking")
            .expect("conta");
        assert_eq!(v.account_id, Some(picpay.id));
        assert!(!v.fatura_de_cartao);
    }

    #[test]
    fn boleto_e_meio_ambiguo_e_nao_vincula() {
        let v = decidir(
            &carteira(),
            "boleto",
            "Enel",
            "cobranca@enel.com.br",
            "Sua conta de luz",
            "Boleto de energia",
        );
        assert_eq!(v, Vinculo::default());
    }

    #[test]
    fn duas_contas_com_o_mesmo_nome_ficam_sem_vinculo() {
        let mut contas = carteira();
        contas.push(conta("Mercado Pago", "checking"));
        let v = decidir(
            &contas,
            "pix",
            "Mercado Pago",
            "nao-responder@mercadopago.com.br",
            "Pix recebido",
            "",
        );
        assert_eq!(v.account_id, None, "ambíguo não vincula");
        assert_eq!(v.nome.as_deref(), Some("Mercado Pago"));
    }

    #[test]
    fn casa_por_nome_inteiro_ou_comeco_de_palavra() {
        assert!(casa("Mercado Pago", "mercadopago"), "espaço não conta");
        assert!(casa("Nubank", "Nubank Ultravioleta"), "começo de palavra");
        assert!(casa("C6", "C6"), "nome curto casa por igualdade");
        assert!(casa("BB", "bb"), "BB não pode ficar de fora");
        // o que a continência quebrava:
        assert!(!casa("Pago", "mercadopago"), "'Pago' não é o Mercado Pago");
        // Começo de palavra vale nos dois sentidos (é o que faz "Nubank" casar "Nubank Gold");
        // o que não vale é pedaço do MEIO da palavra.
        assert!(casa("Pic", "picpay"), "começo de palavra, aceito");
        assert!(!casa("Pay", "picpay"), "fim de palavra não casa");
        assert!(!casa("BB", "Bbom Cartões"), "nome de 2 letras não vira prefixo solto");
        assert!(!casa("", "picpay"));
    }

    /// Carteira digital cadastrada como `cash`/`savings` também casa — era o caso do PicPay.
    #[test]
    fn pix_casa_carteira_cadastrada_como_dinheiro_ou_poupanca() {
        let contas = vec![conta("PicPay", "cash"), conta("Itaú", "checking")];
        let v = decidir(&contas, "pix", "PicPay", "no-reply@picpay.com", "Pix", "");
        assert_eq!(v.account_id, Some(contas[0].id));

        let contas = vec![conta("PicPay", "savings"), conta("Itaú", "checking")];
        let v = decidir(&contas, "pix", "PicPay", "no-reply@picpay.com", "Pix", "");
        assert_eq!(v.account_id, Some(contas[0].id));
    }

    /// Mesmo nome em `checking` e `cash`: ambíguo para o conjunto todo, não vincula.
    #[test]
    fn mesma_instituicao_em_dois_tipos_de_saldo_e_ambiguo() {
        let contas = vec![conta("PicPay", "checking"), conta("PicPay", "cash")];
        let v = decidir(&contas, "pix", "PicPay", "no-reply@picpay.com", "Pix", "");
        assert_eq!(v.account_id, None);
    }

    /// Boleto não casa conta, mas a classificação de fatura não pode se perder no caminho.
    #[test]
    fn meio_ambiguo_preserva_a_marca_de_fatura() {
        let v = decidir(&carteira(), "boleto", "Enel", "a@enel.com.br", "Fatura", "Fatura");
        assert_eq!(v.account_id, None);
        assert!(!v.fatura_de_cartao, "boleto não é fatura de cartão");
    }

    #[test]
    fn instituicao_desconhecida_nao_vincula() {
        let v = decidir(
            &carteira(),
            "pix",
            "Banco Que Nao Tenho",
            "aviso@bancoquenaotenho.com.br",
            "Pix recebido",
            "",
        );
        assert_eq!(v.account_id, None);
        assert_eq!(v.nome, None);
    }
}
