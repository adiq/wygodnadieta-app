//! Stan aplikacji, odświeżanie danych z panelu i wyliczanie statusu dni.

use crate::store::{self, DayLocal, Files, LocalState, Settings};
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use wd_core::{cutoff, DayMenu, FlexOptions, Order, WdClient};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DayState {
    /// Wszystkie posiłki mają wybrane danie.
    Done,
    /// Część posiłków wybrana.
    Partial,
    /// Nic nie wybrano, termin jeszcze trwa.
    Todo,
    /// Użytkownik świadomie zostawił wybór domyślny.
    AcceptedDefault,
    /// Termin minął - zmiany niemożliwe.
    Locked,
    /// Menu jeszcze nieopublikowane (dzień poza oknem wyboru).
    NotYetAvailable,
    /// Dieta bez wyboru menu.
    NoChoice,
}

#[derive(Debug, Clone, Serialize)]
pub struct DayStatus {
    pub date: NaiveDate,
    pub weekday: String,
    pub pid: String,
    pub order_id: String,
    pub diet: String,
    pub delivery_hour: String,
    pub flex: bool,
    /// Wskaźnik 1: flaga serwera `data-flex-changed-date`.
    pub server_flag: bool,
    /// Wskaźnik 2: liczba posiłków z wybranym daniem (None = nie sprawdzano).
    pub chosen: Option<usize>,
    pub total: Option<usize>,
    /// Termin wyboru (UTC, RFC 3339).
    pub deadline: Option<DateTime<Utc>>,
    pub in_window: bool,
    pub editable: bool,
    pub state: DayState,
    /// Wskaźnik 3: stan lokalny aplikacji.
    pub local: DayLocal,
}

impl DayStatus {
    pub fn needs_action(&self) -> bool {
        matches!(self.state, DayState::Todo | DayState::Partial) && self.editable
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Overview {
    pub updated_at: Option<DateTime<Utc>>,
    pub logged_in: bool,
    pub has_credentials: bool,
    pub login: Option<String>,
    pub error: Option<String>,
    pub writes_locked: Option<String>,
    pub options: Option<FlexOptions>,
    pub orders: Vec<Order>,
    pub days: Vec<DayStatus>,
    pub pending_count: usize,
    pub next_deadline: Option<DateTime<Utc>>,
    pub refreshing: bool,
}

/// Surowe dane z ostatniego odświeżenia (status liczony na bieżąco, bo czas płynie).
#[derive(Default, Clone)]
pub struct Snapshot {
    pub at: Option<DateTime<Utc>>,
    pub page: Option<wd_core::OrdersPage>,
    pub options: Option<FlexOptions>,
    pub menus: HashMap<(NaiveDate, String), DayMenu>,
}

pub struct AppState {
    pub client: WdClient,
    pub files: Files,
    pub settings: Mutex<Settings>,
    pub local: Mutex<LocalState>,
    pub snapshot: Mutex<Snapshot>,
    pub last_error: Mutex<Option<String>>,
    pub last_attempt: Mutex<Option<Instant>>,
    pub refresh_lock: tokio::sync::Mutex<()>,
    pub refreshing: std::sync::atomic::AtomicBool,
    pub pending_nav: Mutex<Option<(String, String)>>,
    pub login_name: Mutex<Option<String>>,
}

impl AppState {
    pub fn new(files: Files) -> Self {
        let client = WdClient::new();
        let creds = store::load_credentials();
        let login_name = creds.as_ref().map(|c| c.login.clone());
        client.set_credentials(creds);
        if let Some(s) = store::load_session() {
            client.restore_session_cookie(&s);
        }
        // Tylko w wersji deweloperskiej: sesja z env (testy bez zapisywania hasła).
        #[cfg(debug_assertions)]
        let dev_session = std::env::var("WD_SESSION").ok();
        #[cfg(debug_assertions)]
        if let Some(s) = &dev_session {
            client.restore_session_cookie(s);
        }
        Self {
            client,
            settings: Mutex::new(files.load("settings.json")),
            local: Mutex::new(files.load("state.json")),
            files,
            snapshot: Mutex::new(Snapshot::default()),
            last_error: Mutex::new(None),
            last_attempt: Mutex::new(None),
            refresh_lock: tokio::sync::Mutex::new(()),
            refreshing: Default::default(),
            pending_nav: Mutex::new(None),
            login_name: Mutex::new(login_name),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    pub fn save_settings(&self, s: Settings) {
        self.files.save("settings.json", &s);
        *self.settings.lock().unwrap() = s;
    }

    pub fn with_local<R>(&self, f: impl FnOnce(&mut LocalState) -> R) -> R {
        let mut l = self.local.lock().unwrap();
        let r = f(&mut l);
        self.files.save("state.json", &*l);
        r
    }

    /// Pobiera wszystko z panelu: zamówienia, okno wyboru i menu dni w oknie.
    pub async fn refresh(&self) -> Result<(), String> {
        let _g = self.refresh_lock.lock().await;
        self.refreshing.store(true, std::sync::atomic::Ordering::Relaxed);
        *self.last_attempt.lock().unwrap() = Some(Instant::now());
        let res = self.refresh_inner().await;
        self.refreshing.store(false, std::sync::atomic::Ordering::Relaxed);
        let err = res.as_ref().err().cloned();
        if let Some(e) = &err {
            log::warn!("odświeżanie nieudane: {e}");
        }
        *self.last_error.lock().unwrap() = err;
        res
    }

    async fn refresh_inner(&self) -> Result<(), String> {
        #[cfg(debug_assertions)]
        let dev = std::env::var("WD_SESSION").is_ok();
        #[cfg(not(debug_assertions))]
        let dev = false;
        if !self.client.has_credentials() && store::load_session().is_none() && !dev {
            return Err("Ustaw login i hasło do wygodnadieta.pl w ustawieniach.".into());
        }
        let page = self.client.orders().await.map_err(|e| e.to_string())?;
        if let Some(s) = self.client.session_cookie() {
            store::save_session(&s);
        }
        let today = Local::now().date_naive();
        let has_flex = page.days.iter().any(|d| d.flex && d.date >= today);
        let options = if has_flex { Some(self.client.flex_options().await.map_err(|e| e.to_string())?) } else { None };

        let mut menus = HashMap::new();
        if let Some(o) = &options {
            for d in page.days.iter().filter(|d| d.flex && cutoff::in_window(d.date, o)) {
                match self.client.day_menu(d.date, &d.pid).await {
                    Ok(Some(m)) => {
                        menus.insert((d.date, d.pid.clone()), m);
                    }
                    Ok(None) => {}
                    Err(e) => return Err(e.to_string()),
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        }
        self.with_local(|l| l.prune(today));
        *self.snapshot.lock().unwrap() =
            Snapshot { at: Some(Utc::now()), page: Some(page), options, menus };
        Ok(())
    }

    /// Aktualizuje menu jednego dnia w migawce (po wyborze dania).
    pub fn put_menu(&self, menu: DayMenu) {
        let mut s = self.snapshot.lock().unwrap();
        if let Some(page) = s.page.as_mut() {
            if let Some(d) = page.days.iter_mut().find(|d| d.date == menu.date && d.pid == menu.pid) {
                d.server_flag = true;
            }
        }
        s.menus.insert((menu.date, menu.pid.clone()), menu);
    }

    pub fn overview(&self) -> Overview {
        let snap = self.snapshot.lock().unwrap().clone();
        let local = self.local.lock().unwrap().clone();
        let settings = self.settings();
        let now = Utc::now();
        let today = Local::now().date_naive();

        let mut days = Vec::new();
        if let Some(page) = &snap.page {
            for d in page.days.iter().filter(|d| d.date >= today) {
                let menu = snap.menus.get(&(d.date, d.pid.clone()));
                let chosen = menu.map(|m| m.chosen_count());
                let total = menu.map(|m| m.meals.len());
                let opts = snap.options.as_ref();
                let in_window = opts.is_some_and(|o| cutoff::in_window(d.date, o));
                let deadline = opts.filter(|_| d.flex).map(|o| cutoff::deadline(d.date, o));
                let editable = in_window && deadline.is_some_and(|dl| dl > now);
                let loc = local.day(&d.date.to_string(), &d.pid);
                let state = if !d.flex {
                    DayState::NoChoice
                } else if !in_window && opts.is_some_and(|o| d.date > o.maximum_date) {
                    DayState::NotYetAvailable
                } else if chosen.is_some() && chosen == total {
                    DayState::Done
                } else if settings.flag_counts_as_done && d.server_flag {
                    DayState::Done
                } else if !editable {
                    DayState::Locked
                } else if loc.accept_default {
                    DayState::AcceptedDefault
                } else if chosen.unwrap_or(0) > 0 {
                    DayState::Partial
                } else {
                    DayState::Todo
                };
                days.push(DayStatus {
                    date: d.date,
                    weekday: d.weekday.clone(),
                    pid: d.pid.clone(),
                    order_id: d.order_id.clone(),
                    diet: d.diet.clone(),
                    delivery_hour: d.delivery_hour.clone(),
                    flex: d.flex,
                    server_flag: d.server_flag,
                    chosen,
                    total,
                    deadline,
                    in_window,
                    editable,
                    state,
                    local: loc,
                });
            }
        }
        let pending: Vec<&DayStatus> = days.iter().filter(|d| d.needs_action()).collect();
        Overview {
            updated_at: snap.at,
            logged_in: self.client.is_logged_in(),
            has_credentials: self.client.has_credentials(),
            login: self.login_name.lock().unwrap().clone(),
            error: self.last_error.lock().unwrap().clone(),
            writes_locked: self.client.writes_locked(),
            options: snap.options.clone(),
            orders: snap.page.as_ref().map(|p| p.orders.clone()).unwrap_or_default(),
            pending_count: pending.len(),
            next_deadline: pending.iter().filter_map(|d| d.deadline).min(),
            days,
            refreshing: self.refreshing.load(std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub fn cached_menu(&self, date: NaiveDate, pid: &str) -> Option<DayMenu> {
        self.snapshot.lock().unwrap().menus.get(&(date, pid.to_string())).cloned()
    }
}
