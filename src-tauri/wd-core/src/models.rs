use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};

/// Zamówienie z listy w panelu.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Order {
    pub order_id: String,
    pub designation_id: String,
    pub starts: NaiveDate,
    pub ends: NaiveDate,
    pub diet_name: String,
    pub value: String,
    pub status: String,
}

/// Jeden dzień dostawy (wiersz `input.day_{pid}_{data}` w panelu).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeliveryDay {
    pub date: NaiveDate,
    pub weekday: String,
    pub pid: String,
    pub order_id: String,
    pub product_id: String,
    pub diet: String,
    pub delivery_hour: String,
    pub flex_preference: String,
    /// Dieta z wyborem menu.
    pub flex: bool,
    /// Serwerowa flaga „menu na ten dzień było zmieniane” (`data-flex-changed-date`).
    pub server_flag: bool,
}

/// Wynik parsowania strony zamówień.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OrdersPage {
    pub designation_id: Option<String>,
    /// Najwcześniejszy dzień, który można jeszcze modyfikować (`minimum_date_str`).
    pub minimum_date: Option<NaiveDate>,
    pub orders: Vec<Order>,
    pub days: Vec<DeliveryDay>,
    /// pid → lista dni zamówienia (`period-inp_{pid}`).
    pub periods: Vec<(String, Vec<NaiveDate>)>,
}

/// `/flexmenu/options`
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FlexOptions {
    /// Ile dni (bez niedziel) przed dostawą mija termin wyboru.
    pub back: u32,
    pub hour: u32,
    pub minute: u32,
    pub minimum_date: NaiveDate,
    pub maximum_date: NaiveDate,
    /// (klucz, wartość) z `blocked_days` - semantyka jak w `flex-menu.js`.
    pub blocked_days: Vec<(NaiveDateTime, NaiveDateTime)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Attribute {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Variant {
    pub id: String,
    pub name: String,
    pub name_en: Option<String>,
    pub composition: Option<String>,
    pub kcal: Option<f64>,
    pub proteins: Option<f64>,
    pub fat: Option<f64>,
    pub fat_saturated: Option<f64>,
    pub carbo: Option<f64>,
    pub sugar: Option<f64>,
    pub salt: Option<f64>,
    pub allergens: Vec<String>,
    pub attributes: Vec<Attribute>,
    pub active: bool,
    pub preferred: bool,
    pub reheat: bool,
    pub photo_version: Option<String>,
    pub rating: Option<f64>,
    /// Pełna nazwa dania (`meal.name`) - `name` bywa ucięta.
    pub full_name: Option<String>,
    /// Ocena użytkownika ze strony „Twoje menu” (tylko dania, które były w dostawie).
    #[serde(default)]
    pub my_rating: Option<RatingSlot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Meal {
    pub id: i64,
    pub name: String,
    pub variants: Vec<Variant>,
}

impl Meal {
    pub fn selected(&self) -> Option<&Variant> {
        self.variants.iter().find(|v| v.active)
    }
}

/// Skąd pochodzi menu pokazywane w aplikacji.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MenuSource {
    /// Prosto z panelu (`/pl/flexmenu/menu`) - dzień jest w oknie wyboru.
    #[default]
    Live,
    /// Kopia zapisana lokalnie - panel nie zwraca już menu tego dnia albo brak sieci.
    Archive,
    /// Odtworzone ze strony „Twoje menu” - tylko dania z dostawy, bez pozostałych wariantów.
    Delivered,
}

/// Menu jednego dnia (`/pl/flexmenu/menu`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DayMenu {
    pub date: NaiveDate,
    pub pid: String,
    pub meals: Vec<Meal>,
    #[serde(default)]
    pub source: MenuSource,
    /// Kiedy pobrano z panelu.
    #[serde(default)]
    pub fetched_at: Option<DateTime<Utc>>,
}

impl DayMenu {
    pub fn chosen_count(&self) -> usize {
        self.meals.iter().filter(|m| m.selected().is_some()).count()
    }
}

/// Wynik symulacji przeniesienia dnia (`przenies_dzien?s=1`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MoveSimulation {
    pub ok: bool,
    /// Kod błędu z serwera, np. `moveday_flex_day_exists`.
    pub info: Option<String>,
    /// Suma (stara − nowa cena) po wszystkich zamówieniach: >0 = taniej, <0 = drożej.
    pub price_delta: f64,
    pub promo: String,
    /// `old_discount_code_is_master == 0` → zamówienie z CRM, serwer nie symuluje ceny.
    pub crm_without_price_simulation: bool,
    pub raw: serde_json::Value,
}

/// Miejsce na ocenę dania (`div.rating` na stronie „Twoje menu”).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RatingSlot {
    /// Identyfikator dania - ten sam co `Variant::id`.
    pub menu_name_id: String,
    pub product_id: String,
    pub designation_id: String,
    /// Znacznik czasu ze strony, odsyłany bez zmian przy zapisie oceny.
    pub modified: String,
    /// 0 = brak oceny, 1-5 = liczba gwiazdek.
    pub rating: u8,
    pub comment: String,
    /// Czy panel nadal pozwala ocenić to danie (jest na aktualnej stronie „Twoje menu”).
    #[serde(default)]
    pub editable: bool,
}

/// Posiłek ze strony „Twoje menu” - to, co faktycznie jest w dostawie.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MyMeal {
    /// Nazwa posiłku, np. „Śniadanie”.
    pub kind: String,
    pub name: String,
    pub kcal: Option<f64>,
    pub proteins: Option<f64>,
    pub fat: Option<f64>,
    pub fat_saturated: Option<f64>,
    pub carbo: Option<f64>,
    pub sugar: Option<f64>,
    pub salt: Option<f64>,
    pub allergens: Vec<String>,
    pub composition: Option<String>,
    /// Danie do podgrzania (gwiazdka przy nazwie).
    pub reheat: bool,
    pub rating: Option<RatingSlot>,
}

/// Jeden dzień ze strony „Twoje menu” (`GET /pl/konto/menu/{designation_id}`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MyMenuDay {
    pub date: NaiveDate,
    pub diet: String,
    pub meals: Vec<MyMeal>,
}
