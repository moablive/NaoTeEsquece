//! Módulos contratados × o que cada botão e comando do bot faz.
//! `tarefas` cobre tarefas, agenda e kanban (um módulo só). A lista vem da tabela `user_modulos`.

use crate::money::ui;

pub const TAREFAS: &str = "tarefas";
pub const NOTAS: &str = "notas";
pub const EMAIL: &str = "email";
pub const DINHEIRO: &str = "dinheiro";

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
    if matches!(texto, "📧 Propostas de E-mail" | "📬 Novos E-mails") || matches!(comando, "/emails" | "/novos") {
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
    fn menu_principal_e_start_valem_para_todos() {
        assert_eq!(modulo_do_texto(ui::BTN_VOLTAR, "⬅️"), None);
        assert_eq!(modulo_do_texto("/start", "/start"), None);
        assert_eq!(modulo_do_texto("oi", "oi"), None);
    }
}
