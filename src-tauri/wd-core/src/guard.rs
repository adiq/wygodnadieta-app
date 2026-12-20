//! Twarda bariera bezpieczeństwa: każde żądanie wychodzące do wygodnadieta.pl
//! musi przejść przez [`check`]. Dzięki temu aplikacja fizycznie nie jest w stanie
//! anulować zamówienia, zmienić diety, adresu, płatności itp. - nawet przez błąd w kodzie.
//!
//! Dozwolone zapisy: wybór dania, przeniesienie dnia i ocena dania. Każdy z nich
//! ma sprawdzaną treść - przechodzą tylko znane pola o poprawnym kształcie.

use serde_json::Value;
use std::fmt;

/// API panelu.
pub const HOST: &str = "www.wygodnadieta.pl";
/// Zdjęcia dań i ikony (tylko odczyt obrazków).
pub const CDN_HOST: &str = "cdn.wygodnadieta.pl";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
        })
    }
}

/// Słowa, które nigdy nie mogą pojawić się w adresie żądania do API ani w jego
/// treści (poza wolnym tekstem użytkownika) - druga warstwa, niezależna od allowlisty.
const DENY_SUBSTRINGS: &[&str] = &[
    "anuluj", "cancel", "koszyk", "cart", "reorder", "rezygn", "delete", "usun", "remove", "platnos", "payment", "/pay",
    "zmien", "addons", "address", "sets/diet", "preference", "pending-change", "voucher", "saldo", "subaccount", "password",
    "register", "logout", "unlink", "billing", "recipient", "consent", "/api/orders",
];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("zablokowane żądanie {method} {url}: {reason}")]
pub struct Blocked {
    pub method: String,
    pub url: String,
    pub reason: String,
}

fn blocked(method: Method, url: &str, reason: impl Into<String>) -> Blocked {
    Blocked { method: method.to_string(), url: url.to_string(), reason: reason.into() }
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.len() <= 12 && s.chars().all(|c| c.is_ascii_digit())
}

fn is_diet_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_date(s: &str) -> bool {
    s.len() == 10 && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

/// Która z dozwolonych operacji API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Read,
    Login,
    Selection,
    Rating,
    Reschedule,
    DismissNotice,
}

/// Dopasowuje metodę i ścieżkę do allowlisty. Zwraca operację i dozwolone parametry query.
fn classify(method: Method, path: &str) -> Option<(Op, &'static [&'static str])> {
    let seg: Vec<&str> = path.strip_prefix("/api/")?.split('/').collect();
    Some(match (method, seg.as_slice()) {
        (Method::Get, ["auth", "session"]) => (Op::Read, &[]),
        (Method::Get, ["account", "diets"]) => (Op::Read, &[]),
        (Method::Get, ["account", "orders"]) => (Op::Read, &[]),
        (Method::Get, ["account", "notices"]) => (Op::Read, &[]),
        (Method::Get, ["account", "notices", "history"]) => (Op::Read, &[]),
        (Method::Get, ["account", "diets", d, "menu"]) if is_diet_id(d) => (Op::Read, &["order"]),
        (Method::Get, ["account", "diets", d, "days"]) if is_diet_id(d) => (Op::Read, &["order"]),
        (Method::Get, ["account", "diets", d, "ratings", "pending"]) if is_diet_id(d) => (Op::Read, &[]),
        (Method::Get, ["account", "diets", d, "ratings", "day", day]) if is_diet_id(d) && is_date(day) => (Op::Read, &[]),
        (Method::Post, ["auth", "login"]) => (Op::Login, &[]),
        (Method::Put, ["account", "diets", d, "menu", "selection"]) if is_diet_id(d) => (Op::Selection, &[]),
        (Method::Put, ["account", "diets", d, "ratings", "day", day]) if is_diet_id(d) && is_date(day) => (Op::Rating, &[]),
        (Method::Post, ["account", "orders", o, "sets", "reschedule"]) if is_digits(o) => (Op::Reschedule, &[]),
        (Method::Post, ["account", "notices", n, "dismiss"]) if is_digits(n) => (Op::DismissNotice, &[]),
        _ => return None,
    })
}

/// Sprawdza, czy żądanie może wyjść do sieci.
pub fn check(method: Method, url: &url::Url, body: &str) -> Result<(), Blocked> {
    let full = url.as_str();
    if url.scheme() != "https" {
        return Err(blocked(method, full, "tylko https"));
    }
    if url.username() != "" || url.password().is_some() || url.port().is_some() || url.fragment().is_some() {
        return Err(blocked(method, full, "niedozwolony format URL"));
    }
    match url.host_str() {
        Some(HOST) => {}
        Some(CDN_HOST) => return check_image(method, url, body),
        _ => return Err(blocked(method, full, "nieznany host")),
    }

    let lower_url = full.to_lowercase();
    for bad in DENY_SUBSTRINGS {
        if lower_url.contains(bad) {
            return Err(blocked(method, full, format!("zakazane słowo w URL: {bad}")));
        }
    }
    let Some((op, allowed_query)) = classify(method, url.path()) else {
        return Err(blocked(method, full, "ścieżka spoza allowlisty"));
    };
    for (k, v) in url.query_pairs() {
        if !allowed_query.contains(&k.as_ref()) {
            return Err(blocked(method, full, format!("niedozwolony parametr query: {k}")));
        }
        if !is_digits(&v) {
            return Err(blocked(method, full, format!("niepoprawna wartość parametru query: {k}")));
        }
    }
    if url.query().is_some() && url.query_pairs().count() == 0 {
        return Err(blocked(method, full, "niepoprawne query"));
    }

    let checked = match op {
        Op::Read if body.is_empty() => Ok(()),
        Op::Read => Err("odczyt nie może mieć treści".to_string()),
        Op::Login => check_login_body(body),
        Op::Selection => check_selection_body(body),
        Op::Rating => check_rating_body(body),
        Op::Reschedule => check_reschedule_body(body),
        Op::DismissNotice if body.is_empty() => Ok(()),
        Op::DismissNotice => Err("zamknięcie komunikatu nie ma treści".to_string()),
    };
    checked.map_err(|why| blocked(method, full, why))?;

    // Wolny tekst użytkownika (hasło, uwagi do oceny) nie jest skanowany - mógłby
    // zawierać np. "cart" albo "usunąłbym kolendrę". Pozostałe treści - zawsze.
    if matches!(op, Op::Selection | Op::Reschedule) {
        let lower_body = body.to_lowercase();
        for bad in DENY_SUBSTRINGS {
            if lower_body.contains(bad) {
                return Err(blocked(method, full, format!("zakazane słowo w treści: {bad}")));
            }
        }
    }
    Ok(())
}

/// CDN: wyłącznie pobieranie obrazków, bez parametrów i bez treści.
fn check_image(method: Method, url: &url::Url, body: &str) -> Result<(), Blocked> {
    let full = url.as_str();
    if method != Method::Get || !body.is_empty() {
        return Err(blocked(method, full, "z CDN można tylko pobierać obrazki"));
    }
    if url.query().is_some() {
        return Err(blocked(method, full, "adres obrazka nie może mieć parametrów"));
    }
    let path = url.path().to_lowercase();
    if path.contains("..") || ![".webp", ".png", ".jpg", ".jpeg", ".gif"].iter().any(|ext| path.ends_with(ext)) {
        return Err(blocked(method, full, "to nie jest adres obrazka"));
    }
    Ok(())
}

/// Obiekt JSON zawierający wyłącznie pola z `allowed` i wszystkie z `required`.
fn object<'a>(body: &'a str, parsed: &'a mut Value, allowed: &[&str], required: &[&str]) -> Result<&'a serde_json::Map<String, Value>, String> {
    *parsed = serde_json::from_str(body).map_err(|_| "treść nie jest poprawnym JSON-em".to_string())?;
    let map = parsed.as_object().ok_or("treść musi być obiektem JSON")?;
    if let Some(k) = map.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!("niedozwolone pole: {k}"));
    }
    if let Some(k) = required.iter().find(|k| !map.contains_key(**k)) {
        return Err(format!("brak pola: {k}"));
    }
    Ok(map)
}

fn str_field<'a>(map: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    map.get(key).and_then(Value::as_str)
}

fn check_login_body(body: &str) -> Result<(), String> {
    let mut v = Value::Null;
    let map = object(body, &mut v, &["email", "password"], &["email", "password"])?;
    if map.values().all(Value::is_string) {
        Ok(())
    } else {
        Err("logowanie: e-mail i hasło muszą być tekstem".into())
    }
}

/// Wybór dania: data, posiłek, danie i numer zamówienia - nic więcej.
fn check_selection_body(body: &str) -> Result<(), String> {
    let mut v = Value::Null;
    let map = object(body, &mut v, &["iso", "mealId", "dishId", "orderId"], &["iso", "mealId", "dishId"])?;
    if !str_field(map, "iso").is_some_and(is_date) {
        return Err("wybór dania: niepoprawna data".into());
    }
    for key in ["mealId", "dishId", "orderId"] {
        if map.contains_key(key) && !str_field(map, key).is_some_and(is_digits) {
            return Err(format!("wybór dania: niepoprawne pole {key}"));
        }
    }
    Ok(())
}

/// Ocena: pozycja dostawy, 1-5 gwiazdek i uwagi do 200 znaków.
fn check_rating_body(body: &str) -> Result<(), String> {
    let mut v = Value::Null;
    let map = object(body, &mut v, &["itemId", "stars", "note"], &["itemId", "stars", "note"])?;
    if !str_field(map, "itemId").is_some_and(is_digits) {
        return Err("ocena: niepoprawna pozycja".into());
    }
    if !map["stars"].as_u64().is_some_and(|s| (1..=5).contains(&s)) {
        return Err("ocena: gwiazdki muszą być liczbą 1-5".into());
    }
    if !str_field(map, "note").is_some_and(|n| n.chars().count() <= 200) {
        return Err("ocena: uwagi mogą mieć najwyżej 200 znaków".into());
    }
    Ok(())
}

/// Przeniesienie dokładnie jednego dnia: podgląd (`preview: true`) albo zapis
/// bez zgody na dopłatę (`acceptValueTo: null`).
fn check_reschedule_body(body: &str) -> Result<(), String> {
    let mut v = Value::Null;
    let map = object(body, &mut v, &["moves", "preview", "acceptValueTo"], &["moves"])?;
    let moves = map["moves"].as_array().filter(|m| m.len() == 1).ok_or("przeniesienie: dokładnie jeden dzień naraz")?;
    let one = moves[0].as_object().filter(|m| m.len() == 2).ok_or("przeniesienie: niepoprawny opis dnia")?;
    if !one.get("setId").and_then(Value::as_u64).is_some_and(|n| n > 0) {
        return Err("przeniesienie: niepoprawny identyfikator dnia".into());
    }
    if !str_field(one, "date").is_some_and(is_date) {
        return Err("przeniesienie: niepoprawna data".into());
    }
    match (map.get("preview"), map.get("acceptValueTo")) {
        (Some(Value::Bool(true)), None) | (None, Some(Value::Null)) => Ok(()),
        _ => Err("przeniesienie: tylko podgląd albo zapis bez dopłaty".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    const API: &str = "https://www.wygodnadieta.pl/api";

    #[test]
    fn allows_known_endpoints() {
        let ok: Vec<(Method, String, &str)> = vec![
            (Method::Get, format!("{API}/auth/session"), ""),
            (Method::Get, format!("{API}/account/diets"), ""),
            (Method::Get, format!("{API}/account/orders"), ""),
            (Method::Get, format!("{API}/account/notices"), ""),
            (Method::Get, format!("{API}/account/notices/history"), ""),
            (Method::Post, format!("{API}/account/notices/14/dismiss"), ""),
            (Method::Get, format!("{API}/account/diets/g18-100001/menu?order=800001"), ""),
            (Method::Get, format!("{API}/account/diets/g18-100001/menu"), ""),
            (Method::Get, format!("{API}/account/diets/g18-100001/days?order=800001"), ""),
            (Method::Get, format!("{API}/account/diets/g18-100001/ratings/pending"), ""),
            (Method::Get, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), ""),
            // hasło to wolny tekst - "cart" w haśle nie może blokować logowania
            (Method::Post, format!("{API}/auth/login"), r#"{"email":"a@b.pl","password":"cart123-cancel"}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/menu/selection"), r#"{"iso":"2026-12-23","mealId":"1","dishId":"372808","orderId":"800001"}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), r#"{"itemId":"12804161","stars":5,"note":""}"#),
            // uwagi to wolny tekst - "usunąłbym", "zmieniłbym" nie mogą blokować oceny
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), r#"{"itemId":"12804161","stars":2,"note":"usunąłbym kolendrę, zmieniłbym sos"}"#),
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":18956759,"date":"2026-12-24"}],"preview":true}"#),
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":18956759,"date":"2026-12-24"}],"acceptValueTo":null}"#),
            (Method::Get, "https://cdn.wygodnadieta.pl/meal_photo/import/menu01/ND4-%C5%9A-4.webp".to_string(), ""),
            (Method::Get, "https://cdn.wygodnadieta.pl/web/005/347_atrybut-15_cf33c6b8.png".to_string(), ""),
        ];
        for (m, url, body) in ok {
            assert_eq!(check(m, &u(&url), body), Ok(()), "{m} {url}");
        }
    }

    #[test]
    fn blocks_cancel_and_other_dangerous_endpoints() {
        let sel = r#"{"iso":"2026-12-23","mealId":"1","dishId":"372808","orderId":"800001"}"#;
        let bad: Vec<(Method, String, &str)> = vec![
            // wszystko, co zmienia zamówienie inaczej niż wybór dania / przeniesienie dnia
            (Method::Post, format!("{API}/account/orders/800001/sets/diet"), "{}"),
            (Method::Post, format!("{API}/account/orders/800001/sets/address"), "{}"),
            (Method::Put, format!("{API}/account/orders/800001/preference"), "{}"),
            (Method::Put, format!("{API}/account/orders/800001/recipient"), "{}"),
            (Method::Post, format!("{API}/account/orders/800001/pay"), "{}"),
            (Method::Post, format!("{API}/account/orders/800001/addons/edit"), "{}"),
            (Method::Post, format!("{API}/account/orders/800001/addons/cancel"), "{}"),
            (Method::Get, format!("{API}/account/orders/800001/pending-change"), ""),
            (Method::Post, format!("{API}/account/orders/800001/cancel"), "{}"),
            (Method::Post, format!("{API}/orders"), "{}"),
            (Method::Post, format!("{API}/cart/items"), "{}"),
            (Method::Post, format!("{API}/payments/retry"), "{}"),
            (Method::Post, format!("{API}/account/saldo/pay-all"), "{}"),
            (Method::Put, format!("{API}/account"), "{}"),
            (Method::Post, format!("{API}/account/addresses"), "{}"),
            (Method::Post, format!("{API}/auth/logout"), ""),
            (Method::Post, format!("{API}/auth/password/change"), "{}"),
            (Method::Post, format!("{API}/auth/register"), "{}"),
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings"), r#"{"stars":5}"#),
            (Method::Get, format!("{API}/account/orders/800001"), ""),
            (Method::Get, format!("{API}/account/dashboard"), ""),
            // komunikat można tylko zamknąć: bez treści, z liczbowym identyfikatorem
            (Method::Post, format!("{API}/account/notices/14/dismiss"), "{}"),
            (Method::Post, format!("{API}/account/notices/abc/dismiss"), ""),
            (Method::Put, format!("{API}/account/notices/14/dismiss"), ""),
            (Method::Post, format!("{API}/account/notices/14"), ""),
            (Method::Get, format!("{API}/account/notices/14"), ""),
            (Method::Get, format!("{API}/account/notices/history?offset=20"), ""),
            // dozwolona ścieżka, ale zła metoda / host / schemat / query
            (Method::Post, format!("{API}/account/diets/g18-100001/menu/selection"), sel),
            (Method::Get, format!("{API}/account/diets/g18-100001/menu/selection"), ""),
            (Method::Put, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":1,"date":"2026-12-24"}],"preview":true}"#),
            (Method::Put, "https://evil.example/api/account/diets/g18-100001/menu/selection".to_string(), sel),
            (Method::Put, "http://www.wygodnadieta.pl/api/account/diets/g18-100001/menu/selection".to_string(), sel),
            (Method::Put, format!("{API}/account/diets/g18-100001/menu/selection?x=1"), sel),
            (Method::Get, format!("{API}/account/diets/g18-100001/menu?order=1%20OR%201"), ""),
            (Method::Get, format!("{API}/account/diets/g18-100001/menu?set=5"), ""),
            (Method::Get, format!("{API}/account/diets/../orders/800001/pay/menu"), ""),
            (Method::Get, format!("{API}/account/diets/a%2Fb/menu"), ""),
            (Method::Get, format!("{API}/account/diets/g18-100001/ratings/day/2026-13-40"), ""),
            (Method::Get, format!("{API}/account/diets"), "{}"),
            // wybór dania: tylko znane pola o poprawnym kształcie
            (Method::Put, format!("{API}/account/diets/g18-100001/menu/selection"), ""),
            (Method::Put, format!("{API}/account/diets/g18-100001/menu/selection"), r#"{"iso":"2026-12-23","mealId":"1"}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/menu/selection"), r#"{"iso":"jutro","mealId":"1","dishId":"2"}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/menu/selection"), r#"{"iso":"2026-12-23","mealId":"1","dishId":"2 OR 1"}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/menu/selection"), r#"{"iso":"2026-12-23","mealId":"1","dishId":"2","cancel":true}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/menu/selection"), r#"[{"iso":"2026-12-23","mealId":"1","dishId":"2"}]"#),
            // ocena: 1-5 gwiazdek, liczbowa pozycja, uwagi do 200 znaków, bez dodatkowych pól
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), r#"{"itemId":"1","stars":0,"note":""}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), r#"{"itemId":"1","stars":6,"note":""}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), r#"{"itemId":"1","stars":"5","note":""}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), r#"{"itemId":"1 OR 1","stars":5,"note":""}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), r#"{"itemId":"1","stars":5,"note":"","orderId":"800001"}"#),
            (Method::Put, format!("{API}/account/diets/g18-100001/ratings/day/2026-12-19"), r#"{"itemId":"1","stars":5}"#),
            // przeniesienie: jeden dzień, podgląd albo zapis bez dopłaty
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[]}"#),
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":1,"date":"2026-12-24"}]}"#),
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":1,"date":"2026-12-24"}],"preview":false}"#),
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":1,"date":"2026-12-24"}],"acceptValueTo":"250.00"}"#),
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":1,"date":"2026-12-24"},{"setId":2,"date":"2026-12-25"}],"preview":true}"#),
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":1,"date":"2026-12-24","dietId":"7"}],"preview":true}"#),
            (Method::Post, format!("{API}/account/orders/800001/sets/reschedule"), r#"{"moves":[{"setId":"1","date":"2026-12-24"}],"preview":true}"#),
            (Method::Post, format!("{API}/account/orders/abc/sets/reschedule"), r#"{"moves":[{"setId":1,"date":"2026-12-24"}],"preview":true}"#),
            // logowanie: tylko e-mail i hasło
            (Method::Post, format!("{API}/auth/login"), r#"{"email":"a@b.pl","password":"x","remember":true}"#),
            (Method::Post, format!("{API}/auth/login"), r#"{"email":"a@b.pl"}"#),
            // stare adresy panelu
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/anuluj_zamowienie".to_string(), ""),
            (Method::Post, "https://www.wygodnadieta.pl/flexmenu/change_meal".to_string(), ""),
            // CDN: tylko obrazki, tylko GET
            (Method::Get, "https://cdn.wygodnadieta.pl/web/app.js".to_string(), ""),
            (Method::Get, "https://cdn.wygodnadieta.pl/meal_photo/a.webp?x=1".to_string(), ""),
            (Method::Post, "https://cdn.wygodnadieta.pl/meal_photo/a.webp".to_string(), ""),
            (Method::Put, "https://cdn.wygodnadieta.pl/meal_photo/a.webp".to_string(), "x"),
        ];
        for (m, url, body) in bad {
            assert!(check(m, &u(&url), body).is_err(), "powinno być zablokowane: {m} {url} [{body}]");
        }
    }
}
