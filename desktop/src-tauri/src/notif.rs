//! Regras puras das notificações pedidas pela página (sem Tauri, para testar sem o runtime).
//! A página é conteúdo remoto: o que ela manda é limitado em tamanho e frequência e limpo de caracteres de controle.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const TITULO_MAX: usize = 80;
pub const CORPO_MAX: usize = 240;
/// Notificações por minuto: acima disso o resto é descartado (página com defeito não inunda a tela).
pub const POR_MINUTO: usize = 6;
const JANELA: Duration = Duration::from_secs(60);

/// Tira caracteres de controle (inclusive quebras de linha), colapsa espaços e corta em `max` caracteres.
pub fn sanear(texto: &str, max: usize) -> String {
    let limpo: String = texto.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let junto = limpo.split_whitespace().collect::<Vec<_>>().join(" ");
    if junto.chars().count() <= max {
        return junto;
    }
    let mut cortado: String = junto.chars().take(max.saturating_sub(1)).collect();
    cortado.push('…');
    cortado
}

#[derive(Default)]
pub struct Limitador {
    envios: VecDeque<Instant>,
}

impl Limitador {
    /// `true` se pode notificar agora (e registra o envio).
    pub fn permitir(&mut self, agora: Instant) -> bool {
        while self.envios.front().is_some_and(|t| agora.duration_since(*t) >= JANELA) {
            self.envios.pop_front();
        }
        if self.envios.len() >= POR_MINUTO {
            return false;
        }
        self.envios.push_back(agora);
        true
    }
}

/// Título e corpo prontos para mostrar, ou `None` se não há o que mostrar (título vazio).
pub fn preparar(titulo: &str, corpo: &str) -> Option<(String, String)> {
    let titulo = sanear(titulo, TITULO_MAX);
    if titulo.is_empty() {
        return None;
    }
    Some((titulo, sanear(corpo, CORPO_MAX)))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sanear_limpa_controle_e_corta() {
        assert_eq!(sanear("  olá\n\tmundo\u{0007}  ", 50), "olá mundo");
        assert_eq!(sanear("abcdef", 4), "abc…");
        assert_eq!(sanear("ação", 4), "ação");
        assert_eq!(sanear("\u{202e}x", 10).chars().count(), 2, "só controle ASCII/C1 sai; a limpeza de bidi fica por conta do SO");
    }

    #[test]
    fn titulo_vazio_nao_notifica() {
        assert!(preparar("  \n ", "corpo").is_none());
        assert_eq!(preparar("Oi", "").unwrap(), ("Oi".into(), String::new()));
        let (t, c) = preparar(&"t".repeat(500), &"c".repeat(500)).unwrap();
        assert_eq!((t.chars().count(), c.chars().count()), (TITULO_MAX, CORPO_MAX));
    }

    #[test]
    fn limitador_segura_o_excesso_e_libera_depois_de_um_minuto() {
        let mut l = Limitador::default();
        let t0 = Instant::now();
        for _ in 0..POR_MINUTO {
            assert!(l.permitir(t0));
        }
        assert!(!l.permitir(t0 + Duration::from_secs(30)));
        assert!(l.permitir(t0 + Duration::from_secs(61)));
    }
}
