//! Komendy wywoływane z UI (`invoke`).

use crate::reminders;
use crate::state::{AppState, Overview};
use crate::store::{self, Settings};
use chrono::{NaiveDate, Utc};
use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, State};
use wd_core::{Credentials, DayMenu, MoveResult, MoveSimulation};

type S<'a> = State<'a, Arc<AppState>>;

fn date(s: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| format!("niepoprawna data: {s}"))
}

#[tauri::command]
pub fn get_overview(state: S) -> Overview {
    state.overview()
}

#[tauri::command]
pub async fn refresh(app: AppHandle) -> Result<Overview, String> {
    reminders::refresh_now(&app).await
}

/// Menu dnia. `fresh=false` zwraca wersję z ostatniego odświeżenia, jeśli jest.
/// Dla dni po terminie i minionych - kopia z lokalnego archiwum.
#[tauri::command]
pub async fn get_day_menu(app: AppHandle, state: S<'_>, day: String, pid: String, fresh: bool) -> Result<Option<DayMenu>, String> {
    let d = date(&day)?;
    let key = state.local_key_for(d, &pid);
    state.with_local(|l| l.day_mut(&key).opened_at = Some(Utc::now().to_rfc3339()));
    // samo otwarcie nie rusza flagi serwera - nic po stronie panelu się nie zmienia
    let m = state.day_menu(d, &pid, fresh).await;
    reminders::publish(&app, &state.overview());
    m
}

#[tauri::command]
pub async fn choose_meal(
    app: AppHandle,
    state: S<'_>,
    day: String,
    pid: String,
    meal_id: i64,
    variant_id: String,
) -> Result<DayMenu, String> {
    let d = date(&day)?;
    let menu = state.client.choose_meal(d, &pid, meal_id, &variant_id).await.map_err(|e| e.to_string())?;
    let key = state.local_key_for(d, &pid);
    state.with_local(|l| l.day_mut(&key).changed_at = Some(Utc::now().to_rfc3339()));
    state.put_menu(menu, true);
    reminders::publish(&app, &state.overview());
    state.composed_menu(d, &pid).ok_or_else(|| "menu jest niedostępne".to_string())
}

/// Ocena dania z dostawy (1-5 gwiazdek, opcjonalne uwagi) - jak na stronie „Twoje menu”.
#[tauri::command]
pub async fn rate_meal(
    app: AppHandle,
    state: S<'_>,
    day: String,
    pid: String,
    menu_name_id: String,
    rating: u8,
    comment: String,
) -> Result<DayMenu, String> {
    let d = date(&day)?;
    let res = state.rate(d, &pid, &menu_name_id, rating, &comment).await;
    reminders::publish(&app, &state.overview());
    res
}

#[tauri::command]
pub fn set_accept_default(app: AppHandle, state: S, day: String, pid: String, value: bool) -> Overview {
    if let Ok(d) = date(&day) {
        let key = state.local_key_for(d, &pid);
        state.with_local(|l| l.day_mut(&key).accept_default = value);
    }
    let ov = state.overview();
    reminders::publish(&app, &ov);
    ov
}

#[tauri::command]
pub async fn simulate_move(state: S<'_>, pid: String, from: String, to: String) -> Result<MoveSimulation, String> {
    state.client.simulate_move(&pid, date(&from)?, date(&to)?).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn confirm_move(app: AppHandle, state: S<'_>, pid: String, from: String, to: String) -> Result<MoveResult, String> {
    let r = state.client.confirm_move(&pid, date(&from)?, date(&to)?).await.map_err(|e| e.to_string())?;
    let _ = reminders::refresh_now(&app).await;
    Ok(r)
}

#[tauri::command]
pub fn get_settings(state: S) -> Settings {
    state.settings()
}

#[tauri::command]
pub fn save_settings(app: AppHandle, state: S, settings: Settings) -> Result<Settings, String> {
    {
        use tauri_plugin_autostart::ManagerExt;
        let al = app.autolaunch();
        let res = if settings.autostart { al.enable() } else { al.disable() };
        if let Err(e) = res {
            log::warn!("autostart: {e}");
        }
    }
    state.save_settings(settings.clone());
    reminders::publish(&app, &state.overview());
    Ok(settings)
}

#[derive(Serialize)]
pub struct CredStatus {
    login: Option<String>,
    has_password: bool,
    logged_in: bool,
}

#[tauri::command]
pub fn credentials_status(state: S) -> CredStatus {
    CredStatus {
        login: state.login_name.lock().unwrap().clone(),
        has_password: state.client.has_credentials(),
        logged_in: state.client.is_logged_in(),
    }
}

/// Zapisuje login i hasło - najpierw sprawdza, że da się nimi zalogować.
#[tauri::command]
pub async fn save_credentials(app: AppHandle, state: S<'_>, login: String, password: String) -> Result<Overview, String> {
    let creds = Credentials { login: login.trim().to_string(), password };
    if creds.login.is_empty() || creds.password.is_empty() {
        return Err("Podaj e-mail i hasło.".into());
    }
    let previous = store::load_credentials();
    state.client.set_credentials(Some(creds.clone()));
    if let Err(e) = state.client.login().await {
        state.client.set_credentials(previous);
        return Err(e.to_string());
    }
    store::save_credentials(&creds)?;
    *state.login_name.lock().unwrap() = Some(creds.login.clone());
    reminders::refresh_now(&app).await
}

#[tauri::command]
pub fn clear_credentials(app: AppHandle, state: S) -> Overview {
    store::delete_credentials();
    state.client.set_credentials(None);
    *state.login_name.lock().unwrap() = None;
    let ov = state.overview();
    reminders::publish(&app, &ov);
    ov
}

/// Komunikaty z panelu (zapisane przy ostatnim odświeżeniu).
#[tauri::command]
pub fn get_notices(state: S) -> Vec<crate::state::NoticeView> {
    state.notice_list()
}

/// Lista komunikatów została otwarta - znacznik przy dzwonku gaśnie (lokalnie, bez żądania do serwisu).
#[tauri::command]
pub fn mark_notices_seen(app: AppHandle, state: S) -> Overview {
    state.mark_notices_seen();
    let ov = state.overview();
    reminders::publish(&app, &ov);
    ov
}

/// Zamyka komunikat w panelu (jak przycisk na stronie komunikatów); zwraca odświeżoną listę.
#[tauri::command]
pub async fn dismiss_notice(app: AppHandle, state: S<'_>, id: String) -> Result<Vec<crate::state::NoticeView>, String> {
    state.dismiss_notice(&id).await?;
    reminders::publish(&app, &state.overview());
    Ok(state.notice_list())
}

/// Nawigacja zleconą z powiadomienia, zanim okno zdążyło się załadować.
#[tauri::command]
pub fn take_pending_navigation(state: S) -> Option<(String, String)> {
    state.pending_nav.lock().unwrap().take()
}

/// Pokazuje przykładowe powiadomienie - do sprawdzenia, czy Windows je wyświetla.
#[tauri::command]
pub fn test_notification(app: AppHandle, state: S) {
    let ov = state.overview();
    let target = ov.days.iter().find(|d| d.needs_action()).or(ov.days.first()).map(|d| (d.date.to_string(), d.pid.clone()));
    crate::notify::show(
        &app,
        "Powiadomienia działają",
        "Tak będzie wyglądać przypomnienie o wyborze menu.",
        Some(format!("Dni bez wyboru: {}", ov.pending_count)),
        target,
    );
}

/// Ile miejsca zajmują zapisane lokalnie menu i zdjęcia.
#[tauri::command]
pub fn storage_info(state: S) -> crate::archive::Usage {
    state.storage()
}

// ---------- aktualizacje ----------

#[tauri::command]
pub fn update_status(state: S) -> crate::update::UpdateInfo {
    state.update.lock().unwrap().clone()
}

#[tauri::command]
pub async fn check_update(app: AppHandle, state: S<'_>) -> Result<crate::update::UpdateInfo, String> {
    use tauri::Emitter;
    let info = state.check_update().await;
    let _ = app.emit("update", &info);
    Ok(info)
}

/// Pobiera instalator nowej wersji, sprawdza sumę kontrolną, uruchamia go i zamyka aplikację.
#[tauri::command]
pub async fn install_update(app: AppHandle, state: S<'_>) -> Result<(), String> {
    let path = state.download_update().await?;
    crate::update::launch_installer(&path)?;
    log::info!("aktualizacja: uruchomiono instalator {}", path.display());
    app.exit(0);
    Ok(())
}
