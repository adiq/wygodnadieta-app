//! Parsery odpowiedzi JSON z API panelu (`/api/account/...`).
//!
//! Wszystkie funkcje są czyste - dostają treść odpowiedzi i zwracają modele
//! aplikacji, więc da się je testować na zapisanych odpowiedziach.

use crate::models::*;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Weekday};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("nieoczekiwana odpowiedź serwera: {0}")]
    Json(#[from] serde_json::Error),
    #[error("nieoczekiwana odpowiedź serwera: {0}")]
    Shape(String),
}

type Res<T> = Result<T, ParseError>;

fn date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

/// Czas polski w formacie `RRRR-MM-DD GG:MM` (tak panel podaje terminy).
pub fn local_time(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim().replace('T', " ");
    NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M")
        .or_else(|_| NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M:%S"))
        .ok()
}

fn weekday_pl(d: NaiveDate) -> &'static str {
    match d.weekday() {
        Weekday::Mon => "Poniedziałek",
        Weekday::Tue => "Wtorek",
        Weekday::Wed => "Środa",
        Weekday::Thu => "Czwartek",
        Weekday::Fri => "Piątek",
        Weekday::Sat => "Sobota",
        Weekday::Sun => "Niedziela",
    }
}

/// Liczba zapisana jako liczba albo tekst (`"26,5 g"`, `"12.50"`, `540`).
fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let t: String = s.trim().chars().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-')).collect();
            t.replace(',', ".").parse().ok()
        }
        _ => None,
    }
}

/// Identyfikator zapisany jako tekst albo liczba.
fn id(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

fn money(v: f64) -> String {
    let cents = (v * 100.0).round() as i64;
    let whole = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    format!("{grouped},{:02} zł", cents % 100)
}

// ---------- błędy API ----------

/// Błąd w formacie `{"error":{"code":"…","message":"…"}}`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

pub fn api_error(body: &str) -> ApiError {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    match &v["error"] {
        Value::String(s) => ApiError { code: String::new(), message: s.clone() },
        e => ApiError { code: text(&e["code"]), message: text(&e["message"]) },
    }
}

// ---------- zamówienia i dni ----------

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct DietRaw {
    id: String,
    name: String,
    kcal_label: String,
    catalog_diet_id: Value,
    with_menu_choice: bool,
    diet_days: Vec<String>,
    days_info: HashMap<String, Value>,
    day_orders: HashMap<String, Vec<Value>>,
    day_order_kcal: HashMap<String, HashMap<String, Value>>,
    day_diet_ids: HashMap<String, HashMap<String, Value>>,
    day_set_ids: HashMap<String, HashMap<String, Vec<Value>>>,
    day_closes_at: HashMap<String, String>,
    set_closes_at: HashMap<String, String>,
    orders: Vec<DietOrderRaw>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct DietOrderRaw {
    id: Value,
    from: String,
    to: String,
    status_code: String,
    flex_preference: Value,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct OrderRaw {
    id: Value,
    status_label: String,
    status: String,
    menu_type: String,
    kcal_label: String,
    start_date: String,
    end_date: String,
    value: Value,
    diet_id: String,
}

/// Składa listę zamówień i dni dostawy z `/api/account/diets` i `/api/account/orders`.
/// `now` to bieżący czas polski - od niego zależy, które dni da się jeszcze zmienić.
pub fn orders_page(diets_body: &str, orders_body: &str, now: NaiveDateTime) -> Res<OrdersPage> {
    let diets: Vec<DietRaw> = serde_json::from_str(diets_body)?;
    let list: Vec<OrderRaw> = serde_json::from_str(orders_body)?;

    let mut orders: Vec<Order> = Vec::new();
    for o in &list {
        let (Some(order_id), Some(starts), Some(ends)) = (id(&o.id), date(&o.start_date), date(&o.end_date)) else { continue };
        orders.push(Order {
            order_id,
            designation_id: o.diet_id.clone(),
            starts,
            ends,
            diet_name: format!("{} {}", o.menu_type.trim(), o.kcal_label.trim()).trim().to_string(),
            value: num(&o.value).map(money).unwrap_or_default(),
            status: if o.status_label.is_empty() { o.status.clone() } else { o.status_label.clone() },
        });
    }

    let mut days: Vec<DeliveryDay> = Vec::new();
    for diet in &diets {
        // Zamówienia znane tylko z diety (lista zamówień bywa stronicowana).
        for o in &diet.orders {
            let (Some(order_id), Some(starts), Some(ends)) = (id(&o.id), date(&o.from), date(&o.to)) else { continue };
            match orders.iter_mut().find(|x| x.order_id == order_id) {
                Some(x) if x.designation_id.is_empty() => x.designation_id = diet.id.clone(),
                Some(_) => {}
                None => orders.push(Order {
                    order_id,
                    designation_id: diet.id.clone(),
                    starts,
                    ends,
                    diet_name: format!("{} {}", diet.name.trim(), diet.kcal_label.trim()).trim().to_string(),
                    value: String::new(),
                    status: o.status_code.clone(),
                }),
            }
        }
        for iso in &diet.diet_days {
            let Some(day) = date(iso) else { continue };
            let mut order_ids: Vec<String> = diet.day_orders.get(iso).map(|v| v.iter().filter_map(id).collect()).unwrap_or_default();
            if order_ids.is_empty() {
                order_ids = diet
                    .orders
                    .iter()
                    .filter(|o| date(&o.from).is_some_and(|f| f <= day) && date(&o.to).is_some_and(|t| t >= day))
                    .filter_map(|o| id(&o.id))
                    .take(1)
                    .collect();
            }
            for oid in order_ids {
                let set_id = diet.day_set_ids.get(iso).and_then(|m| m.get(&oid)).and_then(|v| v.first()).and_then(id);
                let closes_at = set_id
                    .as_ref()
                    .and_then(|s| diet.set_closes_at.get(s))
                    .or_else(|| diet.day_closes_at.get(iso))
                    .and_then(|s| local_time(s));
                let kcal = diet.day_order_kcal.get(iso).and_then(|m| m.get(&oid)).and_then(num);
                let diet_label = match kcal {
                    Some(k) => format!("{} {} kcal", diet.name.trim(), k.round() as i64),
                    None => format!("{} {}", diet.name.trim(), diet.kcal_label.trim()).trim().to_string(),
                };
                days.push(DeliveryDay {
                    date: day,
                    weekday: weekday_pl(day).to_string(),
                    pid: oid.clone(),
                    order_id: oid.clone(),
                    product_id: diet
                        .day_diet_ids
                        .get(iso)
                        .and_then(|m| m.get(&oid))
                        .and_then(id)
                        .or_else(|| id(&diet.catalog_diet_id))
                        .unwrap_or_default(),
                    diet: diet_label,
                    delivery_hour: String::new(),
                    flex_preference: diet.orders.iter().find(|o| id(&o.id).as_deref() == Some(&oid)).map(|o| text(&o.flex_preference)).unwrap_or_default(),
                    flex: diet.with_menu_choice,
                    server_flag: diet.days_info.get(iso).is_some_and(|i| i["menuSelected"] == Value::Bool(true)),
                    set_id,
                    closes_at,
                });
            }
        }
    }
    days.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.pid.cmp(&b.pid)));
    orders.sort_by(|a, b| b.starts.cmp(&a.starts));

    let mut periods: BTreeMap<String, Vec<NaiveDate>> = BTreeMap::new();
    for d in &days {
        periods.entry(d.pid.clone()).or_default().push(d.date);
    }
    Ok(OrdersPage {
        designation_id: diets.first().map(|d| d.id.clone()).filter(|s| !s.is_empty()),
        minimum_date: days.iter().filter(|d| d.closes_at.is_some_and(|c| c > now)).map(|d| d.date).min(),
        orders,
        days,
        periods: periods.into_iter().collect(),
    })
}

// ---------- menu ----------

#[derive(Deserialize, Default, Clone)]
#[serde(default, rename_all = "camelCase")]
struct DishRaw {
    id: Value,
    title: String,
    kcal: Value,
    image_src: String,
    rating: Value,
    ingredients: String,
    nutrition: HashMap<String, Value>,
    allergens: String,
    attributes: Vec<AttrRaw>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default, rename_all = "camelCase")]
struct AttrRaw {
    id: Value,
    name: String,
    icon_url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MealRaw {
    id: Value,
    label: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct MenuDayRaw {
    iso: String,
    has_order: bool,
    available: bool,
    selection: HashMap<String, Value>,
    options: HashMap<String, Vec<Value>>,
    chosen_meals: Vec<Value>,
    locked: bool,
    selection_closes_at: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct MenuRaw {
    meals: Vec<MealRaw>,
    dishes: Vec<DishRaw>,
    days: Vec<MenuDayRaw>,
}

fn nutrient(d: &DishRaw, name: &str) -> Option<f64> {
    d.nutrition.iter().find(|(k, _)| k.trim().eq_ignore_ascii_case(name)).and_then(|(_, v)| num(v))
}

fn attributes(d: &DishRaw) -> Vec<Attribute> {
    d.attributes
        .iter()
        .filter_map(|a| {
            Some(Attribute { id: id(&a.id)?.parse().ok()?, name: a.name.trim().to_string(), icon: Some(a.icon_url.clone()).filter(|u| !u.is_empty()) })
        })
        .collect()
}

fn allergens(s: &str) -> Vec<String> {
    s.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect()
}

fn variant(d: &DishRaw, active: bool, preferred: bool) -> Variant {
    let title = d.title.trim();
    Variant {
        id: id(&d.id).unwrap_or_default(),
        name: title.to_string(),
        name_en: None,
        composition: Some(d.ingredients.trim().to_string()).filter(|s| !s.is_empty()),
        kcal: num(&d.kcal),
        proteins: nutrient(d, "Białko"),
        fat: nutrient(d, "Tłuszcze"),
        fat_saturated: nutrient(d, "w tym kwasy nasycone"),
        carbo: nutrient(d, "Węglowodany"),
        sugar: nutrient(d, "w tym cukry"),
        salt: nutrient(d, "Sól"),
        allergens: allergens(&d.allergens),
        attributes: attributes(d),
        active,
        preferred,
        reheat: title.ends_with('*'),
        photo_version: None,
        rating: num(&d.rating).filter(|r| *r > 0.0),
        full_name: None,
        image: Some(d.image_src.clone()).filter(|u| !u.is_empty()),
        my_rating: None,
    }
}

/// Odpowiedź `/api/account/diets/{id}/menu`: menu wszystkich dni, które panel teraz udostępnia.
pub struct MenuDoc {
    raw: MenuRaw,
}

/// Stan dnia w menu z panelu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuDayInfo {
    /// Menu dnia jest opublikowane.
    pub available: bool,
    /// Termin wyboru minął.
    pub locked: bool,
    pub closes_at: Option<NaiveDateTime>,
}

pub fn menu(body: &str) -> Res<MenuDoc> {
    let raw: MenuRaw = serde_json::from_str(body)?;
    if raw.days.is_empty() && raw.meals.is_empty() {
        let v: Value = serde_json::from_str(body)?;
        if v.get("days").is_none() {
            return Err(ParseError::Shape("brak listy dni w menu".into()));
        }
    }
    Ok(MenuDoc { raw })
}

impl MenuDoc {
    fn day(&self, day: NaiveDate) -> Option<&MenuDayRaw> {
        self.raw.days.iter().find(|d| date(&d.iso) == Some(day))
    }

    pub fn info(&self, day: NaiveDate) -> Option<MenuDayInfo> {
        let d = self.day(day)?;
        Some(MenuDayInfo {
            available: d.available && d.has_order && !d.options.is_empty(),
            locked: d.locked,
            closes_at: d.selection_closes_at.as_deref().and_then(local_time),
        })
    }

    /// Pierwszy i ostatni dzień z opublikowanym menu.
    pub fn window(&self) -> Option<(NaiveDate, NaiveDate)> {
        let mut dates = self.raw.days.iter().filter(|d| d.available && d.has_order && !d.options.is_empty()).filter_map(|d| date(&d.iso));
        let first = dates.next()?;
        Some(dates.fold((first, first), |(lo, hi), d| (lo.min(d), hi.max(d))))
    }

    /// Menu dnia: wszystkie warianty każdego posiłku. `None`, gdy panel nie ma menu na ten dzień.
    ///
    /// `active` = danie wybrane przez użytkownika (albo, po terminie, to, które będzie w dostawie);
    /// `preferred` = danie, które przyjedzie, jeśli niczego się nie wybierze.
    pub fn day_menu(&self, day: NaiveDate, pid: &str) -> Option<DayMenu> {
        let d = self.day(day)?;
        if !d.available || !d.has_order || d.options.is_empty() {
            return None;
        }
        let chosen: Vec<String> = d.chosen_meals.iter().filter_map(id).collect();
        let mut meals = Vec::new();
        for m in &self.raw.meals {
            let Some(mid) = id(&m.id) else { continue };
            let Some(options) = d.options.get(&mid) else { continue };
            let selected = d.selection.get(&mid).and_then(id);
            let by_user = d.locked || chosen.contains(&mid);
            let variants: Vec<Variant> = options
                .iter()
                .filter_map(id)
                .filter_map(|dish_id| self.raw.dishes.iter().find(|x| id(&x.id).as_deref() == Some(&dish_id)))
                .map(|dish| {
                    let is_selected = selected.is_some() && id(&dish.id) == selected;
                    variant(dish, is_selected && by_user, is_selected)
                })
                .collect();
            if variants.is_empty() {
                continue;
            }
            meals.push(Meal { id: mid.parse().unwrap_or(100 + meals.len() as i64), name: m.label.trim().to_string(), variants });
        }
        if meals.is_empty() {
            return None;
        }
        Some(DayMenu { date: day, pid: pid.to_string(), meals, source: MenuSource::Live, fetched_at: None })
    }

    /// Czy posiłek ma zapisany wybór użytkownika i jakie danie jest teraz ustawione.
    pub fn selection(&self, day: NaiveDate, meal_id: i64) -> Option<(bool, Option<String>)> {
        let d = self.day(day)?;
        let mid = meal_id.to_string();
        Some((d.chosen_meals.iter().filter_map(id).any(|m| m == mid), d.selection.get(&mid).and_then(id)))
    }

    /// Adresy zdjęć dań i ikon atrybutów: (`p{id}` / `a{id}`, URL).
    pub fn images(&self) -> Vec<(String, String)> {
        dish_images(self.raw.dishes.iter())
    }
}

fn dish_images<'a>(dishes: impl Iterator<Item = &'a DishRaw>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for d in dishes {
        if let (Some(i), false) = (id(&d.id), d.image_src.is_empty()) {
            out.push((format!("p{i}"), d.image_src.clone()));
        }
        for a in &d.attributes {
            if let (Some(i), false) = (id(&a.id), a.icon_url.is_empty()) {
                out.push((format!("a{i}"), a.icon_url.clone()));
            }
        }
    }
    out
}

// ---------- dania z dostawy i oceny ----------

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RateItemRaw {
    item_id: Value,
    label: String,
    dish: DishRaw,
    stars: Value,
    note: Value,
    ratable: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RateDayRaw {
    iso: String,
    items: Vec<RateItemRaw>,
}

/// Dzień z `/api/account/diets/{id}/ratings/day/{data}`: dania z dostawy i ich oceny.
/// Zwraca też adresy zdjęć (jak [`MenuDoc::images`]).
pub fn rate_day(body: &str, diet_id: &str, diet_label: &str) -> Res<(MyMenuDay, Vec<(String, String)>)> {
    let raw: RateDayRaw = serde_json::from_str(body)?;
    let day = date(&raw.iso).ok_or_else(|| ParseError::Shape("brak daty w odpowiedzi z ocenami".into()))?;
    let images = dish_images(raw.items.iter().map(|i| &i.dish));
    let meals = raw
        .items
        .iter()
        .map(|i| {
            let v = variant(&i.dish, true, false);
            MyMeal {
                kind: i.label.trim().to_string(),
                name: v.name,
                kcal: v.kcal,
                proteins: v.proteins,
                fat: v.fat,
                fat_saturated: v.fat_saturated,
                carbo: v.carbo,
                sugar: v.sugar,
                salt: v.salt,
                allergens: v.allergens,
                composition: v.composition,
                reheat: v.reheat,
                rating: Some(RatingSlot {
                    menu_name_id: v.id,
                    product_id: String::new(),
                    designation_id: diet_id.to_string(),
                    modified: String::new(),
                    item_id: id(&i.item_id).unwrap_or_default(),
                    rating: num(&i.stars).map(|s| s.clamp(0.0, 5.0) as u8).unwrap_or(0),
                    comment: text(&i.note),
                    editable: i.ratable,
                }),
                image: v.image,
                attributes: v.attributes,
            }
        })
        .collect();
    Ok((MyMenuDay { date: day, diet: diet_label.to_string(), meals }, images))
}

/// Dni, które można teraz ocenić (`ratings/pending`).
pub fn pending_ratings(body: &str) -> Res<Vec<NaiveDate>> {
    let v: Vec<Value> = serde_json::from_str(body)?;
    Ok(v.iter().filter_map(|x| x["iso"].as_str().and_then(date)).collect())
}

// ---------- przenoszenie dnia ----------

/// Dni, na które panel pozwala przenieść dostawę (`/days`, pole `open`).
pub fn open_days(body: &str) -> Res<Vec<NaiveDate>> {
    let v: Value = serde_json::from_str(body)?;
    let days = v["days"].as_array().ok_or_else(|| ParseError::Shape("brak listy dni".into()))?;
    Ok(days.iter().filter(|d| d["open"] == Value::Bool(true)).filter_map(|d| d["date"].as_str().and_then(date)).collect())
}

/// Podgląd przeniesienia (`sets/reschedule` z `preview: true`).
pub fn move_preview(body: &str) -> Res<MoveSimulation> {
    let raw: Value = serde_json::from_str(body)?;
    if !raw.is_object() {
        return Err(ParseError::Shape("podgląd przeniesienia nie jest obiektem".into()));
    }
    let difference = num(&raw["difference"]).unwrap_or(0.0);
    let to_pay = num(&raw["toPay"]).unwrap_or(0.0);
    let requires_payment = raw["requiresPayment"] == Value::Bool(true) || to_pay > 0.0;
    Ok(MoveSimulation {
        ok: !requires_payment,
        info: requires_payment.then(|| "Przeniesienie na ten dzień wymaga dopłaty - zrób to w panelu na stronie.".to_string()),
        price_delta: -difference,
        promo: String::new(),
        crm_without_price_simulation: false,
        raw,
    })
}

// ---------- komunikaty ----------

fn entity(name: &str) -> Option<char> {
    if let Some(code) = name.strip_prefix('#') {
        let n = match code.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => code.parse().ok()?,
        };
        return char::from_u32(n);
    }
    Some(match name {
        "nbsp" => ' ',
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "ndash" | "mdash" => '-',
        "hellip" => '…',
        "bdquo" => '„',
        "rdquo" => '”',
        "ldquo" => '“',
        "oacute" => 'ó',
        "Oacute" => 'Ó',
        _ => return None,
    })
}

/// HTML komunikatu → zwykły tekst. Znaczniki są usuwane (nic z panelu nie jest
/// wykonywane ani renderowane jako HTML); akapity, `<br>` i `<hr>` dają nowe linie.
pub fn plain_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            let Some(end) = rest.find('>') else { break };
            let tag = rest[1..end].trim().trim_start_matches('/').to_lowercase();
            let name: String = tag.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            match name.as_str() {
                "br" => out.push('\n'),
                "p" | "div" | "hr" | "li" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "tr" => out.push_str("\n\n"),
                _ => {}
            }
            // Zawartość skryptów i stylów pomijamy w całości.
            if matches!(name.as_str(), "script" | "style") && !rest[1..end].trim_start().starts_with('/') {
                let close = format!("</{name}");
                rest = match rest[end..].to_lowercase().find(&close) {
                    Some(i) => &rest[end + i..],
                    None => "",
                };
                continue;
            }
            rest = &rest[end + 1..];
        } else if c == '&' {
            match rest[1..].find(';').filter(|i| *i <= 10).and_then(|i| entity(&rest[1..1 + i]).map(|ch| (i, ch))) {
                Some((i, ch)) => {
                    out.push(ch);
                    rest = &rest[i + 2..];
                }
                None => {
                    out.push('&');
                    rest = &rest[1..];
                }
            }
        } else {
            out.push(if c == '\r' { '\n' } else { c });
            rest = &rest[c.len_utf8()..];
        }
    }
    // Porządki: spacje na brzegach linii, najwyżej jedna pusta linia z rzędu.
    let mut lines: Vec<String> = Vec::new();
    for line in out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")) {
        if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    lines.join("\n").trim().to_string()
}

/// Komunikaty z `/api/account/notices` albo `/api/account/notices/history`.
pub fn notices(body: &str) -> Res<Vec<Notice>> {
    let v: Value = serde_json::from_str(body)?;
    let list = v["notices"].as_array().ok_or_else(|| ParseError::Shape("brak listy komunikatów".into()))?;
    Ok(list
        .iter()
        .filter_map(|n| {
            Some(Notice {
                id: id(&n["id"])?,
                title: plain_text(n["title"].as_str().unwrap_or("")),
                text: plain_text(n["html"].as_str().unwrap_or("")),
                published_at: n["publishedAt"].as_str().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map(|t| t.with_timezone(&chrono::Utc)),
                dismissed: n["dismissedAt"].as_str().is_some_and(|s| !s.is_empty()),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_money() {
        assert_eq!(num(&Value::String("26,5 g".into())), Some(26.5));
        assert_eq!(num(&Value::String("2,10 g".into())), Some(2.1));
        assert_eq!(num(&serde_json::json!(540)), Some(540.0));
        assert_eq!(num(&Value::String("".into())), None);
        assert_eq!(money(2741.2), "2 741,20 zł");
        assert_eq!(money(99.0), "99,00 zł");
    }

    #[test]
    fn api_errors() {
        let e = api_error(r#"{"error":{"code":"invalid_credentials","message":"Nieprawidłowy e-mail lub hasło."}}"#);
        assert_eq!(e.code, "invalid_credentials");
        assert_eq!(e.message, "Nieprawidłowy e-mail lub hasło.");
        assert_eq!(api_error("<html>"), ApiError::default());
    }

    #[test]
    fn preview_with_surcharge_is_not_ok() {
        assert!(move_preview(r#"{"difference":"0.00","toPay":"0.00","requiresPayment":false}"#).unwrap().ok);
        let paid = move_preview(r#"{"difference":"12.50","toPay":"12.50","requiresPayment":true,"valueTo":"100.00"}"#).unwrap();
        assert!(!paid.ok);
        assert_eq!(paid.price_delta, -12.5);
    }

    #[test]
    fn notice_html_becomes_plain_text() {
        let html = "<p>Dostawa odbędzie się <strong>w czwartek&nbsp;31.12.2026 r.</strong></p>\n<hr>\n<p><br><strong>Uwaga:</strong> termin &amp; godzina<script>alert(1)</script></p><img src=x onerror=alert(2)>";
        assert_eq!(plain_text(html), "Dostawa odbędzie się w czwartek 31.12.2026 r.\n\nUwaga: termin & godzina");
        assert_eq!(plain_text("a &lt;b&gt; c & d &#243; &nieznane; <a href=\"https://x\">link</a>"), "a <b> c & d ó &nieznane; link");
        assert_eq!(plain_text("niedomknięty <znacznik"), "niedomknięty");
    }

    #[test]
    fn parses_notices() {
        let body = r#"{"notices":[{"id":"14","title":"2 stycznia","html":"<p>Dostawa <strong>w czwartek</strong></p>","publishedAt":"2026-12-16T17:33:47+01:00","dismissedAt":"2026-12-20T15:16:55+01:00"},{"id":15,"title":"Nowy","html":"<p>Treść</p>","publishedAt":"2026-12-20T10:00:00+01:00"}],"total":2,"hasMore":false}"#;
        let list = notices(body).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].id.as_str(), list[0].title.as_str(), list[0].text.as_str(), list[0].dismissed), ("14", "2 stycznia", "Dostawa w czwartek", true));
        assert_eq!(list[0].published_at.unwrap().to_rfc3339(), "2026-12-16T16:33:47+00:00");
        assert_eq!((list[1].id.as_str(), list[1].dismissed), ("15", false));
        assert_eq!(notices(r#"{"notices":[]}"#).unwrap(), vec![]);
        assert!(notices("[]").is_err());
    }
}
