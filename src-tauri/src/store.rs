//! Trwałe dane: ustawienia, stan lokalny dni (JSON w katalogu aplikacji)
//! oraz dane logowania (Menedżer poświadczeń Windows przez `keyring`).

use chrono::{DateTime, NaiveDate, Utc};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use wd_core::MyMenuDay;
use std::path::{Path, PathBuf};

const KEYRING_SERVICE: &str = "WygodnaReminder";
const KEYRING_CREDS: &str = "credentials";
const KEYRING_SESSION: &str = "session";
const KEYRING_GITHUB: &str = "github-token";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Co ile godzin sprawdzać panel (poza okresami „pilnymi”).
    pub check_interval_hours: u32,
    /// Progi przypomnień przed terminem wyboru (w godzinach).
    pub remind_hours_before: Vec<u32>,
    /// Codzienne podsumowanie o tej godzinie (0-23), `None` = wyłączone.
    pub daily_digest_hour: Option<u32>,
    /// Powiadomienie, gdy pojawi się menu na nowy dzień.
    pub notify_new_menu: bool,
    /// Cisza nocna (godziny lokalne) - wyjątek: ostatni próg przed terminem.
    pub quiet_from: u32,
    pub quiet_to: u32,
    /// Uruchamiaj z Windows.
    pub autostart: bool,
    /// Traktuj dzień jako „OK”, gdy flaga serwera = 1, nawet jeśli nie wszystkie posiłki mają wybór.
    pub flag_counts_as_done: bool,
    /// Ile dni wstecz trzymać zapisane menu i zdjęcia (0 = bez limitu).
    pub history_days: u32,
    /// Sprawdzaj nowe wersje aplikacji i proponuj aktualizację.
    pub auto_update_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            check_interval_hours: 3,
            remind_hours_before: vec![48, 24, 6, 2],
            daily_digest_hour: Some(19),
            notify_new_menu: true,
            quiet_from: 22,
            quiet_to: 8,
            autostart: true,
            flag_counts_as_done: false,
            history_days: 90,
            auto_update_check: true,
        }
    }
}

/// Lokalny stan dnia. Klucz: `YYYY-MM-DD_zamówienie_produkt` (jak w archiwum menu);
/// starsze wersje używały `YYYY-MM-DD|pid`, ale `pid` potrafi się zmienić po stronie panelu.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DayLocal {
    /// Kiedy menu dnia otwarto w aplikacji (RFC 3339).
    pub opened_at: Option<String>,
    /// Kiedy w aplikacji zmieniono wybór.
    pub changed_at: Option<String>,
    /// Użytkownik świadomie zostawia wybór domyślny („wg preferencji”).
    pub accept_default: bool,
    /// Wysłane już progi przypomnień (np. "48", "24").
    pub notified: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalState {
    pub days: BTreeMap<String, DayLocal>,
    /// Ostatnia znana `maximum_date` - do powiadomień o nowym menu.
    pub last_max_date: Option<String>,
    /// Data (YYYY-MM-DD) ostatniego codziennego podsumowania.
    pub last_digest: Option<String>,
}

/// Klucz stanu lokalnego dnia: stabilny + ewentualny klucz ze starszej wersji.
#[derive(Debug, Clone)]
pub struct LocalKey {
    pub key: String,
    pub legacy: Option<String>,
}

impl LocalState {
    pub fn day_mut(&mut self, k: &LocalKey) -> &mut DayLocal {
        if !self.days.contains_key(&k.key) {
            if let Some(old) = k.legacy.as_ref().and_then(|l| self.days.remove(l)) {
                self.days.insert(k.key.clone(), old);
            }
        }
        self.days.entry(k.key.clone()).or_default()
    }
    pub fn day(&self, k: &LocalKey) -> DayLocal {
        self.days
            .get(&k.key)
            .or_else(|| k.legacy.as_ref().and_then(|l| self.days.get(l)))
            .cloned()
            .unwrap_or_default()
    }
    /// Usuwa wpisy starsze niż 60 dni.
    pub fn prune(&mut self, today: NaiveDate) {
        let limit = today - chrono::Duration::days(60);
        self.days.retain(|k, _| {
            k.get(..10).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).is_none_or(|d| d >= limit)
        });
    }
}

/// Komunikaty z panelu i to, które z nich użytkownik już widział w aplikacji.
/// „Widziane” trzymamy lokalnie; zamknięcie w panelu to osobna, jawna akcja użytkownika.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NoticeStore {
    pub notices: Vec<wd_core::Notice>,
    /// Komunikaty od autorów aplikacji (z repozytorium na GitHubie).
    pub app: Vec<wd_core::release::AppNotice>,
    pub seen: std::collections::BTreeSet<String>,
}

/// Po tylu dniach komunikat od autorów jest traktowany jako przeczytany.
pub const APP_NOTICE_FRESH_DAYS: i64 = 30;

impl NoticeStore {
    pub fn is_unread(&self, n: &wd_core::Notice) -> bool {
        // Starsze komunikaty od autorów nie świecą się jako nowe, np. po świeżej instalacji.
        let stale = n.id.starts_with("app:")
            && n.published_at.is_some_and(|t| Utc::now() - t > chrono::Duration::days(APP_NOTICE_FRESH_DAYS));
        !n.dismissed && !stale && !self.seen.contains(&n.id)
    }

    /// Po zamknięciu komunikatu w panelu.
    pub fn set_dismissed(&mut self, id: &str) {
        if let Some(n) = self.notices.iter_mut().find(|n| n.id == id) {
            n.dismissed = true;
        }
    }

    /// Komunikaty od autorów, które dotyczą tej wersji aplikacji.
    pub fn app_current(&self) -> impl Iterator<Item = &wd_core::Notice> {
        self.app.iter().filter(|n| n.applies_to(env!("CARGO_PKG_VERSION"))).map(|n| &n.notice)
    }

    pub fn unread(&self) -> usize {
        self.notices.iter().chain(self.app_current()).filter(|n| self.is_unread(n)).count()
    }

    pub fn replace_app(&mut self, fetched: Vec<wd_core::release::AppNotice>) -> bool {
        let changed = self.app != fetched;
        self.app = fetched;
        changed
    }

    /// Podmienia listę na świeżo pobraną; zwraca `true`, gdy coś się zmieniło.
    pub fn replace(&mut self, fetched: Vec<wd_core::Notice>) -> bool {
        // Znaczniki „widziane” zostają także dla komunikatów spoza pierwszej strony historii.
        if self.seen.len() > 500 {
            self.seen.retain(|id| id.starts_with("app:") || fetched.iter().any(|n| &n.id == id));
        }
        let changed = self.notices != fetched;
        self.notices = fetched;
        changed
    }

    /// Oznacza wszystko jako widziane; zwraca `true`, gdy coś było nieprzeczytane.
    pub fn mark_seen(&mut self) -> bool {
        let ids: Vec<String> = self.notices.iter().chain(self.app_current()).filter(|n| self.is_unread(n)).map(|n| n.id.clone()).collect();
        let any = !ids.is_empty();
        self.seen.extend(ids);
        any
    }
}

/// Zapisane lokalnie dni ze strony „Twoje menu” (dania z dostawy i oceny).
/// Strona pokazuje tylko kilkanaście dni, więc starsze trzymamy sami.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MyMenuStore {
    pub fetched_at: Option<DateTime<Utc>>,
    /// Dni obecne na stronie przy ostatnim pobraniu - tylko dla nich panel przyjmuje oceny.
    pub live_dates: Vec<NaiveDate>,
    pub days: BTreeMap<NaiveDate, Vec<MyMenuDay>>,
}

impl MyMenuStore {
    /// Scala świeżo pobraną stronę z zapisanymi dniami.
    pub fn merge(&mut self, fetched: Vec<MyMenuDay>, now: DateTime<Utc>) {
        let mut fresh: BTreeMap<NaiveDate, Vec<MyMenuDay>> = BTreeMap::new();
        for d in fetched {
            fresh.entry(d.date).or_default().push(d);
        }
        for (date, mut list) in fresh.clone() {
            // Strona nie zawsze odsyła uwagi wpisane przy ocenie - nie gubimy tych, które znamy.
            if let Some(old) = self.days.get(&date) {
                let known: Vec<(&str, &str)> = old
                    .iter()
                    .flat_map(|d| d.meals.iter())
                    .filter_map(|m| m.rating.as_ref())
                    .filter(|r| !r.comment.is_empty())
                    .map(|r| (r.menu_name_id.as_str(), r.comment.as_str()))
                    .collect();
                for r in list.iter_mut().flat_map(|d| d.meals.iter_mut()).filter_map(|m| m.rating.as_mut()) {
                    if r.comment.is_empty() && r.rating > 0 {
                        if let Some((_, c)) = known.iter().find(|(id, _)| *id == r.menu_name_id) {
                            r.comment = c.to_string();
                        }
                    }
                }
            }
            self.days.insert(date, list);
        }
        self.live_dates = fresh.into_keys().collect();
        self.fetched_at = Some(now);
    }

    /// Dzień z dostawy pasujący do diety (gdy tego samego dnia są dwie diety).
    /// Drugi element: czy dzień jest na aktualnej stronie (można oceniać).
    pub fn day(&self, date: NaiveDate, diet: &str) -> Option<(&MyMenuDay, bool)> {
        let list = self.days.get(&date)?;
        let d = list.iter().find(|d| d.diet.trim().eq_ignore_ascii_case(diet.trim())).or_else(|| list.first())?;
        Some((d, self.live_dates.contains(&date)))
    }

    pub fn slot_mut(&mut self, date: NaiveDate, menu_name_id: &str) -> Option<&mut wd_core::RatingSlot> {
        self.days
            .get_mut(&date)?
            .iter_mut()
            .flat_map(|d| d.meals.iter_mut())
            .filter_map(|m| m.rating.as_mut())
            .find(|r| r.menu_name_id == menu_name_id)
    }

    pub fn prune(&mut self, limit: NaiveDate) {
        self.days.retain(|d, _| *d >= limit);
    }
}

pub struct Files {
    dir: PathBuf,
}

impl Files {
    pub fn new(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        Self { dir }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    pub fn load<T: DeserializeOwned + Default>(&self, name: &str) -> T {
        read_json(&self.path(name)).unwrap_or_default()
    }
    pub fn save<T: Serialize>(&self, name: &str, value: &T) {
        let p = self.path(name);
        let tmp = p.with_extension("tmp");
        if let Ok(s) = serde_json::to_string_pretty(value) {
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    }
}

fn read_json<T: DeserializeOwned>(p: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

#[derive(Serialize, Deserialize)]
struct StoredCreds {
    login: String,
    password: String,
}

fn entry(name: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, name).ok()
}

pub fn load_credentials() -> Option<wd_core::Credentials> {
    let s = entry(KEYRING_CREDS)?.get_password().ok()?;
    let c: StoredCreds = serde_json::from_str(&s).ok()?;
    Some(wd_core::Credentials { login: c.login, password: c.password })
}

pub fn save_credentials(c: &wd_core::Credentials) -> Result<(), String> {
    let s = serde_json::to_string(&StoredCreds { login: c.login.clone(), password: c.password.clone() })
        .map_err(|e| e.to_string())?;
    entry(KEYRING_CREDS)
        .ok_or("Menedżer poświadczeń niedostępny")?
        .set_password(&s)
        .map_err(|e| format!("nie udało się zapisać w Menedżerze poświadczeń: {e}"))
}

pub fn delete_credentials() {
    if let Some(e) = entry(KEYRING_CREDS) {
        let _ = e.delete_credential();
    }
    if let Some(e) = entry(KEYRING_SESSION) {
        let _ = e.delete_credential();
    }
}

pub fn load_session() -> Option<String> {
    entry(KEYRING_SESSION)?.get_password().ok()
}

pub fn save_session(v: &str) {
    if let Some(e) = entry(KEYRING_SESSION) {
        let _ = e.set_password(v);
    }
}

/// Wersje sprzed upublicznienia repozytorium trzymały tu token GitHuba. Już go nie
/// używamy, więc sprzątamy wpis z Menedżera poświadczeń.
pub fn forget_github_token() {
    if let Some(e) = entry(KEYRING_GITHUB) {
        let _ = e.delete_credential();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wd_core::release::AppNotice;
    use wd_core::Notice;

    fn notice(id: &str, days_ago: i64, dismissed: bool) -> Notice {
        Notice { id: id.into(), title: "t".into(), text: String::new(), published_at: Some(Utc::now() - chrono::Duration::days(days_ago)), dismissed }
    }

    #[test]
    fn unread_notices() {
        let app = |id: &str, days| AppNotice { notice: notice(id, days, false), min_version: None, max_version: None };
        let mut s = NoticeStore {
            notices: vec![notice("1", 90, false), notice("2", 1, true)],
            app: vec![app("app:nowy", 3), app("app:stary", 31), AppNotice { max_version: Some("0.0.1".into()), ..app("app:inna-wersja", 1) }],
            ..Default::default()
        };
        // Z panelu: niezamknięty liczy się bez względu na wiek; od autorów: tylko świeży i dla tej wersji.
        assert_eq!(s.unread(), 2);
        assert!(s.mark_seen());
        assert_eq!(s.unread(), 0);
        assert!(!s.mark_seen());
        s.notices.push(notice("3", 0, false));
        assert_eq!(s.unread(), 1);
        s.set_dismissed("3");
        assert_eq!(s.unread(), 0);
    }
}
