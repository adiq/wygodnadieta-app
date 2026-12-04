//! Powiadomienia systemowe. Na Windows: natywne toasty z przyciskami
//! (kliknięcie otwiera aplikację na właściwym dniu).

use tauri::AppHandle;

pub fn show(app: &AppHandle, title: &str, body: &str, footer: Option<String>, target: Option<(String, String)>) {
    log::info!("powiadomienie: {title} - {body}");
    imp::show(app, title, body, footer, target);
}

/// Jednorazowe przygotowanie systemu do pokazywania powiadomień aplikacji.
pub fn init(app: &AppHandle) {
    imp::init(app);
}

#[cfg(windows)]
mod imp {
    use tauri::{AppHandle, Manager};
    use tauri_winrt_notification::{Duration, Scenario, Sound, Toast};

    /// Windows pokazuje toasty tylko aplikacjom o znanym identyfikatorze (AUMID).
    /// Instalator ustawia go na skrócie w menu Start, ale wersja bez instalacji skrótu
    /// nie ma - dlatego rejestrujemy identyfikator także w rejestrze użytkownika
    /// (`HKCU\Software\Classes\AppUserModelId\<id>`), z nazwą i ikoną do dymka.
    pub fn init(app: &AppHandle) {
        if tauri::is_dev() {
            return;
        }
        let id = app.config().identifier.clone();
        let name = app.config().product_name.clone().unwrap_or_else(|| "Wygodna Dieta Przypominajka".into());
        let icon = app.path().app_config_dir().ok().map(|d| d.join("toast-icon.png"));
        if let Some(icon) = &icon {
            if !icon.exists() {
                if let Some(dir) = icon.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(icon, include_bytes!("../icons/128x128.png"));
            }
        }
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        match hkcu.create_subkey(format!(r"Software\Classes\AppUserModelId\{id}")) {
            Ok((key, _)) => {
                let _ = key.set_value("DisplayName", &name);
                if let Some(icon) = icon.filter(|i| i.exists()) {
                    let _ = key.set_value("IconUri", &icon.to_string_lossy().to_string());
                }
            }
            Err(e) => log::warn!("nie udało się zarejestrować identyfikatora powiadomień: {e}"),
        }
    }

    pub fn show(app: &AppHandle, title: &str, body: &str, footer: Option<String>, target: Option<(String, String)>) {
        // W wersji zainstalowanej AUMID = identyfikator aplikacji (skrót w menu Start tworzy instalator).
        let app_id = if tauri::is_dev() { Toast::POWERSHELL_APP_ID.to_string() } else { app.config().identifier.clone() };
        let handle = app.clone();
        let (t, b, f) = (title.to_string(), body.to_string(), footer.clone());
        let mut toast = Toast::new(&app_id)
            .title(title)
            .text1(body)
            .duration(Duration::Long)
            .scenario(Scenario::Reminder)
            .sound(Some(Sound::Reminder))
            .add_button("Wybierz menu", "open")
            .add_button("Za godzinę", "snooze")
            .on_activated(move |action| {
                if action.as_deref() == Some("snooze") {
                    crate::reminders::snooze(&handle, (t.clone(), b.clone(), f.clone()), target.clone());
                } else {
                    crate::reminders::open_day(&handle, target.clone());
                }
                Ok(())
            });
        if let Some(f) = footer.as_deref() {
            toast = toast.text2(f);
        }
        if let Err(e) = toast.show() {
            log::error!("toast nieudany: {e}");
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use tauri::AppHandle;
    use tauri_plugin_notification::NotificationExt;

    pub fn init(_app: &AppHandle) {}

    pub fn show(app: &AppHandle, title: &str, body: &str, footer: Option<String>, _target: Option<(String, String)>) {
        let text = match footer {
            Some(f) => format!("{body}\n{f}"),
            None => body.to_string(),
        };
        let _ = app.notification().builder().title(title).body(text).show();
    }
}
