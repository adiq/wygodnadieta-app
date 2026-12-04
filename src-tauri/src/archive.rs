//! Lokalne archiwum: menu dni i zdjęcia dań zapisane na dysku.
//!
//! Po co: panel przestaje zwracać menu dnia, gdy mija termin wyboru, a aplikacja
//! ma pokazywać pełny podgląd także później i bez sieci.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use wd_core::{DayMenu, DeliveryDay};

/// Stabilny klucz dnia. `pid` z panelu się do tego nie nadaje - zmienia się
/// (np. gdy zamówienie przechodzi do realizacji), a numer zamówienia i produktu nie.
pub fn key(date: NaiveDate, order_id: &str, product_id: &str) -> String {
    let clean = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>();
    format!("{date}_{}_{}", clean(order_id), clean(product_id))
}

pub fn day_key(d: &DeliveryDay) -> String {
    key(d.date, &d.order_id, &d.product_id)
}

/// Opis zapisanego dnia - wystarcza, żeby pokazać go na liście bez panelu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Meta {
    pub date: NaiveDate,
    pub pid: String,
    pub order_id: String,
    pub product_id: String,
    pub diet: String,
    pub delivery_hour: String,
    pub weekday: String,
}

impl Meta {
    pub fn of(d: &DeliveryDay) -> Self {
        Self {
            date: d.date,
            pid: d.pid.clone(),
            order_id: d.order_id.clone(),
            product_id: d.product_id.clone(),
            diet: d.diet.clone(),
            delivery_hour: d.delivery_hour.clone(),
            weekday: d.weekday.clone(),
        }
    }
    pub fn key(&self) -> String {
        key(self.date, &self.order_id, &self.product_id)
    }
}

#[derive(Serialize, Deserialize)]
struct StoredMenu {
    meta: Meta,
    saved_at: DateTime<Utc>,
    menu: DayMenu,
}

struct Entry {
    meta: Meta,
    /// Zdjęcia, do których odwołuje się to menu (do sprzątania).
    photo_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Usage {
    pub days: usize,
    pub photos: usize,
    pub bytes: u64,
}

pub struct Archive {
    menus_dir: PathBuf,
    photos_dir: PathBuf,
    index: Mutex<BTreeMap<String, Entry>>,
    /// nazwa bazowa (`p123`, `a7`) → nazwa pliku
    photos: Mutex<HashMap<String, String>>,
}

fn write_atomic(path: &Path, bytes: &[u8]) -> bool {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_ok()
}

fn photo_ids(menu: &DayMenu) -> Vec<String> {
    menu.meals.iter().flat_map(|m| m.variants.iter()).filter(|v| !v.id.is_empty()).map(|v| v.id.clone()).collect()
}

impl Archive {
    pub fn open(dir: &Path) -> Self {
        let (menus_dir, photos_dir) = (dir.join("menus"), dir.join("photos"));
        let _ = std::fs::create_dir_all(&menus_dir);
        let _ = std::fs::create_dir_all(&photos_dir);

        let mut index = BTreeMap::new();
        for f in std::fs::read_dir(&menus_dir).into_iter().flatten().flatten() {
            let path = f.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(stored) =
                std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<StoredMenu>(&s).ok())
            else {
                continue;
            };
            index.insert(stored.meta.key(), Entry { photo_ids: photo_ids(&stored.menu), meta: stored.meta });
        }

        let mut photos = HashMap::new();
        for f in std::fs::read_dir(&photos_dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if let Some(base) = name.strip_suffix(".img").and_then(|n| n.split('_').next()) {
                photos.insert(base.to_string(), name.clone());
            }
        }
        Self { menus_dir, photos_dir, index: Mutex::new(index), photos: Mutex::new(photos) }
    }

    fn menu_path(&self, key: &str) -> PathBuf {
        self.menus_dir.join(format!("{key}.json"))
    }

    // ---------- menu ----------

    pub fn save_menu(&self, day: &DeliveryDay, menu: &DayMenu) {
        let meta = Meta::of(day);
        let key = meta.key();
        let stored = StoredMenu { meta: meta.clone(), saved_at: Utc::now(), menu: menu.clone() };
        match serde_json::to_vec(&stored) {
            Ok(bytes) if write_atomic(&self.menu_path(&key), &bytes) => {
                self.index.lock().unwrap().insert(key, Entry { meta, photo_ids: photo_ids(menu) });
            }
            _ => log::warn!("nie udało się zapisać menu {key} w archiwum"),
        }
    }

    pub fn load_menu(&self, key: &str) -> Option<DayMenu> {
        if !self.index.lock().unwrap().contains_key(key) {
            return None;
        }
        let s = std::fs::read_to_string(self.menu_path(key)).ok()?;
        let mut stored: StoredMenu = serde_json::from_str(&s).ok()?;
        stored.menu.fetched_at = stored.menu.fetched_at.or(Some(stored.saved_at));
        Some(stored.menu)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.index.lock().unwrap().contains_key(key)
    }

    pub fn metas(&self) -> Vec<Meta> {
        self.index.lock().unwrap().values().map(|e| e.meta.clone()).collect()
    }

    /// Zapisany dzień po dacie i `pid` (takim, jaki był przy ostatnim zapisie).
    pub fn find(&self, date: NaiveDate, pid: &str) -> Option<Meta> {
        self.index.lock().unwrap().values().find(|e| e.meta.date == date && e.meta.pid == pid).map(|e| e.meta.clone())
    }

    // ---------- zdjęcia ----------

    fn photo_file(&self, base: &str) -> Option<PathBuf> {
        self.photos.lock().unwrap().get(base).map(|n| self.photos_dir.join(n))
    }

    pub fn has_photo(&self, base: &str, version: Option<&str>) -> bool {
        match (self.photos.lock().unwrap().get(base), version) {
            (Some(name), Some(v)) => *name == format!("{base}_{v}.img"),
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    pub fn read_photo(&self, base: &str) -> Option<Vec<u8>> {
        std::fs::read(self.photo_file(base)?).ok()
    }

    pub fn store_photo(&self, base: &str, version: Option<&str>, bytes: &[u8]) {
        let name = format!("{base}_{}.img", version.unwrap_or("0"));
        if write_atomic(&self.photos_dir.join(&name), bytes) {
            let old = self.photos.lock().unwrap().insert(base.to_string(), name.clone());
            if let Some(old) = old.filter(|o| *o != name) {
                let _ = std::fs::remove_file(self.photos_dir.join(old));
            }
        }
    }

    // ---------- sprzątanie ----------

    /// Usuwa menu starsze niż `limit` oraz zdjęcia, do których nic już się nie odwołuje.
    /// `keep_photos` - identyfikatory potrzebne poza archiwum (np. dania z ocen).
    pub fn prune(&self, limit: Option<NaiveDate>, keep_photos: &HashSet<String>) {
        let mut index = self.index.lock().unwrap();
        if let Some(limit) = limit {
            let old: Vec<String> = index.iter().filter(|(_, e)| e.meta.date < limit).map(|(k, _)| k.clone()).collect();
            for k in old {
                let _ = std::fs::remove_file(self.menu_path(&k));
                index.remove(&k);
            }
        }
        let used: HashSet<String> =
            index.values().flat_map(|e| e.photo_ids.iter()).map(|id| format!("p{id}")).collect();
        drop(index);
        let mut photos = self.photos.lock().unwrap();
        let unused: Vec<String> = photos
            .keys()
            .filter(|b| b.starts_with('p') && !used.contains(*b) && !keep_photos.contains(&b[1..]))
            .cloned()
            .collect();
        for b in unused {
            if let Some(name) = photos.remove(&b) {
                let _ = std::fs::remove_file(self.photos_dir.join(name));
            }
        }
    }

    pub fn usage(&self) -> Usage {
        let size = |dir: &Path| -> u64 {
            std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
        };
        Usage {
            days: self.index.lock().unwrap().len(),
            photos: self.photos.lock().unwrap().keys().filter(|b| b.starts_with('p')).count(),
            bytes: size(&self.menus_dir) + size(&self.photos_dir),
        }
    }
}
