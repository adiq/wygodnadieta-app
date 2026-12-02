//! Powiadomienia systemowe. Na Windows: natywne toasty z przyciskami
//! (kliknięcie otwiera aplikację na właściwym dniu).

use tauri::AppHandle;

pub fn show(app: &AppHandle, title: &str, body: &str, footer: Option<String>, target: Option<(String, String)>) {
    log::info!("powiadomienie: {title} - {body}");
    imp::show(app, title, body, footer, target);
}

#[cfg(windows)]
mod imp {
    use tauri::AppHandle;
    use tauri_winrt_notification::{Duration, Scenario, Sound, Toast};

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

    pub fn show(app: &AppHandle, title: &str, body: &str, footer: Option<String>, _target: Option<(String, String)>) {
        let text = match footer {
            Some(f) => format!("{body}\n{f}"),
            None => body.to_string(),
        };
        let _ = app.notification().builder().title(title).body(text).show();
    }
}
