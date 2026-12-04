//! Aktualizacje aplikacji z GitHub Releases.
//!
//! Aplikacja pyta API GitHuba o najnowsze wydanie, porównuje wersję i - po kliknięciu
//! przez użytkownika - pobiera instalator, sprawdza jego rozmiar i sumę SHA-256 podaną
//! przez API, po czym go uruchamia. Nic nie instaluje się samo.
//!
//! Repozytorium może być prywatne: wtedy potrzebny jest token z prawem odczytu
//! (trzymany w Menedżerze poświadczeń Windows, wysyłany wyłącznie do api.github.com).

use chrono::{DateTime, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

pub use wd_core::release::{is_newer, Asset, Release, API, REPO};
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
    /// GitHub odpowiedział „nie ma takiego repozytorium” - jest prywatne i trzeba tokenu.
    pub needs_token: bool,
    pub has_token: bool,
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

fn authed(req: reqwest::RequestBuilder, token: Option<&str>) -> reqwest::RequestBuilder {
    let req = req.header("X-GitHub-Api-Version", "2022-11-28");
    match token {
        Some(t) => req.bearer_auth(t),
        None => req,
    }
}

#[derive(Debug)]
pub enum CheckError {
    /// 404 - repozytorium prywatne (albo brak wydań), bez tokenu go nie widać.
    NotVisible,
    /// 401/403 - token odrzucony albo bez dostępu do repozytorium.
    Unauthorized,
    Other(String),
}

/// Pyta GitHuba o najnowsze wydanie.
pub async fn latest_release(token: Option<&str>) -> Result<Release, CheckError> {
    let http = client().map_err(CheckError::Other)?;
    let req = http.get(format!("{API}/repos/{REPO}/releases/latest")).header("Accept", "application/vnd.github+json");
    let resp = authed(req, token).send().await.map_err(|_| CheckError::Other("Brak połączenia z GitHubem.".into()))?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Err(CheckError::NotVisible),
        401 | 403 => return Err(CheckError::Unauthorized),
        s => return Err(CheckError::Other(format!("GitHub odpowiedział kodem {s}."))),
    }
    let v: serde_json::Value = resp.json().await.map_err(|e| CheckError::Other(e.to_string()))?;
    parse_release(&v).ok_or_else(|| CheckError::Other("Nie rozpoznano odpowiedzi GitHuba.".into()))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Pobiera instalator i sprawdza rozmiar oraz sumę SHA-256. Zwraca ścieżkę pliku.
pub async fn download(asset: &Asset, token: Option<&str>) -> Result<std::path::PathBuf, String> {
    let http = client()?;
    let req = http.get(&asset.url).header("Accept", "application/octet-stream");
    let resp = authed(req, token).send().await.map_err(|_| "Nie udało się pobrać instalatora - brak połączenia.".to_string())?;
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

    /// Ręczny test na żywym GitHubie: `GH_TEST_TOKEN=… cargo test --lib live -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn latest_release_and_download() {
        match latest_release(None).await {
            Err(CheckError::NotVisible) => println!("bez tokenu: repozytorium niewidoczne (prywatne)"),
            other => println!("bez tokenu: {other:?}"),
        }
        let token = std::env::var("GH_TEST_TOKEN").expect("GH_TEST_TOKEN");
        let r = latest_release(Some(&token)).await.expect("wydanie");
        println!("najnowsze: {} instalator: {:?}", r.version, r.installer);
        let path = download(&r.installer.expect("instalator"), Some(&token)).await.expect("pobranie i suma");
        println!("pobrano i zweryfikowano: {} ({} B)", path.display(), std::fs::metadata(&path).unwrap().len());
    }
}
