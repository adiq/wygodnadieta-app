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
#[tauri::command]
pub async fn get_day_menu(app: AppHandle, state: S<'_>, day: String, pid: String, fresh: bool) -> Result<Option<DayMenu>, String> {
    let d = date(&day)?;
    state.with_local(|l| l.day_mut(&day, &pid).opened_at = Some(Utc::now().to_rfc3339()));
    reminders::publish(&app, &state.overview());
    if !fresh {
        if let Some(m) = state.cached_menu(d, &pid) {
            return Ok(Some(m));
        }
    }
    let m = state.client.day_menu(d, &pid).await.map_err(|e| e.to_string())?;
    if let Some(m) = &m {
        // nie ruszamy flagi serwera - samo otwarcie nic nie zmienia
        state.snapshot.lock().unwrap().menus.insert((m.date, m.pid.clone()), m.clone());
    }
    Ok(m)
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
    state.with_local(|l| {
        let e = l.day_mut(&day, &pid);
        e.changed_at = Some(Utc::now().to_rfc3339());
    });
    state.put_menu(menu.clone());
    reminders::publish(&app, &state.overview());
    Ok(menu)
}

#[tauri::command]
pub fn set_accept_default(app: AppHandle, state: S, day: String, pid: String, value: bool) -> Overview {
    state.with_local(|l| l.day_mut(&day, &pid).accept_default = value);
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

/// Nawigacja zleconą z powiadomienia, zanim okno zdążyło się załadować.
#[tauri::command]
pub fn take_pending_navigation(state: S) -> Option<(String, String)> {
    state.pending_nav.lock().unwrap().take()
}
