//! Ikona w zasobniku systemowym z licznikiem dni bez wyboru.

use crate::state::Overview;
use crate::{reminders, window};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::AppHandle;

const TRAY_ID: &str = "main";
const ICON_OK: &[u8] = include_bytes!("../icons/tray-ok.png");
const ICON_ALERT: &[u8] = include_bytes!("../icons/tray-alert.png");

pub fn init(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Otwórz", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "Sprawdź teraz", true, None::<&str>)?;
    let web = MenuItem::with_id(app, "web", "Otwórz panel w przeglądarce", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Ustawienia", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Zakończ", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &refresh, &sep, &web, &settings, &sep2, &quit])?;

    TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::from_bytes(ICON_OK)?)
        .tooltip("Wygodna Dieta - sprawdzam…")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "open" => window::show(app),
            "refresh" => {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = reminders::refresh_now(&app).await;
                });
            }
            "web" => {
                use tauri_plugin_opener::OpenerExt;
                let _ = app.opener().open_url("https://www.wygodnadieta.pl/pl/konto/zamowienia", None::<&str>);
            }
            "settings" => {
                window::show(app);
                use tauri::Emitter;
                let _ = app.emit("open-settings", ());
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                window::show(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

pub fn update(app: &AppHandle, ov: &Overview) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let (icon, tip) = if ov.updated_at.is_none() {
        let msg = ov.error.clone().unwrap_or_else(|| "brak danych".into());
        (ICON_ALERT, format!("Wygodna Dieta - {msg}"))
    } else if ov.pending_count > 0 {
        let next = ov.next_deadline.map(reminders::left_label).unwrap_or_default();
        (
            ICON_ALERT,
            format!("Wygodna Dieta - {} {} bez wyboru, najbliższy termin za {next}", ov.pending_count, reminders::dni(ov.pending_count)),
        )
    } else {
        (ICON_OK, "Wygodna Dieta - wszystko wybrane ✓".to_string())
    };
    if let Ok(img) = Image::from_bytes(icon) {
        let _ = tray.set_icon(Some(img));
    }
    // Windows ogranicza tooltip do 127 znaków.
    let tip: String = tip.chars().take(120).collect();
    let _ = tray.set_tooltip(Some(tip));
}
