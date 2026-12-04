//! Parsowanie odpowiedzi panelu: HTML listy zamówień oraz JSON-y `/flexmenu/*`.

use crate::models::*;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use regex::Regex;
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("nieoczekiwany format odpowiedzi: {0}")]
    Format(String),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}

fn date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("poprawny selektor")
}

fn first_line(el: ElementRef) -> String {
    el.text()
        .map(|t| t.trim())
        .find(|t| !t.is_empty())
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

static DAY_CLASS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^day_(\d+)_(\d{4}-\d{2}-\d{2})$").unwrap());
static MIN_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"var\s+minimum_date_str\s*=\s*'(\d{4}-\d{2}-\d{2})'").unwrap());
static DESIGNATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/pl/konto/menu/(\d+)").unwrap());

/// Parsuje `GET /pl/konto/zamowienia`.
pub fn orders_page(html: &str) -> Result<OrdersPage, ParseError> {
    let doc = Html::parse_document(html);

    let mut orders = Vec::new();
    let td = sel("td");
    for row in doc.select(&sel("tr.order-row")) {
        let a = |k: &str| row.value().attr(k).unwrap_or_default().to_string();
        let cells: Vec<ElementRef> = row.select(&td).collect();
        let cell = |i: usize| cells.get(i).map(|c| first_line(*c)).unwrap_or_default();
        orders.push(Order {
            order_id: a("data-id"),
            designation_id: a("data-designation_id"),
            starts: date(&a("data-starts")).ok_or_else(|| ParseError::Format("data-starts".into()))?,
            ends: date(&a("data-ends")).ok_or_else(|| ParseError::Format("data-ends".into()))?,
            diet_name: cell(1),
            value: cell(3),
            status: cell(4),
        });
    }

    let mut days: BTreeMap<(NaiveDate, String), DeliveryDay> = BTreeMap::new();
    for input in doc.select(&sel("input[type=hidden]")) {
        let v = input.value();
        let Some(class) = v.attr("class") else { continue };
        let Some(c) = DAY_CLASS.captures(class.trim()) else { continue };
        let Some(d) = date(&c[2]) else { continue };
        let a = |k: &str| v.attr(k).unwrap_or_default().trim().to_string();
        let pid = c[1].to_string();
        days.entry((d, pid.clone())).or_insert_with(|| DeliveryDay {
            date: d,
            weekday: a("data-weekday"),
            pid,
            order_id: a("data-order-id"),
            product_id: a("data-product-id"),
            diet: a("data-diet"),
            delivery_hour: a("data-hour"),
            flex_preference: a("data-flex_preference"),
            flex: a("data-flex") == "1",
            server_flag: a("data-flex-changed-date") == "1",
        });
    }

    let mut periods = Vec::new();
    for input in doc.select(&sel(r#"input[id^="period-inp_"]"#)) {
        let id = input.value().attr("id").unwrap_or_default();
        let Some(pid) = id.strip_prefix("period-inp_") else { continue };
        if !pid.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let list = input
            .value()
            .attr("value")
            .unwrap_or_default()
            .split(',')
            .filter_map(date)
            .collect();
        periods.push((pid.to_string(), list));
    }

    let minimum_date = MIN_DATE.captures(html).and_then(|c| date(&c[1]));
    let designation_id = DESIGNATION.captures(html).map(|c| c[1].to_string());

    if orders.is_empty() && days.is_empty() && designation_id.is_none() {
        return Err(ParseError::Format("strona nie wygląda na panel zamówień".into()));
    }

    Ok(OrdersPage { designation_id, minimum_date, orders, days: days.into_values().collect(), periods })
}

// ---------- „Twoje menu” ----------

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn el_text(el: ElementRef) -> String {
    squash(&el.text().collect::<String>())
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+(?:[.,]\d+)?)").unwrap());

fn first_number(s: &str) -> Option<f64> {
    NUMBER.captures(s).and_then(|c| c[1].replace(',', ".").parse().ok())
}

/// Odcina etykietę w rodzaju „alergeny:” / „skład:” z początku tekstu.
fn strip_label(s: &str) -> String {
    match s.split_once(':') {
        Some((label, rest)) if label.chars().count() <= 12 => rest.trim().to_string(),
        _ => s.trim().to_string(),
    }
}

/// Parsuje `GET /pl/konto/menu/{designation_id}` - menu z dostawy i oceny dań.
pub fn my_menu(html: &str) -> Result<Vec<MyMenuDay>, ParseError> {
    let doc = Html::parse_document(html);
    if doc.select(&sel("#account-menu")).next().is_none() {
        return Err(ParseError::Format("strona nie wygląda na „Twoje menu”".into()));
    }
    let (s_diet, s_meal, s_type, s_kcal, s_desc) =
        (sel(".day-head .diet"), sel(".day-body .meal"), sel(".type"), sel(".kcal"), sel("div.description"));
    let (s_nutrient, s_div, s_allergens, s_comp) =
        (sel(".nutrient"), sel("div"), sel(".details .allergens"), sel(".composition"));
    let (s_rating, s_comment) = (sel("div.rating[data-menu_name_id]"), sel("textarea.rating-description-input"));

    let mut days = Vec::new();
    for slide in doc.select(&sel("#account-menu div.slide[data-date]")) {
        let Some(d) = slide.value().attr("data-date").and_then(date) else { continue };
        let diet = slide.select(&s_diet).next().map(el_text).unwrap_or_default();
        let mut meals = Vec::new();
        for m in slide.select(&s_meal) {
            let raw_name = m.select(&s_desc).next().map(el_text).unwrap_or_default();
            let reheat = raw_name.ends_with('*');
            let name = raw_name.trim_end_matches('*').trim().to_string();
            let mut meal = MyMeal {
                kind: m.select(&s_type).next().map(el_text).unwrap_or_default(),
                name,
                kcal: m.select(&s_kcal).next().and_then(|e| first_number(&el_text(e))),
                proteins: None,
                fat: None,
                fat_saturated: None,
                carbo: None,
                sugar: None,
                salt: None,
                allergens: m
                    .select(&s_allergens)
                    .next()
                    .map(|e| strip_label(&el_text(e)).split(", ").map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect())
                    .unwrap_or_default(),
                composition: m.select(&s_comp).next().map(|e| strip_label(&el_text(e))).filter(|c| !c.is_empty()),
                reheat,
                rating: None,
            };
            for n in m.select(&s_nutrient) {
                let cells: Vec<String> = n.select(&s_div).map(el_text).collect();
                let [label, value] = cells.as_slice() else { continue };
                let v = first_number(value);
                match label.to_lowercase().as_str() {
                    "tłuszcz" => meal.fat = v,
                    "w tym nkt" => meal.fat_saturated = v,
                    "węglowodany" => meal.carbo = v,
                    "w tym cukry" => meal.sugar = v,
                    "białko" => meal.proteins = v,
                    "sól" => meal.salt = v,
                    _ => {}
                }
            }
            if let Some(r) = m.select(&s_rating).next() {
                let a = |k: &str| r.value().attr(k).unwrap_or_default().trim().to_string();
                let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
                let (menu_name_id, product_id, designation_id) = (a("data-menu_name_id"), a("data-product_id"), a("data-designation_id"));
                if digits(&menu_name_id) && digits(&product_id) && digits(&designation_id) {
                    meal.rating = Some(RatingSlot {
                        menu_name_id,
                        product_id,
                        designation_id,
                        modified: a("data-modified"),
                        rating: a("data-rating").parse::<u8>().unwrap_or(0).min(5),
                        comment: m.select(&s_comment).next().map(|t| t.text().collect::<String>().trim().to_string()).unwrap_or_default(),
                        editable: true,
                    });
                }
            }
            if !meal.kind.is_empty() || !meal.name.is_empty() {
                meals.push(meal);
            }
        }
        days.push(MyMenuDay { date: d, diet, meals });
    }
    Ok(days)
}

/// Odpowiedź `change_rating`.
pub fn rating_ok(body: &str) -> Result<bool, ParseError> {
    let v: Value = serde_json::from_str(body)?;
    Ok(success(&v))
}

// ---------- JSON ----------

/// Serwer zwraca liczby raz jako string, raz jako number.
fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
}

fn flag(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        Value::String(s) => !matches!(s.trim(), "" | "0" | "false"),
        _ => false,
    }
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn success(v: &Value) -> bool {
    v.get("success").map(flag).unwrap_or(false)
}

/// Parsuje datę/czas z `blocked_days` tak jak `Date.parse` w przeglądarce
/// (sama data → północ).
fn date_time(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M"))
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
        .ok()
        .or_else(|| date(s).map(|d| d.and_time(NaiveTime::MIN)))
}

/// `None` = `success:false` (brak sesji albo brak danych).
pub fn flex_options(body: &str) -> Result<Option<FlexOptions>, ParseError> {
    let v: Value = serde_json::from_str(body)?;
    if !success(&v) {
        return Ok(None);
    }
    let d = &v["data"];
    let hour_s = text(&d["hour"]).ok_or_else(|| ParseError::Format("options.hour".into()))?;
    let (h, m) = hour_s.split_once(':').unwrap_or((&hour_s, "0"));
    let mut blocked_days = Vec::new();
    if let Value::Object(map) = &d["blocked_days"] {
        for (k, val) in map {
            if let (Some(k), Some(val)) = (date_time(k), text(val).as_deref().and_then(date_time)) {
                blocked_days.push((k, val));
            }
        }
    }
    Ok(Some(FlexOptions {
        back: num(&d["back"]).unwrap_or(2.0) as u32,
        hour: h.trim().parse().unwrap_or(16),
        minute: m.trim().parse().unwrap_or(0),
        minimum_date: text(&d["minimum_date"])
            .and_then(|s| date(&s))
            .ok_or_else(|| ParseError::Format("options.minimum_date".into()))?,
        maximum_date: text(&d["maximum_date"])
            .and_then(|s| date(&s))
            .ok_or_else(|| ParseError::Format("options.maximum_date".into()))?,
        blocked_days,
    }))
}

/// `None` = `success:false` (dzień poza oknem wyboru albo brak sesji).
pub fn day_menu(body: &str, date: NaiveDate, pid: &str) -> Result<Option<DayMenu>, ParseError> {
    let v: Value = serde_json::from_str(body)?;
    let Some(list) = v["data"].as_array().filter(|a| success(&v) && !a.is_empty()) else {
        return Ok(None);
    };
    let trans = &v["trans"];
    let tr = |key: &str| text(&trans[key]).unwrap_or_else(|| key.to_string());

    let mut meals = Vec::new();
    for m in list {
        let raw_name = text(&m["name"]).unwrap_or_default();
        let mut variants = Vec::new();
        for x in m["variants"].as_array().into_iter().flatten() {
            let attributes = x["attributes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| {
                    Some(Attribute { id: num(&a["id"])? as i64, name: tr(&text(&a["name"])?) })
                })
                .collect();
            let allergens = text(&x["allergens"])
                .map(|s| s.split(", ").map(|a| tr(a.trim())).filter(|a| !a.is_empty()).collect())
                .unwrap_or_default();
            variants.push(Variant {
                id: text(&x["id"]).ok_or_else(|| ParseError::Format("variant.id".into()))?,
                name: text(&x["name"]).unwrap_or_default(),
                name_en: text(&x["name_en"]),
                composition: text(&x["composition"]).or_else(|| text(&x["ingredients"])),
                kcal: num(&x["kcal"]),
                proteins: num(&x["proteins"]),
                fat: num(&x["fat"]),
                fat_saturated: num(&x["fat_saturated"]),
                carbo: num(&x["carbo"]),
                sugar: num(&x["sugar"]),
                salt: num(&x["salt"]),
                allergens,
                attributes,
                active: flag(&x["active"]),
                preferred: flag(&x["preferred"]),
                reheat: flag(&x["reheat"]),
                photo_version: text(&x["photo_version"]),
                rating: num(&x["meal"]["average_rating"]),
                full_name: text(&x["meal"]["name"]),
                my_rating: None,
            });
        }
        meals.push(Meal {
            id: num(&m["id"]).ok_or_else(|| ParseError::Format("meal.id".into()))? as i64,
            name: tr(&raw_name),
            variants,
        });
    }
    Ok(Some(DayMenu { date, pid: pid.to_string(), meals, source: MenuSource::Live, fetched_at: None }))
}

/// Odpowiedź `change_meal`.
pub fn change_meal_ok(body: &str) -> Result<bool, ParseError> {
    let v: Value = serde_json::from_str(body)?;
    Ok(success(&v))
}

/// Odpowiedź symulacji `przenies_dzien?s=1` - logika jak w panelu.
pub fn move_simulation(body: &str) -> Result<MoveSimulation, ParseError> {
    let v: Value = serde_json::from_str(body)?;
    let ok = v.get("status").map(flag).unwrap_or(false);
    let mut delta = 0.0;
    let mut promo = String::new();
    let mut crm = false;
    let mut first = true;
    let orders: Vec<&Value> = match &v["orders"] {
        Value::Object(m) => m.values().collect(),
        Value::Array(a) => a.iter().collect(),
        _ => vec![],
    };
    for o in orders {
        let old = num(&o["old_price"]).unwrap_or(0.0);
        let new = num(&o["new_price"]).unwrap_or(0.0);
        delta += old - new;
        promo = text(&o["old_promo"]).unwrap_or_default();
        if first {
            crm = num(&o["old_discount_code_is_master"]) == Some(0.0);
            first = false;
        }
    }
    Ok(MoveSimulation {
        ok,
        info: text(&v["info"]),
        price_delta: (delta * 100.0).round() / 100.0,
        promo,
        crm_without_price_simulation: crm,
        raw: v,
    })
}
