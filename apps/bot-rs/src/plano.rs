//! Módulos contratados × o que cada botão e comando do bot faz.
//! `tarefas` cobre tarefas, agenda e kanban (um módulo só). A lista vem da tabela `user_modulos`.

use teloxide::types::{KeyboardButton, KeyboardMarkup};

use crate::money::ui;

pub const TAREFAS: &str = "tarefas";
pub const NOTAS: &str = "notas";
pub const EMAIL: &str = "email";
pub const DINHEIRO: &str = "dinheiro";

/// Primeiro botão do menu principal: login, vínculo e situação da assinatura. Vale para qualquer conta.
pub const BTN_CONTA: &str = "👤 Minha Conta";
pub const BTN_TAREFAS: &str = "📋 Tarefas";
pub const BTN_NOTAS: &str = "🗒️ Notas";
pub const BTN_EMAIL: &str = "📧 E-mail";
pub const BTN_VOLTAR: &str = ui::BTN_VOLTAR;

/// O texto é um botão de navegação (entrar num módulo, voltar, conta)? Quem está num fluxo o abandona ao tocar nele.
pub fn eh_navegacao(texto: &str) -> bool {
    matches!(texto, BTN_CONTA | BTN_TAREFAS | BTN_NOTAS | BTN_EMAIL | BTN_VOLTAR) || texto == ui::BTN_DINHEIRO
}

fn linhas_de_dois(botoes: Vec<&str>) -> Vec<Vec<KeyboardButton>> {
    botoes.chunks(2).map(|par| par.iter().map(|b| KeyboardButton::new(*b)).collect()).collect()
}

fn teclado(linhas: Vec<Vec<KeyboardButton>>) -> KeyboardMarkup {
    // persistente: o teclado fica sempre aberto, não recolhe ao digitar.
    KeyboardMarkup::new(linhas).resize_keyboard().persistent()
}

/// Menu principal: Minha Conta primeiro, depois um botão por módulo contratado.
pub fn menu_principal(modulos: &[String], casa: Option<&str>) -> KeyboardMarkup {
    let mut linhas = vec![vec![KeyboardButton::new(BTN_CONTA)]];
    let mut entradas = Vec::new();
    if tem(modulos, TAREFAS) {
        entradas.push(BTN_TAREFAS);
    }
    if tem(modulos, NOTAS) {
        entradas.push(BTN_NOTAS);
    }
    if tem(modulos, EMAIL) {
        entradas.push(BTN_EMAIL);
    }
    if tem(modulos, DINHEIRO) {
        entradas.push(ui::BTN_DINHEIRO);
    }
    linhas.extend(linhas_de_dois(entradas));
    if let Some(c) = casa {
        linhas.push(vec![KeyboardButton::new(c)]);
    }
    teclado(linhas)
}

/// Teclado de um módulo (o do Dinheiro mora em `money::ui`). `None` = módulo sem submenu próprio.
pub fn menu_do_modulo(modulo: &str) -> Option<KeyboardMarkup> {
    let botoes = match modulo {
        TAREFAS => vec![
            "📋 Listar Tarefas",
            "📂 Minhas Listas",
            "📝 Adicionar Tarefa",
            "✅ Concluir Tarefa",
            "❌ Remover Tarefa",
            "📁 Nova Lista",
            "🎤 Reunião por Áudio",
        ],
        NOTAS => vec!["📝 Minhas Notas", "🗂️ Meus Workspaces"],
        EMAIL => vec!["📬 Novos E-mails", "📥 Todos os E-mails", "📧 Propostas de E-mail"],
        _ => return None,
    };
    let mut linhas = linhas_de_dois(botoes);
    linhas.push(vec![KeyboardButton::new(BTN_VOLTAR)]);
    Some(teclado(linhas))
}

pub fn boas_vindas_do_modulo(modulo: &str) -> &'static str {
    match modulo {
        TAREFAS => "📋 <b>Tarefas</b>\n\nO que deseja fazer? Também vale o áudio direto no chat.",
        NOTAS => "🗒️ <b>Notas</b>\n\nEscolha abaixo. Para criar ou buscar, escreva <code>/nota texto</code> ou <code>/buscar termo</code>.",
        EMAIL => "📧 <b>E-mail</b>\n\nO que deseja ver?",
        _ => "",
    }
}

/// Texto da "Minha Conta": vínculo, módulos e validade.
pub fn texto_da_conta(c: &crate::db::Conta, nome: Option<&str>, agora: chrono::DateTime<chrono::Utc>) -> String {
    let brasil = chrono::FixedOffset::west_opt(3 * 3600).expect("fuso");
    let data = |d: chrono::DateTime<chrono::Utc>| d.with_timezone(&brasil).format("%d/%m/%Y").to_string();
    let vigente = c.ativo && c.ate.is_none_or(|a| a > agora);
    let modulos = if c.modulos.is_empty() {
        "nenhum".to_string()
    } else {
        c.modulos.iter().map(|m| nome_do_modulo(m)).collect::<Vec<_>>().join(" + ")
    };
    let situacao = match (vigente, c.ate) {
        (true, Some(a)) => format!("✅ Ativo, válido até <b>{}</b>", data(a)),
        (true, None) if c.origem == "legado" => "✅ Ativo, sem prazo (conta antiga)".to_string(),
        (true, None) => "✅ Ativo, sem prazo".to_string(),
        (false, Some(a)) if c.ativo => format!("🔒 Vencido em <b>{}</b>", data(a)),
        _ => "🔒 Sem plano ativo".to_string(),
    };
    let saudacao = nome.map_or_else(String::new, |n| format!("Olá, <b>{n}</b>.\n"));
    let rodape = if vigente {
        "Para trocar de plano ou cancelar, abra o app em Configurações → Meu plano."
    } else {
        "Para voltar a usar, escolha um plano."
    };
    format!(
        "👤 <b>Minha conta</b>\n{saudacao}Telegram vinculado ✅\n\nPlano: <b>{modulos}</b>\nSituação: {situacao}\n\n<i>{rodape}</i>"
    )
}

const COMANDOS_DO_DINHEIRO: [&str; 14] = [
    "dinheiro",
    "registrar",
    "comprovante",
    "anexar",
    "categoria",
    "trocar",
    "voz",
    "dashboard",
    "cartoes",
    "saldos",
    "vencimentos",
    "relatorios",
    "relatorio",
    "emprestimos",
];

/// Módulo que o botão ou comando exige; `None` = vale para qualquer conta ativa (start, menu principal).
pub fn modulo_do_texto(texto: &str, comando: &str) -> Option<&'static str> {
    match texto {
        BTN_TAREFAS => return Some(TAREFAS),
        BTN_NOTAS => return Some(NOTAS),
        BTN_EMAIL => return Some(EMAIL),
        _ => {}
    }
    if matches!(
        texto,
        "✅ Concluir Tarefa"
            | "📋 Listar Tarefas"
            | "📂 Minhas Listas"
            | "📁 Nova Lista"
            | "📝 Adicionar Tarefa"
            | "❌ Remover Tarefa"
            | "🎤 Reunião por Áudio"
    ) || matches!(comando, "/list" | "/add" | "/remove" | "/reuniao")
    {
        return Some(TAREFAS);
    }
    if matches!(texto, "📝 Minhas Notas" | "🗂️ Meus Workspaces") || matches!(comando, "/notas" | "/workspaces" | "/nota" | "/buscar")
    {
        return Some(NOTAS);
    }
    if matches!(texto, "📧 Propostas de E-mail" | "📬 Novos E-mails" | "📥 Todos os E-mails") || matches!(comando, "/emails" | "/novos" | "/todos") {
        return Some(EMAIL);
    }
    let eh_comando_do_dinheiro =
        comando.strip_prefix('/').is_some_and(|c| COMANDOS_DO_DINHEIRO.contains(&c.split('@').next().unwrap_or(c)));
    if (ui::eh_botao_do_menu(texto) && texto != ui::BTN_VOLTAR) || eh_comando_do_dinheiro {
        return Some(DINHEIRO);
    }
    None
}

pub fn tem(modulos: &[String], modulo: &str) -> bool {
    modulos.iter().any(|m| m == modulo)
}

pub fn nome_do_modulo(modulo: &str) -> &'static str {
    match modulo {
        TAREFAS => "Tarefas e Agenda",
        NOTAS => "Notas",
        EMAIL => "E-mail",
        DINHEIRO => "Dinheiro",
        _ => "este recurso",
    }
}

pub const AVISO_SEM_PLANO: &str = "🔒 <b>Sua conta não tem um plano ativo.</b>\n\n\
     Veja os planos em <b>https://naoteesquece.astralwavelabel.com/assine</b>.";

pub fn aviso_sem_modulo(modulo: &str) -> String {
    format!(
        "🔒 <b>{}</b> não está no seu plano.\n\nContrate em <b>https://naoteesquece.astralwavelabel.com/assine</b>.",
        nome_do_modulo(modulo)
    )
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cada_botao_cai_no_seu_modulo() {
        assert_eq!(modulo_do_texto("📋 Listar Tarefas", "📋"), Some(TAREFAS));
        assert_eq!(modulo_do_texto("/add x", "/add"), Some(TAREFAS));
        assert_eq!(modulo_do_texto("📝 Minhas Notas", "📝"), Some(NOTAS));
        assert_eq!(modulo_do_texto("/buscar abc", "/buscar"), Some(NOTAS));
        assert_eq!(modulo_do_texto("📬 Novos E-mails", "📬"), Some(EMAIL));
        assert_eq!(modulo_do_texto(ui::BTN_DINHEIRO, "💰"), Some(DINHEIRO));
        assert_eq!(modulo_do_texto("/saldos", "/saldos"), Some(DINHEIRO));
        assert_eq!(modulo_do_texto("/saldos@meubot", "/saldos@meubot"), Some(DINHEIRO));
    }

    #[test]
    fn texto_da_conta_mostra_plano_e_validade() {
        use chrono::TimeZone;
        let agora = chrono::Utc.with_ymd_and_hms(2026, 12, 8, 12, 0, 0).unwrap();
        let mut c = crate::db::Conta {
            id: 1,
            modulos: vec!["tarefas".into(), "notas".into()],
            ativo: true,
            ate: Some(chrono::Utc.with_ymd_and_hms(2027, 1, 10, 15, 0, 0).unwrap()),
            origem: "hub".into(),
        };
        let t = texto_da_conta(&c, Some("Ana"), agora);
        assert!(t.contains("Tarefas e Agenda + Notas") && t.contains("10/01/2027") && t.contains("Olá, <b>Ana</b>"));
        c.ate = Some(chrono::Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap());
        assert!(texto_da_conta(&c, None, agora).contains("Vencido em"));
        c.ate = None;
        c.origem = "legado".into();
        assert!(texto_da_conta(&c, None, agora).contains("sem prazo"));
        c.ativo = false;
        c.modulos.clear();
        assert!(texto_da_conta(&c, None, agora).contains("Sem plano ativo"));
    }

    fn textos(k: &KeyboardMarkup) -> Vec<String> {
        k.keyboard.iter().flatten().map(|b| b.text.clone()).collect()
    }

    #[test]
    fn menu_principal_comeca_pela_conta_e_so_tem_os_modulos_contratados() {
        let todos: Vec<String> = ["tarefas", "notas", "email", "dinheiro"].map(String::from).to_vec();
        assert_eq!(
            textos(&menu_principal(&todos, None)),
            [BTN_CONTA, BTN_TAREFAS, BTN_NOTAS, BTN_EMAIL, ui::BTN_DINHEIRO]
        );
        let so_notas = vec!["notas".to_string()];
        assert_eq!(textos(&menu_principal(&so_notas, None)), [BTN_CONTA, BTN_NOTAS]);
        assert_eq!(textos(&menu_principal(&[], None)), [BTN_CONTA]);
    }

    #[test]
    fn cada_modulo_tem_teclado_com_volta() {
        for m in [TAREFAS, NOTAS, EMAIL] {
            let t = textos(&menu_do_modulo(m).unwrap());
            assert_eq!(t.last().map(String::as_str), Some(BTN_VOLTAR));
        }
        assert!(menu_do_modulo(DINHEIRO).is_none());
    }

    #[test]
    fn botoes_de_navegacao_caem_no_modulo() {
        assert_eq!(modulo_do_texto(BTN_TAREFAS, BTN_TAREFAS), Some(TAREFAS));
        assert_eq!(modulo_do_texto(BTN_NOTAS, BTN_NOTAS), Some(NOTAS));
        assert_eq!(modulo_do_texto(BTN_EMAIL, BTN_EMAIL), Some(EMAIL));
        assert_eq!(modulo_do_texto(BTN_CONTA, BTN_CONTA), None);
        assert!(eh_navegacao(BTN_CONTA) && eh_navegacao(BTN_VOLTAR));
    }

    #[test]
    fn menu_principal_e_start_valem_para_todos() {
        assert_eq!(modulo_do_texto(ui::BTN_VOLTAR, "⬅️"), None);
        assert_eq!(modulo_do_texto("/start", "/start"), None);
        assert_eq!(modulo_do_texto("oi", "oi"), None);
    }
}
