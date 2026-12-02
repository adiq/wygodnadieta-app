//! Twarda bariera bezpieczeństwa: każde żądanie wychodzące do wygodnadieta.pl
//! musi przejść przez [`check`]. Dzięki temu aplikacja fizycznie nie jest w stanie
//! anulować zamówienia, zmienić diety, adresu itp. — nawet przez błąd w kodzie.

use std::fmt;

pub const HOST: &str = "www.wygodnadieta.pl";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Method::Get => "GET",
            Method::Post => "POST",
        })
    }
}

/// Jak dopasowujemy ścieżkę.
enum Rule {
    /// Dokładnie ta ścieżka (bez query).
    Exact(&'static str),
    /// Prefiks + reszta złożona wyłącznie z cyfr (np. `/menu_photo/123`).
    PrefixDigits(&'static str),
    /// Prefiks + cyfry + `.png`.
    PrefixDigitsPng(&'static str),
}

/// Pełna lista dozwolonych żądań. Wszystko spoza listy jest odrzucane.
const ALLOW: &[(Method, Rule, &[&str])] = &[
    // --- odczyt ---
    (Method::Get, Rule::Exact("/pl/konto/zamowienia"), &[]),
    (Method::Get, Rule::PrefixDigits("/menu_photo/"), &["v"]),
    (Method::Get, Rule::PrefixDigitsPng("/files/attributes/"), &[]),
    (Method::Post, Rule::Exact("/pl/popuplogin"), &[]),
    (Method::Post, Rule::Exact("/flexmenu/options"), &[]),
    (Method::Post, Rule::Exact("/pl/flexmenu/menu"), &[]),
    // --- zapis (jedyne dozwolone) ---
    (Method::Post, Rule::Exact("/flexmenu/change_meal"), &[]),
    (Method::Post, Rule::Exact("/pl/konto/przenies_dzien"), &["s"]),
];

/// Słowa, które nigdy nie mogą pojawić się w URL ani treści żądania —
/// niezależnie od allowlisty (druga, niezależna warstwa).
const DENY_SUBSTRINGS: &[&str] = &[
    "anuluj", "cancel", "zmien_", "koszyk", "cart", "reorder", "rezygn", "delete", "usun",
    "remove", "platnos", "payment", "change_rating", "zmien",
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

/// Sprawdza, czy żądanie może wyjść do sieci.
pub fn check(method: Method, url: &url::Url, body: &str) -> Result<(), Blocked> {
    let full = url.as_str();
    if url.scheme() != "https" {
        return Err(blocked(method, full, "tylko https"));
    }
    if url.host_str() != Some(HOST) {
        return Err(blocked(method, full, "nieznany host"));
    }
    if url.username() != "" || url.password().is_some() || url.port().is_some() || url.fragment().is_some() {
        return Err(blocked(method, full, "niedozwolony format URL"));
    }

    let lower_url = full.to_lowercase();
    let lower_body = body.to_lowercase();
    for bad in DENY_SUBSTRINGS {
        if lower_url.contains(bad) {
            return Err(blocked(method, full, format!("zakazane słowo w URL: {bad}")));
        }
        // Treść logowania zawiera hasło użytkownika — nie skanujemy jej, żeby
        // hasło zawierające np. "cart" nie blokowało logowania.
        if url.path() != "/pl/popuplogin" && lower_body.contains(bad) {
            return Err(blocked(method, full, format!("zakazane słowo w treści: {bad}")));
        }
    }

    let path = url.path();
    let rule = ALLOW.iter().find(|(m, rule, _)| {
        *m == method
            && match rule {
                Rule::Exact(p) => path == *p,
                Rule::PrefixDigits(p) => path
                    .strip_prefix(p)
                    .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())),
                Rule::PrefixDigitsPng(p) => path
                    .strip_prefix(p)
                    .and_then(|rest| rest.strip_suffix(".png"))
                    .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())),
            }
    });
    let Some((_, _, allowed_query)) = rule else {
        return Err(blocked(method, full, "ścieżka spoza allowlisty"));
    };
    for (k, _) in url.query_pairs() {
        if !allowed_query.contains(&k.as_ref()) {
            return Err(blocked(method, full, format!("niedozwolony parametr query: {k}")));
        }
    }
    if url.query().is_some() && url.query_pairs().count() == 0 {
        return Err(blocked(method, full, "niepoprawne query"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    #[test]
    fn allows_known_endpoints() {
        let ok = [
            (Method::Get, "https://www.wygodnadieta.pl/pl/konto/zamowienia", ""),
            (Method::Get, "https://www.wygodnadieta.pl/menu_photo/368962?v=10042", ""),
            (Method::Get, "https://www.wygodnadieta.pl/files/attributes/11.png", ""),
            (Method::Post, "https://www.wygodnadieta.pl/pl/popuplogin", "login=a%40b.pl&pass=cart123"),
            (Method::Post, "https://www.wygodnadieta.pl/flexmenu/options", ""),
            (Method::Post, "https://www.wygodnadieta.pl/pl/flexmenu/menu", "date=2026-12-04&pid=1"),
            (Method::Post, "https://www.wygodnadieta.pl/flexmenu/change_meal", "date=2026-12-04&pid=1&mid=1&nid=2"),
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/przenies_dzien?s=1", "o_pid=1&day_from=2026-12-04&day_to=2026-12-05&balance=0&designation_id=1"),
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/przenies_dzien", "o_pid=1&day_from=2026-12-04&day_to=2026-12-05&balance=0&designation_id=1"),
        ];
        for (m, url, body) in ok {
            assert_eq!(check(m, &u(url), body), Ok(()), "{m} {url}");
        }
    }

    #[test]
    fn blocks_cancel_and_other_dangerous_endpoints() {
        let bad = [
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/anuluj_zamowienie", "order_id=478162&designation_id=122128"),
            (Method::Get, "https://www.wygodnadieta.pl/pl/konto/anuluj_zamowienie?order_id=1", ""),
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/zmien_diete", ""),
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/zmien_adres", ""),
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/zmien_preferencje", ""),
            (Method::Post, "https://www.wygodnadieta.pl/pl/koszyk2?=q=1", "reorder=1"),
            (Method::Post, "https://www.wygodnadieta.pl/pl/koszyk3", ""),
            (Method::Post, "https://www.wygodnadieta.pl/konto/change_rating", ""),
            (Method::Post, "https://www.wygodnadieta.pl/days_extra_info/approve", ""),
            (Method::Post, "https://www.wygodnadieta.pl/touch", ""),
            (Method::Post, "https://www.wygodnadieta.pl/login_check", ""),
            // dozwolona ścieżka, ale zła metoda / host / schemat / query / treść
            (Method::Get, "https://www.wygodnadieta.pl/flexmenu/change_meal?date=1", ""),
            (Method::Post, "https://evil.example/flexmenu/change_meal", ""),
            (Method::Post, "http://www.wygodnadieta.pl/flexmenu/change_meal", ""),
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/przenies_dzien?action=anuluj", ""),
            (Method::Post, "https://www.wygodnadieta.pl/pl/konto/przenies_dzien?x=1", ""),
            (Method::Post, "https://www.wygodnadieta.pl/flexmenu/change_meal", "date=1&cancel=1"),
            (Method::Get, "https://www.wygodnadieta.pl/menu_photo/../pl/konto/anuluj_zamowienie", ""),
            (Method::Get, "https://www.wygodnadieta.pl/menu_photo/12a", ""),
            (Method::Get, "https://www.wygodnadieta.pl/pl/konto/zamowienia/122128", ""),
        ];
        for (m, url, body) in bad {
            assert!(check(m, &u(url), body).is_err(), "powinno być zablokowane: {m} {url} [{body}]");
        }
    }
}
