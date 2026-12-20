//! Klient panelu. Każde żądanie przechodzi przez [`crate::guard::check`].

use crate::guard::{self, Method};
use crate::models::*;
use crate::parse::{self, MenuDoc};
use chrono::{NaiveDate, NaiveDateTime, Utc};
use chrono_tz::Europe::Warsaw;
use reqwest::cookie::{CookieStore, Jar};
use reqwest::header::{HeaderValue, CONTENT_TYPE};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use url::Url;

pub const BASE: &str = "https://www.wygodnadieta.pl";
const SESSION_COOKIE: &str = "wd_session";
const PANEL: &str = "https://www.wygodnadieta.pl/pl/panel/moje-diety";
/// Jak długo trzymamy w pamięci odpowiedź `/menu` (jedna odpowiedź zawiera wszystkie dni).
const MENU_TTL: Duration = Duration::from_secs(45);
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) WygodnaReminder/0.2";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Blocked(#[from] guard::Blocked),
    #[error("błąd sieci: {0}")]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Parse(#[from] parse::ParseError),
    #[error("brak zapisanego loginu i hasła - uzupełnij je w ustawieniach")]
    NoCredentials,
    #[error("logowanie nieudane: {0}")]
    LoginFailed(String),
    #[error("serwer odrzucił operację: {0}")]
    Rejected(String),
    /// Błąd zwrócony przez API panelu (kod i komunikat dla człowieka).
    #[error("{message}")]
    Api { status: u16, code: String, message: String },
    #[error("{0}")]
    Precondition(String),
    #[error("zapisy zablokowane po nieudanej weryfikacji: {0}")]
    WritesLocked(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub struct Credentials {
    pub login: String,
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials").field("login", &self.login).field("password", &"***").finish()
    }
}

#[derive(Debug, Clone)]
struct MoveToken {
    pid: String,
    from: NaiveDate,
    to: NaiveDate,
    at: Instant,
}

/// Wynik przeniesienia dnia wraz z weryfikacją stanu zamówienia po operacji.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MoveResult {
    pub verified: bool,
    pub problems: Vec<String>,
    pub orders_after: OrdersPage,
}

pub struct WdClient {
    http: reqwest::Client,
    jar: Arc<Jar>,
    base: Url,
    creds: Mutex<Option<Credentials>>,
    login_lock: tokio::sync::Mutex<()>,
    move_token: Mutex<Option<MoveToken>>,
    writes_locked: Mutex<Option<String>>,
    logged_in: AtomicBool,
    /// Ostatnio pobrana lista zamówień i dni - z niej wiemy, do której diety należy zamówienie.
    page: Mutex<Option<OrdersPage>>,
    /// (dieta, zamówienie) → ostatnia odpowiedź `/menu`.
    menus: Mutex<HashMap<(String, String), (Instant, Arc<MenuDoc>)>>,
    /// `p{id dania}` / `a{id atrybutu}` → adres obrazka na CDN.
    images: Mutex<HashMap<String, String>>,
}

/// Największy obrazek, jaki zapisujemy lokalnie.
const MAX_IMAGE_BYTES: usize = 6 * 1024 * 1024;

/// Rozpoznaje typ obrazka po nagłówku pliku (nie ufamy `Content-Type`).
pub fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else {
        None
    }
}

fn now_local() -> NaiveDateTime {
    Utc::now().with_timezone(&Warsaw).naive_local()
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.len() <= 12 && s.chars().all(|c| c.is_ascii_digit())
}

impl WdClient {
    pub fn new() -> Self {
        let jar = Arc::new(Jar::default());
        let base = Url::parse(BASE).unwrap();
        let http = reqwest::Client::builder()
            .cookie_provider(jar.clone())
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(UA)
            .timeout(Duration::from_secs(30))
            .build()
            .expect("klient HTTP");
        Self {
            http,
            jar,
            base,
            creds: Mutex::new(None),
            login_lock: tokio::sync::Mutex::new(()),
            move_token: Mutex::new(None),
            writes_locked: Mutex::new(None),
            logged_in: AtomicBool::new(false),
            page: Mutex::new(None),
            menus: Mutex::new(HashMap::new()),
            images: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_credentials(&self, creds: Option<Credentials>) {
        *self.creds.lock().unwrap() = creds;
    }

    pub fn has_credentials(&self) -> bool {
        self.creds.lock().unwrap().is_some()
    }

    pub fn is_logged_in(&self) -> bool {
        self.logged_in.load(Ordering::Relaxed)
    }

    /// Wartość ciasteczka sesji (do zapamiętania między uruchomieniami).
    pub fn session_cookie(&self) -> Option<String> {
        let header = self.jar.cookies(&self.base)?;
        header.to_str().ok()?.split(';').find_map(|kv| {
            let (k, v) = kv.trim().split_once('=')?;
            (k == SESSION_COOKIE).then(|| v.to_string())
        })
    }

    pub fn restore_session_cookie(&self, value: &str) {
        if !value.is_empty() && value.len() <= 512 && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ',' | '.')) {
            self.jar.add_cookie_str(
                &format!("{SESSION_COOKIE}={value}; Domain=www.wygodnadieta.pl; Path=/; Secure; HttpOnly"),
                &self.base,
            );
        }
    }

    pub fn writes_locked(&self) -> Option<String> {
        self.writes_locked.lock().unwrap().clone()
    }

    fn lock_writes(&self, why: String) {
        log::error!("BLOKADA ZAPISÓW: {why}");
        *self.writes_locked.lock().unwrap() = Some(why);
    }

    fn ensure_writes_allowed(&self) -> Result<()> {
        match self.writes_locked() {
            Some(w) => Err(Error::WritesLocked(w)),
            None => Ok(()),
        }
    }

    // ---------- niskopoziomowe ----------

    /// Jedno żądanie do API. Zwraca kod odpowiedzi i treść; nie interpretuje błędów.
    async fn request(&self, method: Method, path_and_query: &str, body: Option<&serde_json::Value>) -> Result<(u16, String)> {
        let url = self.base.join(path_and_query).map_err(|e| Error::Precondition(e.to_string()))?;
        let text = body.map(|b| b.to_string()).unwrap_or_default();
        guard::check(method, &url, &text)?;

        let mut req = match method {
            Method::Get => self.http.get(url.clone()),
            Method::Post => self.http.post(url.clone()),
            Method::Put => self.http.put(url.clone()),
        };
        if body.is_some() {
            req = req.header(CONTENT_TYPE, HeaderValue::from_static("application/json")).body(text);
        }
        req = req.header("Accept", "application/json").header("Origin", BASE).header("Referer", PANEL);
        let resp = req.send().await?;
        let status = resp.status();
        if status.is_redirection() {
            return Err(Error::Rejected(format!("nieoczekiwane przekierowanie z {}", url.path())));
        }
        Ok((status.as_u16(), resp.text().await?))
    }

    fn api_error(status: u16, path: &str, body: &str) -> Error {
        let e = parse::api_error(body);
        let message = match (status, e.message.is_empty()) {
            (429, _) => "Zbyt wiele zapytań do panelu - spróbuj za chwilę.".to_string(),
            (_, false) => e.message,
            _ => format!("serwer odpowiedział kodem {status} dla {}", path.split('?').next().unwrap_or(path)),
        };
        Error::Api { status, code: e.code, message }
    }

    /// Żądanie do API z automatycznym ponownym logowaniem, gdy sesja wygasła.
    async fn api(&self, method: Method, path_and_query: &str, body: Option<&serde_json::Value>) -> Result<String> {
        let (mut status, mut text) = self.request(method, path_and_query, body).await?;
        if status == 401 {
            self.logged_in.store(false, Ordering::Relaxed);
            self.sign_in().await?;
            (status, text) = self.request(method, path_and_query, body).await?;
        }
        match status {
            200..=299 => {
                self.logged_in.store(true, Ordering::Relaxed);
                Ok(text)
            }
            401 => Err(Error::LoginFailed("panel nie przyjął sesji - zaloguj się ponownie".into())),
            _ => Err(Self::api_error(status, path_and_query, &text)),
        }
    }

    /// Pobiera obrazek z CDN (zdjęcie dania, ikona atrybutu). Nie wymaga sesji.
    async fn get_image(&self, address: &str) -> Result<Vec<u8>> {
        let url = Url::parse(address).map_err(|e| Error::Precondition(e.to_string()))?;
        guard::check(Method::Get, &url, "")?;
        let resp = self.http.get(url.clone()).header("Referer", format!("{BASE}/")).send().await?;
        if !resp.status().is_success() {
            return Err(Error::Rejected(format!("HTTP {} dla {}", resp.status(), url.path())));
        }
        let bytes = resp.bytes().await?;
        if bytes.len() > MAX_IMAGE_BYTES || image_mime(&bytes).is_none() {
            return Err(Error::Rejected(format!("{} nie jest obrazkiem", url.path())));
        }
        Ok(bytes.to_vec())
    }

    /// Zapamiętuje adres obrazka (`p{id}` - zdjęcie dania, `a{id}` - ikona atrybutu).
    pub fn remember_image(&self, key: &str, address: &str) {
        if !address.is_empty() {
            self.images.lock().unwrap().insert(key.to_string(), address.to_string());
        }
    }

    fn remember_images(&self, list: Vec<(String, String)>) {
        self.images.lock().unwrap().extend(list);
    }

    async fn image_by_key(&self, key: &str) -> Result<Vec<u8>> {
        let address = self.images.lock().unwrap().get(key).cloned();
        match address {
            Some(a) => self.get_image(&a).await,
            None => Err(Error::Precondition("nieznany adres obrazka".into())),
        }
    }

    /// Zdjęcie dania - adres pochodzi z ostatnio pobranego menu.
    pub async fn photo(&self, variant_id: &str, _version: Option<&str>) -> Result<Vec<u8>> {
        if !is_digits(variant_id) {
            return Err(Error::Precondition("niepoprawny identyfikator zdjęcia".into()));
        }
        self.image_by_key(&format!("p{variant_id}")).await
    }

    /// Ikona atrybutu dania.
    pub async fn attribute_icon(&self, id: u32) -> Result<Vec<u8>> {
        self.image_by_key(&format!("a{id}")).await
    }

    // ---------- sesja ----------

    /// Loguje się zapisanym e-mailem i hasłem (`POST /api/auth/login`).
    async fn sign_in(&self) -> Result<()> {
        let _g = self.login_lock.lock().await;
        let creds = self.creds.lock().unwrap().clone().ok_or(Error::NoCredentials)?;
        if creds.login.trim().is_empty() || creds.password.is_empty() {
            return Err(Error::NoCredentials);
        }
        let body = json!({ "email": creds.login.trim(), "password": creds.password });
        let (status, text) = self.request(Method::Post, "/api/auth/login", Some(&body)).await?;
        if !(200..=299).contains(&status) {
            self.logged_in.store(false, Ordering::Relaxed);
            let e = parse::api_error(&text);
            return Err(Error::LoginFailed(match (status, e.message.is_empty()) {
                (429, _) => "zbyt wiele prób logowania - spróbuj za kilka minut".to_string(),
                (_, false) => e.message,
                _ => format!("serwer odpowiedział kodem {status}"),
            }));
        }
        if self.session_cookie().is_none() {
            return Err(Error::LoginFailed("panel nie ustawił sesji po zalogowaniu".into()));
        }
        self.logged_in.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Loguje się zapisanym loginem/hasłem i weryfikuje, że panel jest dostępny.
    pub async fn login(&self) -> Result<OrdersPage> {
        self.sign_in().await?;
        self.orders().await
    }

    /// Lista zamówień i dni; loguje ponownie, gdy sesja wygasła.
    pub async fn orders(&self) -> Result<OrdersPage> {
        let diets = self.api(Method::Get, "/api/account/diets", None).await?;
        let orders = self.api(Method::Get, "/api/account/orders", None).await?;
        let page = parse::orders_page(&diets, &orders, now_local())?;
        *self.page.lock().unwrap() = Some(page.clone());
        Ok(page)
    }

    async fn known_page(&self) -> Result<OrdersPage> {
        let cached = self.page.lock().unwrap().clone();
        match cached {
            Some(p) => Ok(p),
            None => self.orders().await,
        }
    }

    /// Dieta, do której należy zamówienie `pid`.
    async fn diet_of(&self, pid: &str) -> Result<String> {
        if !is_digits(pid) {
            return Err(Error::Precondition("niepoprawny numer zamówienia".into()));
        }
        let find = |p: &OrdersPage| p.orders.iter().find(|o| o.order_id == pid).map(|o| o.designation_id.clone()).filter(|d| !d.is_empty());
        if let Some(d) = find(&self.known_page().await?) {
            return Ok(d);
        }
        find(&self.orders().await?).ok_or_else(|| Error::Precondition("nie znaleziono zamówienia".into()))
    }

    // ---------- odczyt ----------

    /// Menu wszystkich dni zamówienia, które panel teraz udostępnia (z krótką pamięcią podręczną).
    async fn menu_doc(&self, diet: &str, pid: &str, fresh: bool) -> Result<Arc<MenuDoc>> {
        let key = (diet.to_string(), pid.to_string());
        if !fresh {
            if let Some((at, doc)) = self.menus.lock().unwrap().get(&key) {
                if at.elapsed() < MENU_TTL {
                    return Ok(doc.clone());
                }
            }
        }
        let body = self.api(Method::Get, &format!("/api/account/diets/{diet}/menu?order={pid}"), None).await?;
        let doc = Arc::new(parse::menu(&body)?);
        self.remember_images(doc.images());
        self.menus.lock().unwrap().insert(key, (Instant::now(), doc.clone()));
        Ok(doc)
    }

    fn forget_menus(&self) {
        self.menus.lock().unwrap().clear();
    }

    /// Okno dni z opublikowanym menu - po wszystkich trwających zamówieniach z wyborem menu.
    pub async fn flex_options(&self) -> Result<FlexOptions> {
        let page = self.known_page().await?;
        let today = now_local().date();
        let active: BTreeSet<(String, String)> = page
            .days
            .iter()
            .filter(|d| d.flex && d.date >= today)
            .filter_map(|d| page.orders.iter().find(|o| o.order_id == d.pid).map(|o| (o.designation_id.clone(), d.pid.clone())))
            .collect();
        let mut window: Option<(NaiveDate, NaiveDate)> = None;
        for (diet, pid) in active {
            if let Some((lo, hi)) = self.menu_doc(&diet, &pid, false).await?.window() {
                window = Some(window.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
            }
        }
        // Brak opublikowanego menu: okno kończy się wczoraj, więc wszystkie dni są „jeszcze niedostępne”.
        let (minimum_date, maximum_date) = window.unwrap_or((today - chrono::Duration::days(1), today - chrono::Duration::days(1)));
        Ok(FlexOptions { back: 2, hour: 16, minute: 0, minimum_date, maximum_date, blocked_days: vec![] })
    }

    /// `None` = panel nie ma menu na ten dzień (jeszcze nieopublikowane albo dzień spoza zamówienia).
    pub async fn day_menu(&self, date: NaiveDate, pid: &str) -> Result<Option<DayMenu>> {
        let diet = self.diet_of(pid).await?;
        Ok(self.menu_doc(&diet, pid, false).await?.day_menu(date, pid))
    }

    /// Dania z dostawy i oceny: dni, które panel pozwala teraz ocenić, oraz dni z `extra`
    /// (np. niedawne dni, których aplikacja jeszcze nie ma zapisanych).
    pub async fn my_menu(&self, extra: &[NaiveDate]) -> Result<Vec<MyMenuDay>> {
        let page = self.known_page().await?;
        let diets: BTreeSet<String> = page.orders.iter().map(|o| o.designation_id.clone()).filter(|d| !d.is_empty()).collect();
        let mut out = Vec::new();
        for diet in diets {
            let label_of = |date: NaiveDate| {
                page.days
                    .iter()
                    .find(|d| d.date == date && page.orders.iter().any(|o| o.order_id == d.pid && o.designation_id == diet))
                    .map(|d| d.diet.clone())
            };
            let pending = self.api(Method::Get, &format!("/api/account/diets/{diet}/ratings/pending"), None).await?;
            let mut dates: BTreeSet<NaiveDate> = parse::pending_ratings(&pending)?.into_iter().collect();
            dates.extend(extra.iter().copied());
            // Od najnowszych; limit chroni przed zalaniem panelu zapytaniami.
            for date in dates.into_iter().rev().take(24) {
                let Some(label) = label_of(date) else { continue };
                let body = self.api(Method::Get, &format!("/api/account/diets/{diet}/ratings/day/{date}"), None).await?;
                let (day, images) = parse::rate_day(&body, &diet, &label)?;
                self.remember_images(images);
                if !day.meals.is_empty() {
                    out.push(day);
                }
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
        }
        Ok(out)
    }

    /// Komunikaty z panelu: aktywne i (pierwsza strona) już zamkniętych. Tylko odczyt.
    pub async fn notices(&self) -> Result<Vec<Notice>> {
        let mut list = parse::notices(&self.api(Method::Get, "/api/account/notices", None).await?)?;
        for n in parse::notices(&self.api(Method::Get, "/api/account/notices/history", None).await?)? {
            if !list.iter().any(|x| x.id == n.id) {
                list.push(n);
            }
        }
        list.sort_by(|a, b| b.published_at.cmp(&a.published_at));
        Ok(list)
    }

    // ---------- zapis ----------

    /// Zamyka komunikat w panelu (to samo, co „Zamknij” na stronie komunikatów).
    pub async fn dismiss_notice(&self, id: &str) -> Result<()> {
        self.ensure_writes_allowed()?;
        if !is_digits(id) {
            return Err(Error::Precondition("nieznany komunikat - odśwież aplikację".into()));
        }
        self.api(Method::Post, &format!("/api/account/notices/{id}/dismiss"), None).await?;
        Ok(())
    }

    /// Zapisuje ocenę dania z dostawy (1-5 gwiazdek) z opcjonalnymi uwagami.
    /// Wywołujący powinien potem pobrać dzień ponownie i sprawdzić, że ocena się utrwaliła.
    pub async fn rate(&self, date: NaiveDate, slot: &RatingSlot, rating: u8, comment: &str) -> Result<()> {
        self.ensure_writes_allowed()?;
        if !(1..=5).contains(&rating) {
            return Err(Error::Precondition("ocena musi być od 1 do 5".into()));
        }
        if comment.chars().count() > 200 {
            return Err(Error::Precondition("uwagi mogą mieć najwyżej 200 znaków".into()));
        }
        if !is_digits(&slot.item_id) {
            return Err(Error::Precondition("tego dania nie można ocenić - odśwież aplikację".into()));
        }
        let page = self.known_page().await?;
        if !page.orders.iter().any(|o| o.designation_id == slot.designation_id) {
            return Err(Error::Precondition("ocena dotyczy nieznanej diety - odśwież aplikację".into()));
        }
        let body = json!({ "itemId": slot.item_id, "stars": rating, "note": comment });
        self.api(Method::Put, &format!("/api/account/diets/{}/ratings/day/{date}", slot.designation_id), Some(&body))
            .await
            .map_err(|e| match e {
                Error::Api { code, .. } if code == "rating_locked" || code == "rating_closed" => {
                    Error::Rejected("panel nie przyjmuje już ocen tego dania".into())
                }
                other => other,
            })?;
        Ok(())
    }

    /// Wybiera danie `variant_id` w posiłku `meal_id`.
    /// Po zapisie ponownie pobiera menu i sprawdza, że wybór się utrwalił.
    pub async fn choose_meal(&self, date: NaiveDate, pid: &str, meal_id: i64, variant_id: &str) -> Result<DayMenu> {
        self.ensure_writes_allowed()?;
        if !is_digits(variant_id) || variant_id == "0" || meal_id <= 0 {
            return Err(Error::Precondition("niepoprawny identyfikator".into()));
        }
        let diet = self.diet_of(pid).await?;
        let before_doc = self.menu_doc(&diet, pid, true).await?;
        let info = before_doc.info(date).filter(|i| i.available).ok_or_else(|| Error::Precondition("menu na ten dzień jest niedostępne".into()))?;
        if info.locked {
            return Err(Error::Precondition(format!("termin wyboru menu na {date} już minął")));
        }
        let before = before_doc.day_menu(date, pid).ok_or_else(|| Error::Precondition("menu na ten dzień jest niedostępne".into()))?;
        let meal = before.meals.iter().find(|m| m.id == meal_id).ok_or_else(|| Error::Precondition("nie ma takiego posiłku".into()))?;
        if !meal.variants.iter().any(|v| v.id == variant_id) {
            return Err(Error::Precondition("to danie nie należy do posiłku".into()));
        }

        let body = json!({ "iso": date.to_string(), "mealId": meal_id.to_string(), "dishId": variant_id, "orderId": pid });
        let saved = self.api(Method::Put, &format!("/api/account/diets/{diet}/menu/selection"), Some(&body)).await;
        self.forget_menus();
        saved.map_err(|e| match e {
            Error::Api { code, .. } if code == "selection_closed" => Error::Rejected("termin wyboru menu na ten dzień już minął".into()),
            other => other,
        })?;

        let after_doc = self.menu_doc(&diet, pid, true).await?;
        let now = after_doc.selection(date, meal_id);
        if now != Some((true, Some(variant_id.to_string()))) {
            return Err(Error::Rejected(format!("wybór się nie utrwalił (panel pokazuje {now:?}, oczekiwano dania {variant_id})")));
        }
        after_doc.day_menu(date, pid).ok_or_else(|| Error::Rejected("po zapisie menu jest niedostępne".into()))
    }

    /// Krok 1 przeniesienia dnia - podgląd (nic nie zmienia).
    pub async fn simulate_move(&self, pid: &str, from: NaiveDate, to: NaiveDate) -> Result<MoveSimulation> {
        self.ensure_writes_allowed()?;
        let page = self.orders().await?;
        let set_id = self.validate_move(&page, pid, from, to).await?;
        let body = json!({ "moves": [{ "setId": set_id, "date": to.to_string() }], "preview": true });
        let sim = match self.api(Method::Post, &format!("/api/account/orders/{pid}/sets/reschedule"), Some(&body)).await {
            Ok(text) => parse::move_preview(&text)?,
            // Odmowa serwera (np. dzień zajęty, termin minął) to wynik podglądu, nie awaria.
            Err(Error::Api { code, message, .. }) => MoveSimulation {
                ok: false,
                info: Some(message),
                price_delta: 0.0,
                promo: String::new(),
                crm_without_price_simulation: false,
                raw: json!({ "error": code }),
            },
            Err(e) => return Err(e),
        };
        if sim.ok {
            *self.move_token.lock().unwrap() = Some(MoveToken { pid: pid.into(), from, to, at: Instant::now() });
        }
        Ok(sim)
    }

    /// Krok 2 - właściwe przeniesienie. Wymaga udanego podglądu tych samych dni
    /// w ciągu ostatnich 10 minut. Zapis idzie bez zgody na dopłatę, a po operacji
    /// stan zamówień jest weryfikowany.
    pub async fn confirm_move(&self, pid: &str, from: NaiveDate, to: NaiveDate) -> Result<MoveResult> {
        self.ensure_writes_allowed()?;
        let token = self.move_token.lock().unwrap().take();
        match token {
            Some(t) if t.pid == pid && t.from == from && t.to == to && t.at.elapsed() < Duration::from_secs(600) => {}
            _ => return Err(Error::Precondition("najpierw wykonaj podgląd zmiany (symulację)".into())),
        }
        let before = self.orders().await?;
        let set_id = self.validate_move(&before, pid, from, to).await?;
        let body = json!({ "moves": [{ "setId": set_id, "date": to.to_string() }], "acceptValueTo": null });
        let sent = self.api(Method::Post, &format!("/api/account/orders/{pid}/sets/reschedule"), Some(&body)).await;
        self.forget_menus();
        sent?;

        let after = self.orders().await?;
        let problems = verify_move(&before, &after, pid, from, to);
        if !problems.is_empty() {
            self.lock_writes(problems.join("; "));
        }
        Ok(MoveResult { verified: problems.is_empty(), problems, orders_after: after })
    }

    /// Sprawdza, czy dzień da się przenieść, i zwraca identyfikator zestawu (dnia w zamówieniu).
    async fn validate_move(&self, page: &OrdersPage, pid: &str, from: NaiveDate, to: NaiveDate) -> Result<u64> {
        if from == to {
            return Err(Error::Precondition("dzień docelowy jest taki sam".into()));
        }
        let period = page
            .periods
            .iter()
            .find(|(p, _)| p == pid)
            .map(|(_, d)| d)
            .ok_or_else(|| Error::Precondition("nie znaleziono zamówienia".into()))?;
        if !period.contains(&from) {
            return Err(Error::Precondition(format!("{from} nie należy do zamówienia")));
        }
        if period.contains(&to) {
            return Err(Error::Precondition(format!("{to} jest już w zamówieniu")));
        }
        let day = page.days.iter().find(|d| d.pid == pid && d.date == from).ok_or_else(|| Error::Precondition(format!("{from} nie należy do zamówienia")))?;
        if day.closes_at.is_some_and(|c| c <= now_local()) {
            return Err(Error::Precondition(format!("dnia {from} nie można już zmienić")));
        }
        let set_id: u64 = day
            .set_id
            .as_deref()
            .and_then(|s| s.parse().ok())
            .filter(|n| *n > 0)
            .ok_or_else(|| Error::Precondition("panel nie podał identyfikatora tego dnia - odśwież aplikację".into()))?;
        let diet = self.diet_of(pid).await?;
        let open = parse::open_days(&self.api(Method::Get, &format!("/api/account/diets/{diet}/days?order={pid}"), None).await?)?;
        if !open.contains(&to) {
            return Err(Error::Precondition(format!("na {to} nie można przenieść dostawy (dzień niedostępny albo po terminie)")));
        }
        Ok(set_id)
    }
}

impl Default for WdClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Porównuje stan zamówień przed i po przeniesieniu dnia.
pub fn verify_move(before: &OrdersPage, after: &OrdersPage, pid: &str, from: NaiveDate, to: NaiveDate) -> Vec<String> {
    let mut p = Vec::new();
    if before.orders.len() != after.orders.len() {
        p.push(format!("liczba zamówień zmieniła się z {} na {}", before.orders.len(), after.orders.len()));
    }
    for o in &before.orders {
        match after.orders.iter().find(|a| a.order_id == o.order_id) {
            None => p.push(format!("zamówienie {} zniknęło z listy", o.order_id)),
            Some(a) if a.status != o.status => {
                p.push(format!("status zamówienia {} zmienił się: „{}” → „{}”", o.order_id, o.status, a.status))
            }
            _ => {}
        }
    }
    let get = |page: &OrdersPage| page.periods.iter().find(|(x, _)| x == pid).map(|(_, d)| d.clone());
    match (get(before), get(after)) {
        (Some(b), Some(a)) => {
            if a.len() != b.len() {
                p.push(format!("liczba dni zamówienia zmieniła się z {} na {}", b.len(), a.len()));
            }
            if a.contains(&from) {
                p.push(format!("dzień {from} nadal jest w zamówieniu"));
            }
            if !a.contains(&to) {
                p.push(format!("dnia {to} nie ma w zamówieniu"));
            }
        }
        _ => p.push("nie znaleziono dni zamówienia po operacji".into()),
    }
    p
}
