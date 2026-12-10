//! App do Não Te Esquece para o Mac e o Windows (Tauri 2).
//!
//! É só uma janela: abre `naoteesquece.astralwavelabel.com` (o PWA de sempre, com login no LoginHUB) e não expõe
//! comando nenhum do sistema à página — sem `invoke_handler`, sem capability. A janela não navega para fora do
//! Não Te Esquece e do cofre do LoginHUB: o resto (pagamento, link externo) abre no navegador e janela solta é negada.

#[cfg(target_os = "macos")]
use tauri::menu::{Menu, PredefinedMenuItem, Submenu};
#[cfg(target_os = "macos")]
use tauri::Wry;
use tauri::{webview::NewWindowResponse, AppHandle, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt;

const HOST_SISTEMA: &str = "naoteesquece.astralwavelabel.com";
/// O cofre do LoginHUB: "Entrar pelo cofre" sai do app, abre o cofre e volta assinado em /entrar. Se o cofre abrisse
/// no navegador, a janela do app ficaria esperando a volta para sempre.
const HOST_COFRE: &str = "loginhub.astralwavelabel.com";

/// Página local (desktop/fallback) ou o próprio Não Te Esquece: o resto não abre dentro da janela.
fn navegacao_permitida(url: &url::Url) -> bool {
    match url.scheme() {
        "https" => matches!(url.host_str(), Some(h) if h == HOST_SISTEMA || h == HOST_COFRE),
        // Página local do app: tauri://localhost (macOS/Linux) e http://tauri.localhost (Windows).
        "tauri" => url.host_str() == Some("localhost"),
        "http" => url.host_str() == Some("tauri.localhost"),
        "about" | "blob" | "data" => true,
        _ => false,
    }
}

/// Endereço de verdade vai para o navegador; o que não é web (file:, javascript:…) é descartado.
fn abrir_fora(app: &AppHandle, url: &url::Url) {
    if matches!(url.scheme(), "https" | "http" | "mailto" | "tel") {
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
    }
}

/// Mac: sem menu o ⌘C/⌘V/⌘Q não funcionam numa janela Tauri.
#[cfg(target_os = "macos")]
fn criar_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let app_menu = Submenu::with_items(
        app,
        "Não Te Esquece",
        true,
        &[
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    let editar = Submenu::with_items(
        app,
        "Editar",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let janela = Submenu::with_items(
        app,
        "Janela",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::fullscreen(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    Menu::with_items(app, &[&app_menu, &editar, &janela])
}

fn criar_janela_principal(app: &tauri::App) -> tauri::Result<()> {
    let navegador = app.handle().clone();
    let navegador_nova = app.handle().clone();
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Não Te Esquece")
        .inner_size(1280.0, 840.0)
        .min_inner_size(420.0, 600.0)
        .on_navigation(move |url| {
            if navegacao_permitida(url) {
                return true;
            }
            abrir_fora(&navegador, url);
            false
        })
        .on_new_window(move |url, _recursos| {
            // `target=_blank` e `window.open`: nada de janela solta com o app dentro.
            abrir_fora(&navegador_nova, &url);
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_menu(criar_menu(app.handle())?)?;
            criar_janela_principal(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("erro ao iniciar o app Não Te Esquece");
}

#[cfg(test)]
mod testes {
    use super::navegacao_permitida;

    fn pode(u: &str) -> bool {
        navegacao_permitida(&url::Url::parse(u).unwrap())
    }

    #[test]
    fn so_o_naoteesquece_e_a_pagina_local_abrem_na_janela() {
        assert!(pode("https://naoteesquece.astralwavelabel.com/"));
        assert!(pode("https://naoteesquece.astralwavelabel.com/login?x=1"));
        assert!(pode("tauri://localhost/index.html"));
        assert!(pode("http://tauri.localhost/index.html"));
        assert!(!pode("https://naoteesquece.astralwavelabel.com.golpe.com/"));
        assert!(!pode("http://naoteesquece.astralwavelabel.com/"));
        assert!(pode("https://loginhub.astralwavelabel.com/cofre/entrar?x=1"));
        assert!(!pode("https://loginhub.astralwavelabel.com.golpe.com/"));
        assert!(!pode("https://accounts.google.com/o/oauth2"));
        assert!(!pode("file:///etc/passwd"));
        assert!(!pode("javascript:alert(1)"));
    }
}
