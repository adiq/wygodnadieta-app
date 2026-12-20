use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};

/// Zamówienie z listy w panelu (`/api/account/orders`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Order {
    pub order_id: String,
    /// Identyfikator diety w panelu (np. `g18-123456`), do której należy zamówienie.
    pub designation_id: String,
    pub starts: NaiveDate,
    pub ends: NaiveDate,
    pub diet_name: String,
    pub value: String,
    pub status: String,
}

/// Jeden dzień dostawy. `pid` to numer zamówienia, do którego dzień należy.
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
    /// Serwerowa flaga „menu na ten dzień zostało wybrane” (`daysInfo.menuSelected`).
    pub server_flag: bool,
    /// Identyfikator zestawu (dnia w zamówieniu) - potrzebny przy przenoszeniu dnia.
    #[serde(default)]
    pub set_id: Option<String>,
    /// Termin wyboru menu podany przez panel (czas polski).
    #[serde(default)]
    pub closes_at: Option<NaiveDateTime>,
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

/// Okno, dla którego panel udostępnia menu (dni z odpowiedzi `/menu`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FlexOptions {
    /// Zapasowa reguła terminu (dni wstecz bez niedziel, godzina) - używana tylko
    /// wtedy, gdy panel nie podał terminu dla dnia.
    #[serde(default = "default_back")]
    pub back: u32,
    #[serde(default = "default_hour")]
    pub hour: u32,
    #[serde(default)]
    pub minute: u32,
    /// Pierwszy i ostatni dzień z opublikowanym menu.
    pub minimum_date: NaiveDate,
    pub maximum_date: NaiveDate,
    #[serde(default)]
    pub blocked_days: Vec<(NaiveDateTime, NaiveDateTime)>,
}

fn default_back() -> u32 {
    2
}

fn default_hour() -> u32 {
    16
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Attribute {
    pub id: i64,
    pub name: String,
    /// Adres ikony na CDN.
    #[serde(default)]
    pub icon: Option<String>,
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
    /// Pełna nazwa dania - `name` bywała ucięta w starym panelu.
    pub full_name: Option<String>,
    /// Adres zdjęcia na CDN.
    #[serde(default)]
    pub image: Option<String>,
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
    /// Prosto z panelu (`/menu`) - dzień jest w oknie wyboru.
    #[default]
    Live,
    /// Kopia zapisana lokalnie - panel nie zwraca już menu tego dnia albo brak sieci.
    Archive,
    /// Odtworzone ze strony „Twoje menu” - tylko dania z dostawy, bez pozostałych wariantów.
    Delivered,
}

/// Menu jednego dnia.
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

/// Wynik podglądu przeniesienia dnia (`sets/reschedule` z `preview: true`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MoveSimulation {
    pub ok: bool,
    /// Komunikat albo kod błędu z serwera.
    pub info: Option<String>,
    /// Różnica ceny: >0 = taniej, <0 = drożej.
    pub price_delta: f64,
    pub promo: String,
    /// Zostawione dla zgodności z interfejsem - nowy panel zawsze liczy cenę.
    pub crm_without_price_simulation: bool,
    pub raw: serde_json::Value,
}

/// Miejsce na ocenę dania z dostawy (`ratings/day/{data}`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RatingSlot {
    /// Identyfikator dania - ten sam co `Variant::id`.
    pub menu_name_id: String,
    pub product_id: String,
    pub designation_id: String,
    /// Pole starego panelu, nieużywane.
    #[serde(default)]
    pub modified: String,
    /// Identyfikator pozycji dostawy - to on idzie w zapisie oceny.
    #[serde(default)]
    pub item_id: String,
    /// 0 = brak oceny, 1-5 = liczba gwiazdek.
    pub rating: u8,
    pub comment: String,
    /// Czy panel nadal pozwala ocenić to danie.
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
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub attributes: Vec<Attribute>,
}

/// Dania z dostawy jednego dnia (`ratings/day/{data}`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MyMenuDay {
    pub date: NaiveDate,
    pub diet: String,
    pub meals: Vec<MyMeal>,
}

/// Komunikat z panelu (`/api/account/notices`), np. o zmianie dnia dostawy przed świętami.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Notice {
    pub id: String,
    pub title: String,
    /// Treść jako zwykły tekst (akapity rozdzielone pustą linią) - HTML z panelu nie trafia do okna.
    pub text: String,
    pub published_at: Option<DateTime<Utc>>,
    /// Komunikat został już zamknięty w panelu na stronie.
    pub dismissed: bool,
}
