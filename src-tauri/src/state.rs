//! Stan aplikacji, odświeżanie danych z panelu i wyliczanie statusu dni.
//!
//! Wszystko, co przychodzi z panelu, jest od razu zapisywane lokalnie
//! (`cache.json`, archiwum menu, „Twoje menu”), więc aplikacja pokazuje pełny
//! podgląd także wtedy, gdy panel już nie zwraca menu dnia albo nie ma sieci.

use crate::archive::{self, Archive, Meta, Usage};
use crate::store::{self, DayLocal, Files, LocalKey, LocalState, MyMenuStore, Settings};
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use wd_core::compose::compose;
use wd_core::{cutoff, DayMenu, DeliveryDay, FlexOptions, MenuSource, Order, OrdersPage, RatingSlot, WdClient};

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
    /// Dzień z przeszłości - podgląd z lokalnego archiwum.
    Delivered,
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
    /// Czy aplikacja ma menu tego dnia (z panelu albo zapisane lokalnie).
    pub has_menu: bool,
    /// Ile dań z dostawy można teraz ocenić i ile z nich ma już ocenę.
    pub rate_total: usize,
    pub rate_done: usize,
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
    /// Ostatnie odświeżenie nie powiodło się z powodu sieci - pokazujemy zapisane dane.
    pub offline: bool,
    pub writes_locked: Option<String>,
    pub options: Option<FlexOptions>,
    pub orders: Vec<Order>,
    pub days: Vec<DayStatus>,
    /// Minione dni z lokalnego archiwum, od najnowszego.
    pub past: Vec<DayStatus>,
    pub pending_count: usize,
    pub next_deadline: Option<DateTime<Utc>>,
    /// Dania z dostawy, które można ocenić, a nie mają jeszcze oceny.
    pub rate_pending: usize,
    /// Komunikaty z panelu, których użytkownik jeszcze nie otworzył w aplikacji.
    pub notices_unread: usize,
    pub refreshing: bool,
}

/// Komunikat z panelu razem z lokalnym znacznikiem „nowy”.
#[derive(Debug, Clone, Serialize)]
pub struct NoticeView {
    #[serde(flatten)]
    pub notice: wd_core::Notice,
    pub unread: bool,
    /// `panel` - komunikat z wygodnadieta.pl, `app` - od autorów aplikacji.
    pub source: &'static str,
}

/// Surowe dane z ostatniego odświeżenia (status liczony na bieżąco, bo czas płynie).
#[derive(Default, Clone)]
pub struct Snapshot {
    pub at: Option<DateTime<Utc>>,
    pub page: Option<OrdersPage>,
    pub options: Option<FlexOptions>,
    /// Menu dni od dziś wzwyż; klucz: [`archive::day_key`].
    pub menus: HashMap<String, DayMenu>,
}

/// To, co z migawki trafia na dysk (`cache.json`) - menu leżą osobno w archiwum.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct CachedSnapshot {
    at: Option<DateTime<Utc>>,
    page: Option<OrdersPage>,
    options: Option<FlexOptions>,
}

pub struct AppState {
    pub client: WdClient,
    pub files: Files,
    pub archive: Archive,
    pub settings: Mutex<Settings>,
    pub local: Mutex<LocalState>,
    pub snapshot: Mutex<Snapshot>,
    pub my_menu: Mutex<MyMenuStore>,
    pub notices: Mutex<store::NoticeStore>,
    pub last_error: Mutex<Option<String>>,
    pub last_attempt: Mutex<Option<Instant>>,
    pub offline: AtomicBool,
    /// Ile odświeżeń z rzędu się nie udało.
    pub failures: AtomicU32,
    /// Czy od startu aplikacji oceniono już przypomnienia (pierwszy raz nadrabia zaległe).
    pub reminders_started: AtomicBool,
    pub refresh_lock: tokio::sync::Mutex<()>,
    pub refreshing: AtomicBool,
    pub pending_nav: Mutex<Option<(String, String)>>,
    pub login_name: Mutex<Option<String>>,
    pub update: Mutex<crate::update::UpdateInfo>,
    pub update_asset: Mutex<Option<crate::update::Asset>>,
    last_prune: Mutex<Option<NaiveDate>>,
    prefetching: AtomicBool,
    image_slots: tokio::sync::Semaphore,
}

struct Timing {
    in_window: bool,
    deadline: Option<DateTime<Utc>>,
    editable: bool,
}

fn timing(d: &DeliveryDay, opts: Option<&FlexOptions>, now: DateTime<Utc>) -> Timing {
    let in_window = opts.is_some_and(|o| cutoff::in_window(d.date, o));
    let deadline = opts.filter(|_| d.flex).map(|o| cutoff::day_deadline(d, o));
    Timing { in_window, deadline, editable: in_window && deadline.is_some_and(|dl| dl > now) }
}

fn local_key(d: &DeliveryDay) -> LocalKey {
    LocalKey { key: archive::day_key(d), legacy: Some(format!("{}|{}", d.date, d.pid)) }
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

        // Start z danych zapisanych na dysku - lista dni i menu są od razu, także bez sieci.
        let archive = Archive::open(files.dir());
        let cached: CachedSnapshot = files.load("cache.json");
        let today = Local::now().date_naive();
        let mut menus = HashMap::new();
        for d in cached.page.iter().flat_map(|p| p.days.iter()).filter(|d| d.date >= today) {
            let key = archive::day_key(d);
            if let Some(mut m) = archive.load_menu(&key) {
                m.pid = d.pid.clone();
                m.source = MenuSource::Archive;
                menus.insert(key, m);
            }
        }

        Self {
            client,
            archive,
            settings: Mutex::new(files.load("settings.json")),
            local: Mutex::new(files.load("state.json")),
            my_menu: Mutex::new(files.load("mymenu.json")),
            notices: Mutex::new(files.load("notices.json")),
            files,
            snapshot: Mutex::new(Snapshot { at: cached.at, page: cached.page, options: cached.options, menus }),
            last_error: Mutex::new(None),
            last_attempt: Mutex::new(None),
            offline: AtomicBool::new(false),
            failures: AtomicU32::new(0),
            reminders_started: AtomicBool::new(false),
            refresh_lock: tokio::sync::Mutex::new(()),
            refreshing: Default::default(),
            pending_nav: Mutex::new(None),
            login_name: Mutex::new(login_name),
            update: Mutex::new(crate::update::UpdateInfo {
                current: env!("CARGO_PKG_VERSION").to_string(),
                ..Default::default()
            }),
            update_asset: Mutex::new(None),
            last_prune: Mutex::new(None),
            prefetching: AtomicBool::new(false),
            image_slots: tokio::sync::Semaphore::new(4),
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

    // ---------- identyfikacja dnia ----------

    /// Dzień z aktualnej listy zamówień.
    fn page_day(&self, date: NaiveDate, pid: &str) -> Option<DeliveryDay> {
        let s = self.snapshot.lock().unwrap();
        s.page.as_ref()?.days.iter().find(|d| d.date == date && d.pid == pid).cloned()
    }

    /// Klucz stanu lokalnego dla dnia wskazanego przez UI (data + pid).
    pub fn local_key_for(&self, date: NaiveDate, pid: &str) -> LocalKey {
        match self.page_day(date, pid) {
            Some(d) => local_key(&d),
            None => match self.archive.find(date, pid) {
                Some(m) => LocalKey { key: m.key(), legacy: Some(format!("{date}|{pid}")) },
                None => LocalKey { key: format!("{date}|{pid}"), legacy: None },
            },
        }
    }

    // ---------- odświeżanie ----------

    /// Pobiera wszystko z panelu: zamówienia, okno wyboru, menu dni w oknie i „Twoje menu”.
    pub async fn refresh(&self) -> Result<(), String> {
        let _g = self.refresh_lock.lock().await;
        self.refreshing.store(true, Ordering::Relaxed);
        *self.last_attempt.lock().unwrap() = Some(Instant::now());
        // Komunikaty od autorów idą osobno - mają dotrzeć także wtedy, gdy panel nie odpowiada.
        let (res, app_notices) = tokio::join!(self.refresh_inner(), crate::update::app_notices());
        match app_notices {
            Ok(list) => {
                let mut store = self.notices.lock().unwrap();
                if store.replace_app(list) {
                    self.files.save("notices.json", &*store);
                }
            }
            Err(e) => log::warn!("nie udało się pobrać komunikatów aplikacji: {e}"),
        }
        self.refreshing.store(false, Ordering::Relaxed);
        match &res {
            Ok(()) => {
                self.offline.store(false, Ordering::Relaxed);
                self.failures.store(0, Ordering::Relaxed);
            }
            Err(e) => {
                log::warn!("odświeżanie nieudane: {e}");
                self.offline.store(matches!(e, RefreshError::Network(_)), Ordering::Relaxed);
                self.failures.fetch_add(1, Ordering::Relaxed);
            }
        }
        let res = res.map_err(|e| e.to_string());
        *self.last_error.lock().unwrap() = res.as_ref().err().cloned();
        res
    }

    async fn refresh_inner(&self) -> Result<(), RefreshError> {
        #[cfg(debug_assertions)]
        let dev = std::env::var("WD_SESSION").is_ok();
        #[cfg(not(debug_assertions))]
        let dev = false;
        if !self.client.has_credentials() && store::load_session().is_none() && !dev {
            return Err(RefreshError::Other("Ustaw login i hasło do wygodnadieta.pl w ustawieniach.".into()));
        }
        let page = self.client.orders().await?;
        if let Some(s) = self.client.session_cookie() {
            store::save_session(&s);
        }
        let now = Utc::now();
        let today = Local::now().date_naive();
        let has_flex = page.days.iter().any(|d| d.flex && d.date >= today);
        let options = if has_flex { Some(self.client.flex_options().await?) } else { None };

        let previous = self.snapshot.lock().unwrap().menus.clone();
        let mut menus = HashMap::new();
        if let Some(o) = &options {
            for d in page.days.iter().filter(|d| d.flex && cutoff::in_window(d.date, o)) {
                if let Some(mut m) = self.client.day_menu(d.date, &d.pid).await? {
                    m.fetched_at = Some(now);
                    // Od razu na dysk: to może być ostatni raz, gdy panel zwraca menu tego dnia.
                    self.archive.save_menu(d, &m);
                    menus.insert(archive::day_key(d), m);
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        }
        // Dni od dziś, których panel już nie zwraca (po terminie) - z archiwum.
        for d in page.days.iter().filter(|d| d.date >= today) {
            let key = archive::day_key(d);
            if menus.contains_key(&key) {
                continue;
            }
            if let Some(mut m) = previous.get(&key).cloned().or_else(|| self.archive.load_menu(&key)) {
                m.pid = d.pid.clone();
                m.source = MenuSource::Archive;
                menus.insert(key, m);
            }
        }

        // Dania z dostawy i oceny. Błąd tutaj nie psuje reszty odświeżenia.
        let recent = self.missing_recent_days(&page, today);
        if let Err(e) = self.fetch_my_menu(&recent).await {
            log::warn!("nie udało się pobrać dań z dostawy i ocen: {e}");
        }

        // Komunikaty z panelu - też opcjonalne, pokazywane dyskretnie przy dzwonku.
        match self.client.notices().await {
            Ok(list) => {
                let mut store = self.notices.lock().unwrap();
                if store.replace(list) {
                    self.files.save("notices.json", &*store);
                }
            }
            Err(e) => log::warn!("nie udało się pobrać komunikatów: {e}"),
        }

        self.with_local(|l| l.prune(today));
        self.files.save("cache.json", &CachedSnapshot { at: Some(now), page: Some(page.clone()), options: options.clone() });
        *self.snapshot.lock().unwrap() = Snapshot { at: Some(now), page: Some(page), options, menus };
        self.prune(today);
        Ok(())
    }

    /// Niedawne dni dostawy (do dwóch tygodni wstecz i dziś), których dań aplikacja
    /// jeszcze nie ma zapisanych - żeby historia była pełna także po przerwie.
    fn missing_recent_days(&self, page: &OrdersPage, today: NaiveDate) -> Vec<NaiveDate> {
        let store = self.my_menu.lock().unwrap();
        let from = today - chrono::Duration::days(14);
        let mut days: Vec<NaiveDate> =
            page.days.iter().map(|d| d.date).filter(|d| *d >= from && *d <= today && !store.days.contains_key(d)).collect();
        days.sort();
        days.dedup();
        days
    }

    /// Pobiera dania z dostawy i oceny: dni, które panel pozwala ocenić, oraz `extra`.
    async fn fetch_my_menu(&self, extra: &[NaiveDate]) -> Result<(), wd_core::Error> {
        let days = self.client.my_menu(extra).await?;
        let mut store = self.my_menu.lock().unwrap();
        store.merge(days, Utc::now());
        self.files.save("mymenu.json", &*store);
        Ok(())
    }

    /// Komunikaty z panelu, od najnowszego.
    pub fn notice_list(&self) -> Vec<NoticeView> {
        let store = self.notices.lock().unwrap();
        let view = |n: &wd_core::Notice, source| NoticeView { unread: store.is_unread(n), notice: n.clone(), source };
        let mut list: Vec<NoticeView> =
            store.app_current().map(|n| view(n, "app")).chain(store.notices.iter().map(|n| view(n, "panel"))).collect();
        list.sort_by(|a, b| b.notice.published_at.cmp(&a.notice.published_at));
        list
    }

    /// Zamyka komunikat w panelu wygodnadieta.pl - tylko znany, jeszcze niezamknięty.
    pub async fn dismiss_notice(&self, id: &str) -> Result<(), String> {
        let known = self.notices.lock().unwrap().notices.iter().any(|n| n.id == id && !n.dismissed);
        if !known {
            return Err("Tego komunikatu nie ma już na liście - odśwież aplikację.".into());
        }
        self.client.dismiss_notice(id).await.map_err(|e| e.to_string())?;
        let mut store = self.notices.lock().unwrap();
        store.set_dismissed(id);
        self.files.save("notices.json", &*store);
        Ok(())
    }

    /// Użytkownik otworzył listę komunikatów - gasimy znacznik przy dzwonku (tylko lokalnie).
    pub fn mark_notices_seen(&self) {
        let mut store = self.notices.lock().unwrap();
        if store.mark_seen() {
            self.files.save("notices.json", &*store);
        }
    }

    /// Raz dziennie usuwa dane starsze niż ustawiony limit historii.
    fn prune(&self, today: NaiveDate) {
        {
            let mut last = self.last_prune.lock().unwrap();
            if *last == Some(today) {
                return;
            }
            *last = Some(today);
        }
        let days = self.settings().history_days;
        let limit = (days > 0).then(|| today - chrono::Duration::days(days as i64));
        let keep: HashSet<String> = {
            let mut store = self.my_menu.lock().unwrap();
            if let Some(limit) = limit {
                store.prune(limit);
                self.files.save("mymenu.json", &*store);
            }
            store
                .days
                .values()
                .flatten()
                .flat_map(|d| d.meals.iter())
                .filter_map(|m| m.rating.as_ref().map(|r| r.menu_name_id.clone()))
                .collect()
        };
        self.archive.prune(limit, &keep);
    }

    // ---------- menu dnia ----------

    /// Zapamiętuje świeże menu dnia (po pobraniu albo po wyborze dania) - w pamięci i na dysku.
    pub fn put_menu(&self, mut menu: DayMenu, changed_by_user: bool) {
        menu.fetched_at = Some(Utc::now());
        menu.source = MenuSource::Live;
        let Some(day) = self.page_day(menu.date, &menu.pid) else { return };
        self.archive.save_menu(&day, &menu);
        let mut s = self.snapshot.lock().unwrap();
        if changed_by_user {
            if let Some(d) = s.page.as_mut().and_then(|p| p.days.iter_mut().find(|d| d.date == menu.date && d.pid == menu.pid)) {
                d.server_flag = true;
            }
        }
        s.menus.insert(archive::day_key(&day), menu);
    }

    /// Menu dnia do pokazania w UI. Kolejność źródeł: panel (gdy dzień jest w oknie
    /// wyboru), pamięć, archiwum na dysku, strona „Twoje menu”.
    pub async fn day_menu(&self, date: NaiveDate, pid: &str, fresh: bool) -> Result<Option<DayMenu>, String> {
        let day = self.page_day(date, pid);
        let now = Utc::now();
        let opts = self.snapshot.lock().unwrap().options.clone();
        let t = day.as_ref().map(|d| timing(d, opts.as_ref(), now));
        let key = day.as_ref().map(archive::day_key).or_else(|| self.archive.find(date, pid).map(|m| m.key()));
        let cached = key.as_ref().and_then(|k| self.snapshot.lock().unwrap().menus.get(k).cloned());

        let in_window = t.as_ref().is_some_and(|t| t.in_window);
        if in_window && (fresh || cached.is_none()) {
            match self.client.day_menu(date, pid).await {
                Ok(Some(m)) => self.put_menu(m, false),
                Ok(None) => {}
                // Bez sieci pokazujemy to, co mamy; błąd tylko wtedy, gdy nie mamy nic.
                Err(e) if cached.is_none() && key.as_ref().is_none_or(|k| !self.archive.contains(k)) => {
                    if self.my_menu.lock().unwrap().days.contains_key(&date) {
                        log::warn!("menu {date} z panelu niedostępne ({e}) - pokazuję „Twoje menu”");
                    } else {
                        return Err(e.to_string());
                    }
                }
                Err(e) => log::warn!("menu {date} z panelu niedostępne ({e}) - pokazuję zapisaną kopię"),
            }
        }
        Ok(self.composed_menu(date, pid))
    }

    /// Menu dnia z danych lokalnych, uzupełnione o to, co faktycznie jest w dostawie, i oceny.
    pub fn composed_menu(&self, date: NaiveDate, pid: &str) -> Option<DayMenu> {
        let day = self.page_day(date, pid);
        let meta = day.as_ref().map(Meta::of).or_else(|| self.archive.find(date, pid));
        let base = meta.as_ref().and_then(|m| {
            let key = m.key();
            let mem = self.snapshot.lock().unwrap().menus.get(&key).cloned();
            mem.or_else(|| {
                self.archive.load_menu(&key).map(|mut x| {
                    x.source = MenuSource::Archive;
                    x
                })
            })
        });
        let opts = self.snapshot.lock().unwrap().options.clone();
        let editable = day.as_ref().is_some_and(|d| timing(d, opts.as_ref(), Utc::now()).editable);
        let diet = meta.as_ref().map(|m| m.diet.clone()).unwrap_or_default();
        let composed = {
            let store = self.my_menu.lock().unwrap();
            compose(base, store.day(date, &diet), date, pid, editable)
        };
        if let Some(m) = &composed {
            self.remember_images(m);
        }
        composed
    }

    /// Podaje klientowi adresy zdjęć z menu (także z archiwum), żeby dało się je pobrać.
    fn remember_images(&self, menu: &DayMenu) {
        for v in menu.meals.iter().flat_map(|m| m.variants.iter()) {
            if let Some(url) = &v.image {
                self.client.remember_image(&format!("p{}", v.id), url);
            }
            for a in &v.attributes {
                if let Some(url) = &a.icon {
                    self.client.remember_image(&format!("a{}", a.id), url);
                }
            }
        }
    }

    // ---------- oceny ----------

    /// Zapisuje ocenę dania i sprawdza na stronie „Twoje menu”, że się utrwaliła.
    pub async fn rate(&self, date: NaiveDate, pid: &str, menu_name_id: &str, rating: u8, comment: &str) -> Result<DayMenu, String> {
        let comment = comment.trim();
        // Przed zapisem bierzemy świeży stan dnia z panelu (czy danie da się jeszcze ocenić).
        let stale = self
            .my_menu
            .lock()
            .unwrap()
            .fetched_at
            .is_none_or(|t| t.with_timezone(&Local).date_naive() != Local::now().date_naive());
        if stale {
            self.fetch_my_menu(&[date]).await.map_err(|e| e.to_string())?;
        }
        let slot: RatingSlot = {
            let mut store = self.my_menu.lock().unwrap();
            let live = store.live_dates.contains(&date);
            store
                .slot_mut(date, menu_name_id)
                .filter(|s| live && s.editable)
                .map(|s| s.clone())
                .ok_or("Tego dania nie można już ocenić - panel przyjmuje oceny tylko przez kilka dni po dostawie.")?
        };

        self.client.rate(date, &slot, rating, comment).await.map_err(|e| e.to_string())?;

        let saved = |store: &mut MyMenuStore| {
            if let Some(s) = store.slot_mut(date, menu_name_id) {
                s.rating = rating;
                s.comment = comment.to_string();
            }
        };
        match self.fetch_my_menu(&[date]).await {
            Ok(()) => {
                let mut store = self.my_menu.lock().unwrap();
                let now = store.slot_mut(date, menu_name_id).map(|s| s.rating);
                if now != Some(rating) {
                    return Err(format!(
                        "Ocena się nie utrwaliła (panel pokazuje {}). Sprawdź w panelu na stronie.",
                        now.map_or("brak dania".to_string(), |r| format!("{r}/5"))
                    ));
                }
                // Strona nie zawsze odsyła uwagi - zostawiamy te, które właśnie wysłaliśmy.
                saved(&mut store);
                self.files.save("mymenu.json", &*store);
            }
            Err(e) => {
                log::warn!("ocena zapisana, ale nie udało się jej zweryfikować: {e}");
                let mut store = self.my_menu.lock().unwrap();
                saved(&mut store);
                self.files.save("mymenu.json", &*store);
            }
        }
        self.composed_menu(date, pid).ok_or_else(|| "Ocena zapisana.".to_string())
    }

    // ---------- zdjęcia ----------

    /// Obrazek dla protokołu `wdimg`: `/p/{id}[/{wersja}]` (zdjęcie dania) albo
    /// `/a/{id}` (ikona atrybutu). Najpierw z dysku, potem z sieci (z zapisem na dysk).
    pub async fn image(&self, path: &str) -> Option<(Vec<u8>, &'static str)> {
        let mut parts = path.trim_matches('/').split('/');
        let (kind, id, version) = (parts.next()?, parts.next()?, parts.next().filter(|v| *v != "0"));
        let digits = |s: &str| !s.is_empty() && s.len() <= 12 && s.chars().all(|c| c.is_ascii_digit());
        if !matches!(kind, "p" | "a") || !digits(id) || version.is_some_and(|v| !digits(v)) || parts.next().is_some() {
            return None;
        }
        let base = format!("{kind}{id}");
        let version = if kind == "p" { version } else { None };
        if !self.archive.has_photo(&base, version) {
            let _slot = self.image_slots.acquire().await.ok()?;
            if !self.archive.has_photo(&base, version) {
                let fetched = match kind {
                    "p" => self.client.photo(id, version).await,
                    _ => self.client.attribute_icon(id.parse().ok()?).await,
                };
                match fetched {
                    Ok(bytes) => self.archive.store_photo(&base, version, &bytes),
                    Err(e) => log::debug!("obrazek {base}: {e}"),
                }
            }
        }
        // Bez sieci wystarczy starsza wersja zdjęcia.
        let bytes = self.archive.read_photo(&base)?;
        let mime = wd_core::client::image_mime(&bytes)?;
        Some((bytes, mime))
    }

    /// Pobiera w tle zdjęcia wszystkich dań z dostępnych menu - żeby podgląd działał offline.
    pub async fn prefetch_images(&self) {
        if self.prefetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut wanted: Vec<String> = Vec::new();
        {
            let s = self.snapshot.lock().unwrap();
            for v in s.menus.values().flat_map(|m| m.meals.iter()).flat_map(|m| m.variants.iter()) {
                if !v.id.is_empty() {
                    wanted.push(format!("/p/{}/{}", v.id, v.photo_version.as_deref().unwrap_or("0")));
                }
                wanted.extend(v.attributes.iter().map(|a| format!("/a/{}", a.id)));
            }
        }
        {
            let store = self.my_menu.lock().unwrap();
            let live = store.live_dates.clone();
            for r in live.iter().filter_map(|d| store.days.get(d)).flatten().flat_map(|d| d.meals.iter()).filter_map(|m| m.rating.as_ref()) {
                wanted.push(format!("/p/{}", r.menu_name_id));
            }
        }
        wanted.sort();
        wanted.dedup();
        let mut failures = 0;
        for path in wanted {
            let mut parts = path.trim_matches('/').split('/');
            let (kind, id, version) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().filter(|v| *v != "0"));
            if self.archive.has_photo(&format!("{kind}{id}"), if kind == "p" { version } else { None }) {
                continue;
            }
            if self.image(&path).await.is_none() {
                failures += 1;
                if failures >= 5 {
                    break; // brak sieci albo serwer odmawia - spróbujemy przy następnym odświeżeniu
                }
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
        self.prefetching.store(false, Ordering::SeqCst);
    }

    // ---------- aktualizacje ----------

    /// Sprawdza na GitHubie, czy jest nowsze wydanie, i zapamiętuje wynik.
    pub async fn check_update(&self) -> crate::update::UpdateInfo {
        use crate::update::{self, CheckError};
        let result = update::latest_release().await;
        let mut info = self.update.lock().unwrap();
        info.checked_at = Some(Utc::now());
        info.error = None;
        match result {
            Ok(r) => {
                info.available = update::is_newer(&r.version, &info.current);
                info.can_install = info.available && r.installer.is_some();
                info.latest = Some(r.version);
                info.notes = r.notes;
                info.published_at = r.published_at;
                *self.update_asset.lock().unwrap() = r.installer.filter(|_| info.available);
            }
            Err(CheckError::NoRelease) => info.error = Some("Na GitHubie nie ma jeszcze żadnego wydania.".into()),
            Err(CheckError::RateLimited) => {
                info.error = Some("GitHub chwilowo ogranicza liczbę zapytań z tego adresu - spróbuj za godzinę.".into())
            }
            Err(CheckError::Other(e)) => info.error = Some(e),
        }
        info.clone()
    }

    /// Pobiera i sprawdza instalator nowej wersji. Zwraca ścieżkę gotowego pliku.
    pub async fn download_update(&self) -> Result<std::path::PathBuf, String> {
        let asset = self.update_asset.lock().unwrap().clone().ok_or("Najpierw sprawdź, czy jest nowa wersja.")?;
        crate::update::download(&asset).await
    }

    pub fn storage(&self) -> Usage {
        self.archive.usage()
    }

    // ---------- przegląd ----------

    pub fn overview(&self) -> Overview {
        let snap = self.snapshot.lock().unwrap().clone();
        let local = self.local.lock().unwrap().clone();
        let my = self.my_menu.lock().unwrap().clone();
        let settings = self.settings();
        let now = Utc::now();
        let today = Local::now().date_naive();
        let opts = snap.options.as_ref();

        let rates = |date: NaiveDate, diet: &str| -> (usize, usize) {
            match my.day(date, diet) {
                Some((d, true)) => {
                    let slots: Vec<&RatingSlot> = d.meals.iter().filter_map(|m| m.rating.as_ref()).filter(|r| r.editable).collect();
                    (slots.len(), slots.iter().filter(|r| r.rating > 0).count())
                }
                _ => (0, 0),
            }
        };

        let mut days = Vec::new();
        let mut past: Vec<DayStatus> = Vec::new();
        for d in snap.page.iter().flat_map(|p| p.days.iter()) {
            let key = archive::day_key(d);
            let (rate_total, rate_done) = rates(d.date, &d.diet);
            let loc = local.day(&local_key(d));
            if d.date < today {
                let has_menu = self.archive.contains(&key) || my.days.contains_key(&d.date);
                if has_menu {
                    past.push(DayStatus {
                        date: d.date,
                        weekday: d.weekday.clone(),
                        pid: d.pid.clone(),
                        order_id: d.order_id.clone(),
                        diet: d.diet.clone(),
                        delivery_hour: d.delivery_hour.clone(),
                        flex: d.flex,
                        server_flag: d.server_flag,
                        chosen: None,
                        total: None,
                        deadline: None,
                        in_window: false,
                        editable: false,
                        state: DayState::Delivered,
                        local: loc,
                        has_menu,
                        rate_total,
                        rate_done,
                    });
                }
                continue;
            }
            let t = timing(d, opts, now);
            let base = snap.menus.get(&key);
            // Po terminie liczy się to, co jest w dostawie („Twoje menu”), nie ostatni znany wybór.
            let menu = if t.editable {
                base.cloned()
            } else {
                compose(base.cloned(), my.day(d.date, &d.diet), d.date, &d.pid, false)
            };
            let chosen = menu.as_ref().map(|m| m.chosen_count());
            let total = menu.as_ref().map(|m| m.meals.len());
            let state = if !d.flex {
                DayState::NoChoice
            } else if !t.in_window && opts.is_some_and(|o| d.date > o.maximum_date) {
                DayState::NotYetAvailable
            } else if !t.editable {
                DayState::Locked
            } else if chosen.is_some() && chosen == total {
                DayState::Done
            } else if settings.flag_counts_as_done && d.server_flag {
                DayState::Done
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
                deadline: t.deadline,
                in_window: t.in_window,
                editable: t.editable,
                state,
                local: loc,
                has_menu: menu.is_some(),
                rate_total,
                rate_done,
            });
        }

        // Minione dni, których panel już nie ma na liście zamówień: z archiwum i „Twojego menu”.
        let mut seen: HashSet<String> = past.iter().map(|d| archive::key(d.date, &d.order_id, "")).collect();
        let mut seen_dates: HashSet<NaiveDate> = past.iter().map(|d| d.date).collect();
        let known: HashSet<String> = snap.page.iter().flat_map(|p| p.days.iter()).map(archive::day_key).collect();
        for m in self.archive.metas().into_iter().filter(|m| m.date < today && !known.contains(&m.key())) {
            if !seen.insert(archive::key(m.date, &m.order_id, "")) {
                continue;
            }
            seen_dates.insert(m.date);
            let (rate_total, rate_done) = rates(m.date, &m.diet);
            past.push(past_status(&m, local.day(&LocalKey { key: m.key(), legacy: None }), rate_total, rate_done));
        }
        for (date, list) in my.days.iter().filter(|(d, _)| **d < today && !seen_dates.contains(*d)) {
            let Some(first) = list.first() else { continue };
            let meta = Meta {
                date: *date,
                pid: String::new(),
                order_id: String::new(),
                product_id: String::new(),
                diet: first.diet.clone(),
                delivery_hour: String::new(),
                weekday: String::new(),
            };
            let (rate_total, rate_done) = rates(*date, &first.diet);
            past.push(past_status(&meta, DayLocal::default(), rate_total, rate_done));
        }
        past.sort_by(|a, b| b.date.cmp(&a.date));

        let pending: Vec<&DayStatus> = days.iter().filter(|d| d.needs_action()).collect();
        let rate_pending = days.iter().chain(past.iter()).map(|d| d.rate_total - d.rate_done).sum();
        Overview {
            updated_at: snap.at,
            logged_in: self.client.is_logged_in(),
            has_credentials: self.client.has_credentials(),
            login: self.login_name.lock().unwrap().clone(),
            error: self.last_error.lock().unwrap().clone(),
            offline: self.offline.load(Ordering::Relaxed),
            writes_locked: self.client.writes_locked(),
            options: snap.options.clone(),
            orders: snap.page.as_ref().map(|p| p.orders.clone()).unwrap_or_default(),
            pending_count: pending.len(),
            next_deadline: pending.iter().filter_map(|d| d.deadline).min(),
            rate_pending,
            notices_unread: self.notices.lock().unwrap().unread(),
            days,
            past,
            refreshing: self.refreshing.load(Ordering::Relaxed),
        }
    }
}

fn past_status(m: &Meta, local: DayLocal, rate_total: usize, rate_done: usize) -> DayStatus {
    DayStatus {
        date: m.date,
        weekday: m.weekday.clone(),
        pid: m.pid.clone(),
        order_id: m.order_id.clone(),
        diet: m.diet.clone(),
        delivery_hour: m.delivery_hour.clone(),
        flex: true,
        server_flag: false,
        chosen: None,
        total: None,
        deadline: None,
        in_window: false,
        editable: false,
        state: DayState::Delivered,
        local,
        has_menu: true,
        rate_total,
        rate_done,
    }
}

#[derive(Debug)]
enum RefreshError {
    /// Brak połączenia / błąd transportu - dane lokalne nadal są aktualne „na ile się da”.
    Network(String),
    Other(String),
}

impl std::fmt::Display for RefreshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RefreshError::Network(e) | RefreshError::Other(e) => f.write_str(e),
        }
    }
}

impl From<wd_core::Error> for RefreshError {
    fn from(e: wd_core::Error) -> Self {
        match e {
            wd_core::Error::Http(_) => RefreshError::Network("Brak połączenia z wygodnadieta.pl - pokazuję dane zapisane lokalnie.".into()),
            other => RefreshError::Other(other.to_string()),
        }
    }
}
