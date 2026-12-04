//! Klient panelu. Każde żądanie przechodzi przez [`crate::guard::check`].

use crate::guard::{self, Method};
use crate::models::*;
use crate::parse;
use chrono::NaiveDate;
use reqwest::cookie::{CookieStore, Jar};
use reqwest::header::{HeaderValue, CONTENT_TYPE, LOCATION};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use url::Url;

pub const BASE: &str = "https://www.wygodnadieta.pl";
const SESSION_COOKIE: &str = "wdsession";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) WygodnaReminder/0.1";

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

enum Resp {
    Ok(String),
    /// 3xx - z adresem przekierowania.
    Redirect(String),
}

impl WdClient {
    pub fn new() -> Self {
        let jar = Arc::new(Jar::default());
        let base = Url::parse(BASE).unwrap();
        // Polityka cookies wymagana przez stronę (inaczej pokazuje baner).
        for c in ["cookie-policy=2", "cookie-policy1=2", "cookie-policy2=2"] {
            jar.add_cookie_str(&format!("{c}; Domain=www.wygodnadieta.pl; Path=/"), &base);
        }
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
        if !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ',') {
            self.jar.add_cookie_str(
                &format!("{SESSION_COOKIE}={value}; Domain=www.wygodnadieta.pl; Path=/; HttpOnly"),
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

    async fn send(&self, method: Method, path_and_query: &str, form: &[(&str, &str)], ajax: bool) -> Result<Resp> {
        let url = self.base.join(path_and_query).map_err(|e| Error::Precondition(e.to_string()))?;
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
        guard::check(method, &url, &body)?;

        let mut req = match method {
            Method::Get => self.http.get(url.clone()),
            Method::Post => self
                .http
                .post(url.clone())
                .header(CONTENT_TYPE, HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"))
                .body(body),
        };
        req = req.header("Referer", format!("{BASE}/pl/konto/zamowienia"));
        if ajax {
            req = req
                .header("X-Requested-With", "XMLHttpRequest")
                .header("Accept", "application/json, text/javascript, */*; q=0.01");
        }
        let resp = req.send().await?;
        let status = resp.status();
        if status.is_redirection() {
            let loc = resp.headers().get(LOCATION).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            return Ok(Resp::Redirect(loc));
        }
        if !status.is_success() {
            return Err(Error::Rejected(format!("HTTP {status} dla {}", url.path())));
        }
        Ok(Resp::Ok(resp.text().await?))
    }

    /// Pobiera obrazek (zdjęcie dania, ikona atrybutu). Nie wymaga sesji.
    async fn get_image(&self, path_and_query: &str) -> Result<Vec<u8>> {
        let url = self.base.join(path_and_query).map_err(|e| Error::Precondition(e.to_string()))?;
        guard::check(Method::Get, &url, "")?;
        let resp = self.http.get(url.clone()).header("Referer", format!("{BASE}/pl/konto/zamowienia")).send().await?;
        if !resp.status().is_success() {
            return Err(Error::Rejected(format!("HTTP {} dla {}", resp.status(), url.path())));
        }
        let bytes = resp.bytes().await?;
        if bytes.len() > MAX_IMAGE_BYTES || image_mime(&bytes).is_none() {
            return Err(Error::Rejected(format!("{} nie jest obrazkiem", url.path())));
        }
        Ok(bytes.to_vec())
    }

    /// Zdjęcie dania (`/menu_photo/{id}`).
    pub async fn photo(&self, variant_id: &str, version: Option<&str>) -> Result<Vec<u8>> {
        let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        if !digits(variant_id) {
            return Err(Error::Precondition("niepoprawny identyfikator zdjęcia".into()));
        }
        match version.filter(|v| digits(v)) {
            Some(v) => self.get_image(&format!("/menu_photo/{variant_id}?v={v}")).await,
            None => self.get_image(&format!("/menu_photo/{variant_id}")).await,
        }
    }

    /// Ikona atrybutu dania (`/files/attributes/{id}.png`).
    pub async fn attribute_icon(&self, id: u32) -> Result<Vec<u8>> {
        self.get_image(&format!("/files/attributes/{id}.png")).await
    }

    fn is_login_redirect(loc: &str) -> bool {
        loc.contains("autologin") || loc == "/" || loc.ends_with("wygodnadieta.pl/")
    }

    // ---------- sesja ----------

    /// Loguje się zapisanym loginem/hasłem i weryfikuje, że panel jest dostępny.
    pub async fn login(&self) -> Result<OrdersPage> {
        let _g = self.login_lock.lock().await;
        let creds = self.creds.lock().unwrap().clone().ok_or(Error::NoCredentials)?;
        if creds.login.trim().is_empty() || creds.password.is_empty() {
            return Err(Error::NoCredentials);
        }
        let body = match self
            .send(Method::Post, "/pl/popuplogin", &[("login", creds.login.trim()), ("pass", &creds.password)], true)
            .await?
        {
            Resp::Ok(b) => b,
            Resp::Redirect(l) => return Err(Error::LoginFailed(format!("nieoczekiwane przekierowanie: {l}"))),
        };
        let v: serde_json::Value = serde_json::from_str(&body).map_err(parse::ParseError::from)?;
        let msg = v["data"].as_str().unwrap_or("").trim().to_string();
        if !msg.is_empty() {
            self.logged_in.store(false, Ordering::Relaxed);
            let plain = regex::Regex::new(r"<[^>]+>").unwrap().replace_all(&msg, " ").to_string();
            return Err(Error::LoginFailed(plain.split_whitespace().collect::<Vec<_>>().join(" ")));
        }
        // Serwer potrafi zwrócić pusty komunikat także przy złych danych - weryfikujemy.
        match self.send(Method::Get, "/pl/konto/zamowienia", &[], false).await? {
            Resp::Ok(html) => {
                self.logged_in.store(true, Ordering::Relaxed);
                Ok(parse::orders_page(&html)?)
            }
            Resp::Redirect(_) => {
                self.logged_in.store(false, Ordering::Relaxed);
                Err(Error::LoginFailed("nieprawidłowy login lub hasło".into()))
            }
        }
    }

    /// Lista zamówień i dni; loguje ponownie, gdy sesja wygasła.
    pub async fn orders(&self) -> Result<OrdersPage> {
        match self.send(Method::Get, "/pl/konto/zamowienia", &[], false).await? {
            Resp::Ok(html) => {
                self.logged_in.store(true, Ordering::Relaxed);
                Ok(parse::orders_page(&html)?)
            }
            Resp::Redirect(loc) if Self::is_login_redirect(&loc) => {
                self.logged_in.store(false, Ordering::Relaxed);
                self.login().await
            }
            Resp::Redirect(loc) => Err(Error::Rejected(format!("nieoczekiwane przekierowanie: {loc}"))),
        }
    }

    /// `/flexmenu/*` zwraca `success:false` zarówno bez sesji, jak i poza oknem -
    /// więc przy `None` sprawdzamy sesję i próbujemy jeszcze raz.
    async fn post_json_with_relogin(&self, path: &str, form: &[(&str, &str)]) -> Result<(String, bool)> {
        let first = self.post_json(path, form).await?;
        if json_success(&first) {
            return Ok((first, true));
        }
        if self.check_session().await? {
            return Ok((first, false));
        }
        self.login().await?;
        let second = self.post_json(path, form).await?;
        let ok = json_success(&second);
        Ok((second, ok))
    }

    async fn post_json(&self, path: &str, form: &[(&str, &str)]) -> Result<String> {
        match self.send(Method::Post, path, form, true).await? {
            Resp::Ok(b) => Ok(b),
            Resp::Redirect(l) => Err(Error::Rejected(format!("nieoczekiwane przekierowanie: {l}"))),
        }
    }

    /// `true` gdy sesja jest aktywna.
    async fn check_session(&self) -> Result<bool> {
        let ok = matches!(self.send(Method::Get, "/pl/konto/zamowienia", &[], false).await?, Resp::Ok(_));
        self.logged_in.store(ok, Ordering::Relaxed);
        Ok(ok)
    }

    // ---------- odczyt ----------

    pub async fn flex_options(&self) -> Result<FlexOptions> {
        let (body, _) = self.post_json_with_relogin("/flexmenu/options", &[]).await?;
        parse::flex_options(&body)?.ok_or_else(|| Error::Rejected("brak opcji wyboru menu".into()))
    }

    /// `None` = brak menu dla tego dnia (poza oknem wyboru).
    pub async fn day_menu(&self, date: NaiveDate, pid: &str) -> Result<Option<DayMenu>> {
        let d = date.format("%Y-%m-%d").to_string();
        let (body, _) = self.post_json_with_relogin("/pl/flexmenu/menu", &[("date", &d), ("pid", pid)]).await?;
        Ok(parse::day_menu(&body, date, pid)?)
    }

    /// Strona „Twoje menu”: dania z dostawy (dziś, kilka dni wstecz i ok. 10 dni naprzód)
    /// oraz oceny. Loguje ponownie, gdy sesja wygasła.
    pub async fn my_menu(&self, designation_id: &str) -> Result<Vec<MyMenuDay>> {
        if designation_id.is_empty() || !designation_id.chars().all(|c| c.is_ascii_digit()) {
            return Err(Error::Precondition("niepoprawny identyfikator konta".into()));
        }
        let path = format!("/pl/konto/menu/{designation_id}");
        for attempt in 0..2 {
            match self.send(Method::Get, &path, &[], false).await? {
                Resp::Ok(html) => return Ok(parse::my_menu(&html)?),
                Resp::Redirect(loc) if attempt == 0 && Self::is_login_redirect(&loc) => {
                    self.logged_in.store(false, Ordering::Relaxed);
                    self.login().await?;
                }
                Resp::Redirect(loc) => return Err(Error::Rejected(format!("nieoczekiwane przekierowanie: {loc}"))),
            }
        }
        Err(Error::Rejected("strona „Twoje menu” jest niedostępna".into()))
    }

    // ---------- zapis ----------

    /// Zapisuje ocenę dania (1-5 gwiazdek) z opcjonalnymi uwagami - tak jak kliknięcie
    /// gwiazdki na stronie „Twoje menu”. Wywołujący powinien potem pobrać stronę
    /// ponownie i sprawdzić, że ocena się utrwaliła.
    pub async fn rate(&self, slot: &RatingSlot, rating: u8, comment: &str) -> Result<()> {
        self.ensure_writes_allowed()?;
        if !(1..=5).contains(&rating) {
            return Err(Error::Precondition("ocena musi być od 1 do 5".into()));
        }
        if comment.chars().count() > 200 {
            return Err(Error::Precondition("uwagi mogą mieć najwyżej 200 znaków".into()));
        }
        let r = rating.to_string();
        let (body, ok) = self
            .post_json_with_relogin(
                "/konto/change_rating",
                &[
                    ("rating", r.as_str()),
                    ("menu_name_id", slot.menu_name_id.as_str()),
                    ("product_id", slot.product_id.as_str()),
                    ("designation_id", slot.designation_id.as_str()),
                    ("description", comment),
                    ("modified", slot.modified.as_str()),
                ],
            )
            .await?;
        if !ok || !parse::rating_ok(&body)? {
            return Err(Error::Rejected("serwer nie przyjął oceny".into()));
        }
        Ok(())
    }

    /// Wybiera wariant `variant_id` w posiłku `meal_id` (0 = „wg preferencji”).
    /// Po zapisie ponownie pobiera menu i sprawdza, że wybór się utrwalił.
    pub async fn choose_meal(&self, date: NaiveDate, pid: &str, meal_id: i64, variant_id: &str) -> Result<DayMenu> {
        self.ensure_writes_allowed()?;
        if !variant_id.chars().all(|c| c.is_ascii_digit()) || !pid.chars().all(|c| c.is_ascii_digit()) {
            return Err(Error::Precondition("niepoprawny identyfikator".into()));
        }
        let opts = self.flex_options().await?;
        if !crate::cutoff::in_window(date, &opts) {
            return Err(Error::Precondition(format!(
                "dzień {date} jest poza oknem wyboru ({} - {})",
                opts.minimum_date, opts.maximum_date
            )));
        }
        let before = self
            .day_menu(date, pid)
            .await?
            .ok_or_else(|| Error::Precondition("menu na ten dzień jest niedostępne".into()))?;
        let meal = before
            .meals
            .iter()
            .find(|m| m.id == meal_id)
            .ok_or_else(|| Error::Precondition("nie ma takiego posiłku".into()))?;
        if variant_id != "0" && !meal.variants.iter().any(|v| v.id == variant_id) {
            return Err(Error::Precondition("ten wariant nie należy do posiłku".into()));
        }

        let d = date.format("%Y-%m-%d").to_string();
        let mid = meal_id.to_string();
        let (body, _) = self
            .post_json_with_relogin(
                "/flexmenu/change_meal",
                &[("date", &d), ("pid", pid), ("mid", &mid), ("nid", variant_id)],
            )
            .await?;
        if !parse::change_meal_ok(&body)? {
            return Err(Error::Rejected("serwer nie zapisał wyboru (być może minął termin)".into()));
        }

        let after = self
            .day_menu(date, pid)
            .await?
            .ok_or_else(|| Error::Rejected("po zapisie menu jest niedostępne".into()))?;
        let now = after.meals.iter().find(|m| m.id == meal_id).and_then(|m| m.selected()).map(|v| v.id.as_str());
        let expected = (variant_id != "0").then_some(variant_id);
        if now != expected {
            return Err(Error::Rejected(format!(
                "wybór się nie utrwalił (jest {:?}, oczekiwano {:?})",
                now, expected
            )));
        }
        Ok(after)
    }

    /// Krok 1 przeniesienia dnia - symulacja (nic nie zmienia).
    pub async fn simulate_move(&self, pid: &str, from: NaiveDate, to: NaiveDate) -> Result<MoveSimulation> {
        self.ensure_writes_allowed()?;
        let page = self.orders().await?;
        self.validate_move(&page, pid, from, to).await?;
        let designation = page.designation_id.clone().unwrap_or_default();
        let (f, t) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
        let body = self
            .post_json(
                "/pl/konto/przenies_dzien?s=1",
                &[("o_pid", pid), ("day_from", &f), ("day_to", &t), ("balance", "0"), ("designation_id", &designation)],
            )
            .await?;
        let sim = parse::move_simulation(&body)?;
        if sim.ok {
            *self.move_token.lock().unwrap() = Some(MoveToken { pid: pid.into(), from, to, at: Instant::now() });
        }
        Ok(sim)
    }

    /// Krok 2 - właściwe przeniesienie. Wymaga udanej symulacji tych samych dni
    /// w ciągu ostatnich 10 minut. Po operacji weryfikuje stan zamówień.
    pub async fn confirm_move(&self, pid: &str, from: NaiveDate, to: NaiveDate) -> Result<MoveResult> {
        self.ensure_writes_allowed()?;
        let token = self.move_token.lock().unwrap().take();
        match token {
            Some(t) if t.pid == pid && t.from == from && t.to == to && t.at.elapsed() < Duration::from_secs(600) => {}
            _ => return Err(Error::Precondition("najpierw wykonaj podgląd zmiany (symulację)".into())),
        }
        let before = self.orders().await?;
        self.validate_move(&before, pid, from, to).await?;
        let designation = before.designation_id.clone().unwrap_or_default();
        let (f, t) = (from.format("%Y-%m-%d").to_string(), to.format("%Y-%m-%d").to_string());
        let _ = self
            .send(
                Method::Post,
                "/pl/konto/przenies_dzien",
                &[("o_pid", pid), ("day_from", &f), ("day_to", &t), ("balance", "0"), ("designation_id", &designation)],
                false,
            )
            .await?;

        let after = self.orders().await?;
        let problems = verify_move(&before, &after, pid, from, to);
        if !problems.is_empty() {
            self.lock_writes(problems.join("; "));
        }
        Ok(MoveResult { verified: problems.is_empty(), problems, orders_after: after })
    }

    async fn validate_move(&self, page: &OrdersPage, pid: &str, from: NaiveDate, to: NaiveDate) -> Result<()> {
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
        let flex = page.days.iter().any(|d| d.pid == pid && d.flex);
        let min = if flex { Some(self.flex_options().await?.minimum_date) } else { page.minimum_date };
        if let Some(min) = min {
            if from < min {
                return Err(Error::Precondition(format!("dnia {from} nie można już zmienić")));
            }
            if to < min {
                return Err(Error::Precondition(format!("dzień docelowy musi być od {min}")));
            }
            if to > min + chrono::Duration::days(94) {
                return Err(Error::Precondition("dzień docelowy jest zbyt odległy".into()));
            }
        }
        Ok(())
    }
}

impl Default for WdClient {
    fn default() -> Self {
        Self::new()
    }
}

fn json_success(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("success").cloned())
        .is_some_and(|s| s == serde_json::Value::Bool(true) || s == 1 || s == "1")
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
