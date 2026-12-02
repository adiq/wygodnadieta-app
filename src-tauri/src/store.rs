//! Trwałe dane: ustawienia, stan lokalny dni (JSON w katalogu aplikacji)
//! oraz dane logowania (Menedżer poświadczeń Windows przez `keyring`).

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const KEYRING_SERVICE: &str = "WygodnaReminder";
const KEYRING_CREDS: &str = "credentials";
const KEYRING_SESSION: &str = "session";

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
        }
    }
}

/// Lokalny stan dnia (klucz: `YYYY-MM-DD|pid`).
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

impl LocalState {
    pub fn key(date: &str, pid: &str) -> String {
        format!("{date}|{pid}")
    }
    pub fn day_mut(&mut self, date: &str, pid: &str) -> &mut DayLocal {
        self.days.entry(Self::key(date, pid)).or_default()
    }
    pub fn day(&self, date: &str, pid: &str) -> DayLocal {
        self.days.get(&Self::key(date, pid)).cloned().unwrap_or_default()
    }
    /// Usuwa wpisy starsze niż 60 dni.
    pub fn prune(&mut self, today: chrono::NaiveDate) {
        let limit = today - chrono::Duration::days(60);
        self.days.retain(|k, _| {
            k.split('|')
                .next()
                .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
                .is_none_or(|d| d >= limit)
        });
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
