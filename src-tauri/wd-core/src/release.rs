//! Wydania aplikacji na GitHubie: porównywanie wersji i wybór instalatora
//! z odpowiedzi `releases/latest`. Czysta logika, bez sieci.

pub const REPO: &str = "adiq/wygodnadieta-app";
pub const API: &str = "https://api.github.com";
pub const MAX_INSTALLER_BYTES: u64 = 200 * 1024 * 1024;

/// Instalator z wydania.
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub url: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub notes: Option<String>,
    pub published_at: Option<String>,
    pub installer: Option<Asset>,
}

/// „v0.2.1” → [0, 2, 1]; sufiksy w rodzaju „-beta” są pomijane.
fn version_parts(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (version_parts(latest), version_parts(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Adres pliku z komunikatami od autorów aplikacji (gałąź `main` repozytorium).
pub const APP_NOTICES_URL: &str = "https://raw.githubusercontent.com/adiq/wygodnadieta-app/main/notices.json";
pub const MAX_APP_NOTICES_BYTES: usize = 256 * 1024;

/// Komunikat od autorów aplikacji, np. „ta wersja przestała działać - zaktualizuj”.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AppNotice {
    #[serde(flatten)]
    pub notice: crate::Notice,
    /// Zakres wersji aplikacji, których komunikat dotyczy (włącznie); brak = bez ograniczenia.
    #[serde(default)]
    pub min_version: Option<String>,
    #[serde(default)]
    pub max_version: Option<String>,
}

impl AppNotice {
    pub fn applies_to(&self, version: &str) -> bool {
        !self.min_version.as_deref().is_some_and(|min| is_newer(min, version))
            && !self.max_version.as_deref().is_some_and(|max| is_newer(version, max))
    }
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

/// Czyta `notices.json` z repozytorium. Treść jest zwykłym tekstem; wpisy bez `id`,
/// tytułu albo z błędną datą są pomijane, a długości przycinane.
pub fn parse_app_notices(body: &str) -> Option<Vec<AppNotice>> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let version = |x: &serde_json::Value| x.as_str().map(|s| clip(s, 20)).filter(|s| !s.is_empty());
    let mut list: Vec<AppNotice> = v["notices"]
        .as_array()?
        .iter()
        .take(50)
        .filter_map(|n| {
            let id = clip(n["id"].as_str()?, 60);
            let title = clip(n["title"].as_str()?, 200);
            if id.is_empty() || title.is_empty() {
                return None;
            }
            Some(AppNotice {
                notice: crate::Notice {
                    id: format!("app:{id}"),
                    title,
                    text: clip(n["text"].as_str().unwrap_or(""), 4000),
                    published_at: n["published_at"]
                        .as_str()
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                        .map(|t| t.with_timezone(&chrono::Utc)),
                    dismissed: false,
                },
                min_version: version(&n["min_version"]),
                max_version: version(&n["max_version"]),
            })
        })
        .collect();
    list.sort_by(|a, b| b.notice.published_at.cmp(&a.notice.published_at));
    Some(list)
}

/// Wybiera z odpowiedzi `releases/latest` wersję i instalator NSIS (`*-setup.exe`).
/// Instalator bierzemy tylko wtedy, gdy API podaje jego sumę SHA-256 i adres w naszym repozytorium.
pub fn parse_release(v: &serde_json::Value) -> Option<Release> {
    let version = v["tag_name"].as_str()?.trim().trim_start_matches(['v', 'V']).to_string();
    if version.is_empty() {
        return None;
    }
    let prefix = format!("{API}/repos/{REPO}/releases/assets/");
    let installer = v["assets"].as_array().into_iter().flatten().find_map(|a| {
        let name = a["name"].as_str()?;
        let url = a["url"].as_str()?;
        let size = a["size"].as_u64()?;
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase();
        let safe_name = name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        let id_ok = url.strip_prefix(&prefix).is_some_and(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()));
        let hash_ok = sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit());
        (name.ends_with("-setup.exe") && safe_name && id_ok && hash_ok && size > 0 && size <= MAX_INSTALLER_BYTES)
            .then(|| Asset { url: url.to_string(), name: name.to_string(), size, sha256 })
    });
    let text = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    Some(Release { version, notes: text("body"), published_at: text("published_at"), installer })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn app_notices_respect_version_range() {
        let body = r#"{"notices":[
            {"id":"stare-api","title":"Zaktualizuj aplikację","text":"Wersje do 0.2.0 nie działają.","published_at":"2026-12-20T18:00:00Z","max_version":"0.2.0"},
            {"id":"ogolny","title":"Dla wszystkich","published_at":"2026-12-21T08:00:00+01:00"},
            {"id":"nowe","title":"Tylko nowe","min_version":"0.3.0"},
            {"id":"","title":"bez id"},
            {"title":"też bez id"}
        ]}"#;
        let list = parse_app_notices(body).unwrap();
        assert_eq!(list.iter().map(|n| n.notice.id.as_str()).collect::<Vec<_>>(), ["app:ogolny", "app:stare-api", "app:nowe"]);
        let ids = |v: &str| list.iter().filter(|n| n.applies_to(v)).map(|n| n.notice.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids("0.2.0"), ["app:ogolny", "app:stare-api"]);
        assert_eq!(ids("0.2.1"), ["app:ogolny"]);
        assert_eq!(ids("0.3.0"), ["app:ogolny", "app:nowe"]);
        assert_eq!(parse_app_notices(r#"{"notices":[]}"#), Some(vec![]));
        assert_eq!(parse_app_notices("<html>"), None);
        assert_eq!(parse_app_notices("{}"), None);
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.1", "0.1.0"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("0.10.0", "0.9.0"), "liczbowo, nie alfabetycznie");
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
        assert!(!is_newer("śmieci", "0.1.0"));
    }

    fn release(assets: serde_json::Value) -> serde_json::Value {
        json!({ "tag_name": "v0.2.0", "body": "Zmiany…", "published_at": "2026-12-05T10:00:00Z", "assets": assets })
    }

    const HASH: &str = "sha256:fec5da68e46c1ae8aeff74cc12aa20d5aa638e4b010d2f7bf38c4c6833fbe85d";

    #[test]
    fn picks_nsis_installer_with_digest() {
        let r = parse_release(&release(json!([
            { "name": "wygodna-przypominajka.exe", "size": 6255104, "digest": HASH,
              "url": "https://api.github.com/repos/adiq/wygodnadieta-app/releases/assets/1" },
            { "name": "Wygodna.Dieta.Przypominajka_0.2.0_x64-setup.exe", "size": 3906896, "digest": HASH,
              "url": "https://api.github.com/repos/adiq/wygodnadieta-app/releases/assets/2" }
        ])))
        .unwrap();
        assert_eq!(r.version, "0.2.0");
        let a = r.installer.unwrap();
        assert_eq!(a.name, "Wygodna.Dieta.Przypominajka_0.2.0_x64-setup.exe");
        assert_eq!(a.sha256, &HASH[7..]);
        assert!(a.url.ends_with("/assets/2"));
    }

    #[test]
    fn rejects_installer_without_digest_or_from_elsewhere() {
        let bad = [
            // brak sumy kontrolnej
            json!({ "name": "a-setup.exe", "size": 10, "url": "https://api.github.com/repos/adiq/wygodnadieta-app/releases/assets/2" }),
            // inne repozytorium / inny host
            json!({ "name": "a-setup.exe", "size": 10, "digest": HASH, "url": "https://api.github.com/repos/ktos/inny/releases/assets/2" }),
            json!({ "name": "a-setup.exe", "size": 10, "digest": HASH, "url": "https://example.com/a-setup.exe" }),
            // nazwa ze ścieżką
            json!({ "name": "..\\\\a-setup.exe", "size": 10, "digest": HASH, "url": "https://api.github.com/repos/adiq/wygodnadieta-app/releases/assets/2" }),
            // za krótka suma
            json!({ "name": "a-setup.exe", "size": 10, "digest": "sha256:abc", "url": "https://api.github.com/repos/adiq/wygodnadieta-app/releases/assets/2" }),
        ];
        for a in bad {
            let r = parse_release(&release(json!([a.clone()]))).unwrap();
            assert_eq!(r.installer, None, "{a}");
        }
        assert!(parse_release(&json!({ "message": "Not Found" })).is_none());
    }
}
