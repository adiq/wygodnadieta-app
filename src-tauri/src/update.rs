//! Aktualizacje aplikacji z GitHub Releases.
//!
//! Aplikacja pyta API GitHuba o najnowsze wydanie, porównuje wersję i - po kliknięciu
//! przez użytkownika - pobiera instalator, sprawdza jego rozmiar i sumę SHA-256 podaną
//! przez API, po czym go uruchamia. Nic nie instaluje się samo.
//!
//! Repozytorium jest publiczne, więc zapytania idą bez logowania i wyłącznie do api.github.com.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

pub use wd_core::release::{is_newer, AppNotice, Asset, Release, API, REPO};
use wd_core::release::{parse_app_notices, APP_NOTICES_URL, MAX_APP_NOTICES_BYTES};
use wd_core::release::parse_release;

#[derive(Debug, Clone, Default, Serialize)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub available: bool,
    pub notes: Option<String>,
    pub published_at: Option<String>,
    pub checked_at: Option<DateTime<Utc>>,
    pub error: Option<String>,
    /// Wydanie zawiera instalator, który da się pobrać i sprawdzić.
    pub can_install: bool,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("WygodnaReminder/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())
}

#[derive(Debug)]
pub enum CheckError {
    /// 404 - nie ma jeszcze żadnego wydania.
    NoRelease,
    /// 403/429 - limit zapytań GitHuba dla tego adresu IP.
    RateLimited,
    Other(String),
}

/// Pyta GitHuba o najnowsze wydanie.
pub async fn latest_release() -> Result<Release, CheckError> {
    let http = client().map_err(CheckError::Other)?;
    let req = http
        .get(format!("{API}/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    let resp = req.send().await.map_err(|_| CheckError::Other("Brak połączenia z GitHubem.".into()))?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Err(CheckError::NoRelease),
        403 | 429 => return Err(CheckError::RateLimited),
        s => return Err(CheckError::Other(format!("GitHub odpowiedział kodem {s}."))),
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| CheckError::Other(e.to_string()))?;
    parse_release(&v).ok_or_else(|| CheckError::Other("Nie rozpoznano odpowiedzi GitHuba.".into()))
}

/// Komunikaty od autorów aplikacji: `notices.json` z gałęzi `main` repozytorium.
pub async fn app_notices() -> Result<Vec<AppNotice>, String> {
    let resp = client()?.get(APP_NOTICES_URL).timeout(Duration::from_secs(15)).send().await.map_err(|e| e.to_string())?;
    if resp.status().as_u16() == 404 {
        return Ok(Vec::new());
    }
    if !resp.status().is_success() {
        return Err(format!("kod {}", resp.status().as_u16()));
    }
    let body = resp.bytes().await.map_err(|e| e.to_string())?;
    if body.len() > MAX_APP_NOTICES_BYTES {
        return Err("plik komunikatów jest za duży".into());
    }
    parse_app_notices(&String::from_utf8_lossy(&body)).ok_or_else(|| "nie rozpoznano pliku komunikatów".into())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Pobiera instalator i sprawdza rozmiar oraz sumę SHA-256. Zwraca ścieżkę pliku.
pub async fn download(asset: &Asset) -> Result<std::path::PathBuf, String> {
    let http = client()?;
    let req = http.get(&asset.url).header("Accept", "application/octet-stream").header("X-GitHub-Api-Version", "2022-11-28");
    let resp = req.send().await.map_err(|_| "Nie udało się pobrać instalatora - brak połączenia.".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Nie udało się pobrać instalatora (kod {}).", resp.status().as_u16()));
    }
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    if bytes.len() as u64 != asset.size {
        return Err("Pobrany instalator ma inny rozmiar niż w wydaniu - przerwano.".into());
    }
    if sha256_hex(&bytes) != asset.sha256 {
        return Err("Suma kontrolna instalatora się nie zgadza - przerwano.".into());
    }
    let dir = std::env::temp_dir().join("wygodna-przypominajka-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(&asset.name);
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Uruchamia instalator NSIS w trybie aktualizacji: bez pytań (`/P`), z ponownym
/// uruchomieniem aplikacji po instalacji (`/R`). Aplikację trzeba potem zamknąć.
#[cfg(windows)]
pub fn launch_installer(path: &std::path::Path) -> Result<(), String> {
    std::process::Command::new(path)
        .args(["/P", "/R", "/UPDATE"])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Nie udało się uruchomić instalatora: {e}"))
}

#[cfg(not(windows))]
pub fn launch_installer(_path: &std::path::Path) -> Result<(), String> {
    Err("Automatyczna aktualizacja działa tylko w Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}

#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore]
    async fn app_notices_file() {
        let list = app_notices().await.unwrap();
        println!("komunikaty aplikacji: {}", list.len());
    }

    /// Ręczny test na żywym GitHubie: `cargo test --lib live -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn latest_release_and_download() {
        let r = latest_release().await.expect("wydanie");
        println!("najnowsze: {} instalator: {:?}", r.version, r.installer);
        let path = download(&r.installer.expect("instalator")).await.expect("pobranie i suma");
        println!("pobrano i zweryfikowano: {} ({} B)", path.display(), std::fs::metadata(&path).unwrap().len());
    }
}
