//! Okno główne. Zamknięcie okna niszczy WebView (oszczędność RAM),
//! a aplikacja dalej działa w zasobniku. Ponowne otwarcie tworzy okno od nowa.

use tauri::{AppHandle, Manager, WebviewWindowBuilder};

pub const MAIN: &str = "main";

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let Some(cfg) = app.config().app.windows.iter().find(|w| w.label == MAIN).cloned() else { return };
    match WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.visible(true).focused(true).build()) {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => log::error!("nie udało się otworzyć okna: {e}"),
    }
}
