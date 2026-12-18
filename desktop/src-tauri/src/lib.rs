//! App do Não Te Esquece para o Mac e o Windows (Tauri 2).
//!
//! Abre `naoteesquece.astralwavelabel.com` (o PWA de sempre, com login no LoginHUB) numa janela própria e a mantém
//! viva em segundo plano: fechar a janela só a esconde, o ícone da bandeja a reabre e o motor de sincronização do
//! PWA (JS, dentro do webview) segue puxando e-mails e mudanças, avisando por notificação nativa.
//!
//! Superfície exposta à página: UM comando, `notificar` (capabilities/principal.json, só para o endereço do app),
//! com título/corpo limitados e no máximo `notif::POR_MINUTO` por minuto. Nada de fs, shell ou opener.
//! A janela não navega para fora do Não Te Esquece e do cofre do LoginHUB: o resto (pagamento, link externo) abre
//! no navegador e janela solta é negada.
//!
//! Limites conhecidos do segundo plano:
//!  - macOS: sem janela visível o App Nap pode atrasar timers do webview. O push (SSE) acorda a rede, mas a
//!    garantia forte (NSProcessInfo.beginActivity) não foi ligada: não dá para validar a API do objc2 sem um Mac
//!    aqui. Se na prática atrasar, é o próximo passo.
//!  - A notificação nativa não tem clique no desktop (o plugin só entrega clique no mobile): abrir o app é pela
//!    bandeja ou pelo Dock.

mod notif;

use std::sync::Mutex;
use std::time::Instant;

#[cfg(target_os = "macos")]
use tauri::menu::{Menu, PredefinedMenuItem, Submenu};
#[cfg(target_os = "macos")]
use tauri::Wry;
use tauri::menu::{CheckMenuItem, MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{webview::NewWindowResponse, AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as _};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

const HOST_SISTEMA: &str = "naoteesquece.astralwavelabel.com";
/// O cofre do LoginHUB: "Entrar pelo cofre" sai do app, abre o cofre e volta assinado em /entrar. Se o cofre abrisse
/// no navegador, a janela do app ficaria esperando a volta para sempre.
const HOST_COFRE: &str = "loginhub.astralwavelabel.com";
/// Argumento da entrada automática no login: sobe escondido na bandeja.
const ARG_OCULTO: &str = "--oculto";

/// Injetado em toda página; só age no endereço do app. Contrato com o PWA: `window.__NTE_DESKTOP__`
/// (`versao`, `notificar(titulo, corpo)` -> Promise<boolean>, `ouvirSincronizar(cb)` -> função que desliga)
/// e o evento `nte-sincronizar` na janela, disparado por "Sincronizar agora" da bandeja.
fn script_ponte() -> String {
    format!(
        r#"(() => {{
  if (location.origin !== 'https://{HOST_SISTEMA}' || window.__NTE_DESKTOP__) return;
  const invocar = window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke;
  const ouvintes = new Set();
  window.addEventListener('nte-sincronizar', () => {{
    ouvintes.forEach((f) => {{ try {{ f(); }} catch (e) {{ /* ouvinte com defeito não derruba os outros */ }} }});
  }});
  Object.defineProperty(window, '__NTE_DESKTOP__', {{
    value: Object.freeze({{
      versao: '{versao}',
      notificar: (titulo, corpo) =>
        invocar ? invocar('notificar', {{ titulo: String(titulo ?? ''), corpo: String(corpo ?? '') }}).then(() => true, () => false) : Promise.resolve(false),
      ouvirSincronizar: (cb) => {{ ouvintes.add(cb); return () => ouvintes.delete(cb); }},
    }}),
  }});
}})();"#,
        versao = env!("CARGO_PKG_VERSION")
    )
}

/// Única porta da página para o sistema: mostra uma notificação nativa (limpa e limitada).
#[tauri::command]
fn notificar(app: AppHandle, limite: State<'_, Mutex<notif::Limitador>>, titulo: String, corpo: String) -> Result<(), String> {
    let Some((titulo, corpo)) = notif::preparar(&titulo, &corpo) else {
        return Err("notificação sem título".into());
    };
    if !limite.lock().map_err(|_| "limite indisponível")?.permitir(Instant::now()) {
        return Err("notificações demais por minuto".into());
    }
    app.notification().builder().title(titulo).body(corpo).show().map_err(|e| e.to_string())
}

fn mostrar_janela(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Pede ao PWA que sincronize agora (ele escuta `nte-sincronizar`). O webview escondido continua vivo.
fn sincronizar_agora(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.eval("window.dispatchEvent(new CustomEvent('nte-sincronizar'))");
    }
}

fn criar_bandeja(app: &tauri::App) -> tauri::Result<()> {
    let abrir = MenuItem::with_id(app, "abrir", "Abrir o Não Te Esquece", true, None::<&str>)?;
    let sincronizar = MenuItem::with_id(app, "sincronizar", "Sincronizar agora", true, None::<&str>)?;
    let ligado = app.autolaunch().is_enabled().unwrap_or(false);
    let iniciar = CheckMenuItem::with_id(app, "autostart", "Iniciar com o sistema", true, ligado, None::<&str>)?;
    let sair = MenuItem::with_id(app, "sair", "Sair", true, None::<&str>)?;
    let menu = MenuBuilder::new(app).items(&[&abrir, &sincronizar, &iniciar, &sair]).build()?;

    let mut bandeja = TrayIconBuilder::with_id("principal")
        .tooltip("Não Te Esquece")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, evento| match evento.id().as_ref() {
            "abrir" => mostrar_janela(app),
            "sincronizar" => sincronizar_agora(app),
            "autostart" => {
                let gerencia = app.autolaunch();
                let ok = if gerencia.is_enabled().unwrap_or(false) { gerencia.disable() } else { gerencia.enable() };
                if let Err(e) = ok {
                    eprintln!("autostart: {e}");
                }
                // A caixa reflete o estado real do sistema, não o clique.
                let _ = iniciar.set_checked(gerencia.is_enabled().unwrap_or(false));
            }
            "sair" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|bandeja, evento| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = evento {
                mostrar_janela(bandeja.app_handle());
            }
        });
    if let Some(icone) = app.default_window_icon() {
        bandeja = bandeja.icon(icone.clone());
    }
    bandeja.build(app)?;
    Ok(())
}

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

fn criar_janela_principal(app: &tauri::App, oculta: bool) -> tauri::Result<()> {
    let navegador = app.handle().clone();
    let navegador_nova = app.handle().clone();
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Não Te Esquece")
        .inner_size(1280.0, 840.0)
        .min_inner_size(420.0, 600.0)
        .visible(!oculta)
        .initialization_script(script_ponte())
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

/// Aberto pelo login do sistema (`--oculto`): sobe só na bandeja.
fn iniciou_oculto(args: &[String]) -> bool {
    args.iter().any(|a| a == ARG_OCULTO)
}

pub fn run() {
    let app = tauri::Builder::default()
        // Primeiro plugin: uma segunda abertura só mostra a janela que já existe.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| mostrar_janela(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![ARG_OCULTO])))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Mutex::new(notif::Limitador::default()))
        .invoke_handler(tauri::generate_handler![notificar])
        .on_window_event(|janela, evento| {
            // Fechar (X, ⌘W) só esconde: o webview segue vivo para a sincronização. Sair é pela bandeja ou ⌘Q.
            if let WindowEvent::CloseRequested { api, .. } = evento {
                api.prevent_close();
                let _ = janela.hide();
            }
        })
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_menu(criar_menu(app.handle())?)?;
            let args: Vec<String> = std::env::args().collect();
            criar_janela_principal(app, iniciou_oculto(&args))?;
            criar_bandeja(app)?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o app Não Te Esquece");

    app.run(|_app, _evento| {
        // Dock do Mac: clicar no ícone com a janela escondida a mostra de volta.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = _evento {
            mostrar_janela(_app);
        }
    });
}

#[cfg(test)]
mod testes {
    use super::{iniciou_oculto, navegacao_permitida, script_ponte};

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

    #[test]
    fn argumento_oculto_so_vale_exato() {
        assert!(iniciou_oculto(&["app".into(), "--oculto".into()]));
        assert!(!iniciou_oculto(&["app".into(), "--ocultar".into()]));
    }

    #[test]
    fn ponte_so_age_no_endereco_do_app_e_expoe_o_contrato() {
        let js = script_ponte();
        assert!(js.contains("location.origin !== 'https://naoteesquece.astralwavelabel.com'"));
        for parte in ["__NTE_DESKTOP__", "versao: '0.2.0'", "notificar", "ouvirSincronizar", "nte-sincronizar"] {
            assert!(js.contains(parte), "faltou {parte}");
        }
    }
}
