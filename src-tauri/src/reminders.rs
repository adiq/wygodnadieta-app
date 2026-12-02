//! Harmonogram w tle: odświeżanie panelu i decyzja, kiedy przypomnieć.

use crate::state::{AppState, DayStatus, Overview};
use crate::{notify, window};
use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const TICK: Duration = Duration::from_secs(5 * 60);

pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Krótka pauza po starcie systemu, żeby sieć zdążyła wstać.
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            tick(&app).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

/// Jeden cykl: ewentualne odświeżenie + przypomnienia + ikona w zasobniku.
pub async fn tick(app: &AppHandle) {
    let state = app.state::<Arc<AppState>>().inner().clone();
    if should_refresh(&state) {
        let _ = state.refresh().await;
    }
    let ov = state.overview();
    evaluate(app, &state, &ov);
    publish(app, &ov);
}

/// Wysyła aktualny stan do UI i ikony.
pub fn publish(app: &AppHandle, ov: &Overview) {
    crate::tray::update(app, ov);
    let _ = app.emit("overview", ov);
}

pub async fn refresh_now(app: &AppHandle) -> Result<Overview, String> {
    let state = app.state::<Arc<AppState>>().inner().clone();
    let res = state.refresh().await;
    let ov = state.overview();
    evaluate(app, &state, &ov);
    publish(app, &ov);
    res.map(|_| ov)
}

fn should_refresh(state: &AppState) -> bool {
    let settings = state.settings();
    let last_ok = state.snapshot.lock().unwrap().at;
    let last_attempt = *state.last_attempt.lock().unwrap();
    // Po błędzie nie męczymy serwera częściej niż co 15 minut.
    if let Some(a) = last_attempt {
        if a.elapsed() < Duration::from_secs(15 * 60) && state.last_error.lock().unwrap().is_some() {
            return false;
        }
    }
    let Some(last) = last_ok else { return true };
    let age = Utc::now() - last;
    let ov = state.overview();
    // Blisko terminu odświeżamy co 30 min (żeby zauważyć wybór zrobiony np. na telefonie).
    let urgent = ov.next_deadline.is_some_and(|d| d - Utc::now() < chrono::Duration::hours(6));
    let interval = if urgent {
        chrono::Duration::minutes(30)
    } else {
        chrono::Duration::hours(settings.check_interval_hours.max(1) as i64)
    };
    // Nowe menu zwykle pojawia się po zmianie dnia — odśwież raz po północy.
    let new_day = last.with_timezone(&Local).date_naive() != Local::now().date_naive();
    age >= interval || new_day
}

fn in_quiet_hours(s: &crate::store::Settings, now: DateTime<Local>) -> bool {
    let h = now.hour();
    if s.quiet_from == s.quiet_to {
        false
    } else if s.quiet_from < s.quiet_to {
        h >= s.quiet_from && h < s.quiet_to
    } else {
        h >= s.quiet_from || h < s.quiet_to
    }
}

fn day_label(d: &DayStatus) -> String {
    const WD: [&str; 7] = ["pn", "wt", "śr", "czw", "pt", "sob", "nd"];
    format!("{} {}", WD[d.date.weekday().num_days_from_monday() as usize], d.date.format("%d.%m"))
}

pub fn left_label(deadline: DateTime<Utc>) -> String {
    let mins = (deadline - Utc::now()).num_minutes().max(0);
    let (d, h, m) = (mins / 1440, (mins % 1440) / 60, mins % 60);
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

/// Decyduje o powiadomieniach na podstawie aktualnego stanu.
pub fn evaluate(app: &AppHandle, state: &AppState, ov: &Overview) {
    let s = state.settings();
    let now_local = Local::now();
    let quiet = in_quiet_hours(&s, now_local);
    let today = now_local.date_naive().to_string();

    if ov.updated_at.is_none() {
        // Brak danych — przypomnij o konfiguracji raz dziennie.
        if !ov.has_credentials && !quiet {
            let send = state.with_local(|l| {
                let first = l.last_digest.as_deref() != Some(&today);
                if first {
                    l.last_digest = Some(today.clone());
                }
                first
            });
            if send {
                notify::show(app, "Wygodna Dieta — skonfiguruj aplikację", "Podaj login i hasło, żeby przypominać o wyborze menu.", None, None);
            }
        }
        return;
    }

    // 1) Progi przed terminem.
    let mut thresholds = s.remind_hours_before.clone();
    thresholds.sort_unstable();
    let last_call = thresholds.first().copied().unwrap_or(2);
    let mut due: Vec<(&DayStatus, u32)> = Vec::new();
    for d in ov.days.iter().filter(|d| d.needs_action()) {
        let Some(dl) = d.deadline else { continue };
        let hours_left = (dl - Utc::now()).num_minutes() as f64 / 60.0;
        let hit = thresholds.iter().copied().find(|t| hours_left <= *t as f64 && !d.local.notified.contains(&t.to_string()));
        if let Some(t) = hit {
            if quiet && t != last_call {
                continue;
            }
            due.push((d, t));
        }
    }
    if !due.is_empty() {
        state.with_local(|l| {
            for (d, _) in &due {
                let hours_left = d.deadline.map(|dl| (dl - Utc::now()).num_minutes() as f64 / 60.0).unwrap_or(0.0);
                let entry = l.day_mut(&d.date.to_string(), &d.pid);
                // Oznacz wszystkie progi, które już minęły, żeby nie wysyłać ich hurtem.
                for t in &thresholds {
                    if hours_left <= *t as f64 && !entry.notified.contains(&t.to_string()) {
                        entry.notified.push(t.to_string());
                    }
                }
            }
        });
        due.sort_by_key(|(d, _)| d.deadline);
        let (first, _) = due[0];
        let title = format!(
            "Wybierz menu na {} — zostało {}",
            day_label(first),
            first.deadline.map(left_label).unwrap_or_default()
        );
        let mut body = match (first.chosen, first.total) {
            (Some(c), Some(t)) if c > 0 => format!("Wybrano {c} z {t} posiłków."),
            _ => "Nie wybrano jeszcze żadnego posiłku.".to_string(),
        };
        if due.len() > 1 {
            let rest: Vec<String> = due[1..].iter().map(|(d, _)| day_label(d)).collect();
            body.push_str(&format!(" Także: {}.", rest.join(", ")));
        }
        notify::show(app, &title, &body, Some(other_pending(ov)), Some((first.date.to_string(), first.pid.clone())));
        return;
    }

    if quiet {
        return;
    }

    // 2) Nowe menu w oknie wyboru.
    if s.notify_new_menu {
        if let Some(o) = &ov.options {
            let max = o.maximum_date.to_string();
            let prev = state.local.lock().unwrap().last_max_date.clone();
            if prev.as_deref() != Some(&max) {
                state.with_local(|l| l.last_max_date = Some(max.clone()));
                if let Some(prev) = prev.filter(|p| *p < max) {
                    let new_days: Vec<&DayStatus> =
                        ov.days.iter().filter(|d| d.flex && d.date.to_string() > prev && d.needs_action()).collect();
                    if let Some(d) = new_days.first() {
                        notify::show(
                            app,
                            &format!("Nowe menu na {} jest już dostępne", day_label(d)),
                            "Wybierz posiłki z wyprzedzeniem — masz pełny wybór dań.",
                            Some(other_pending(ov)),
                            Some((d.date.to_string(), d.pid.clone())),
                        );
                        return;
                    }
                }
            }
        }
    }

    // 3) Codzienne podsumowanie.
    if let Some(hour) = s.daily_digest_hour {
        if now_local.hour() >= hour && ov.pending_count > 0 {
            let send = state.with_local(|l| {
                let first = l.last_digest.as_deref() != Some(&today);
                if first {
                    l.last_digest = Some(today.clone());
                }
                first
            });
            if send {
                let first = ov.days.iter().filter(|d| d.needs_action()).min_by_key(|d| d.deadline);
                let last = ov.days.iter().filter(|d| d.needs_action()).max_by_key(|d| d.date);
                let title = format!("{} {} bez wybranego menu", ov.pending_count, dni(ov.pending_count));
                let body = match (first, last) {
                    (Some(f), Some(l)) => format!(
                        "Od {} do {}. Najbliższy termin za {}.",
                        day_label(f),
                        day_label(l),
                        f.deadline.map(left_label).unwrap_or_default()
                    ),
                    _ => String::new(),
                };
                notify::show(app, &title, &body, None, first.map(|f| (f.date.to_string(), f.pid.clone())));
            }
        }
    }
}

fn other_pending(ov: &Overview) -> String {
    format!("Dni bez wyboru: {}", ov.pending_count)
}

pub fn dni(n: usize) -> &'static str {
    if n == 1 {
        "dzień"
    } else {
        "dni"
    }
}

/// „Za godzinę” — po godzinie przypomina ponownie, z aktualnym czasem do terminu,
/// o ile dzień nadal czeka na wybór.
#[allow(dead_code)]
pub fn snooze(app: &AppHandle, original: (String, String, Option<String>), target: Option<(String, String)>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(3600)).await;
        let state = app.state::<Arc<AppState>>().inner().clone();
        let _ = state.refresh().await;
        let ov = state.overview();
        publish(&app, &ov);
        match &target {
            Some((date, pid)) => {
                if let Some(d) = ov.days.iter().find(|d| d.date.to_string() == *date && d.pid == *pid && d.needs_action()) {
                    notify::show(
                        &app,
                        &format!(
                            "Wybierz menu na {} — zostało {}",
                            day_label(d),
                            d.deadline.map(left_label).unwrap_or_default()
                        ),
                        &original.1,
                        Some(other_pending(&ov)),
                        target.clone(),
                    );
                }
            }
            None if ov.pending_count > 0 => notify::show(&app, &original.0, &original.1, original.2, None),
            None => {}
        }
    });
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Otwiera okno na danym dniu (z powiadomienia albo menu w zasobniku).
pub fn open_day(app: &AppHandle, target: Option<(String, String)>) {
    if let Some(t) = &target {
        *app.state::<Arc<AppState>>().pending_nav.lock().unwrap() = Some(t.clone());
    }
    window::show(app);
    if let Some((date, pid)) = target {
        let _ = app.emit("navigate", serde_json::json!({ "date": date, "pid": pid }));
    }
}
