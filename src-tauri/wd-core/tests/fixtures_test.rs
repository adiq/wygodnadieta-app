//! Testy parserów na zapisanych (zanonimizowanych) odpowiedziach API panelu.
use chrono::{NaiveDate, NaiveDateTime};
use wd_core::{cutoff, parse, MenuSource};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn now() -> NaiveDateTime {
    NaiveDateTime::parse_from_str("2026-12-20 12:00", "%Y-%m-%d %H:%M").unwrap()
}

#[test]
fn parses_orders_and_days() {
    let page = parse::orders_page(&fixture("diets.json"), &fixture("orders.json"), now()).unwrap();
    assert_eq!(page.designation_id.as_deref(), Some("g18-100001"));
    assert_eq!(page.orders.len(), 2);
    let active = page.orders.iter().find(|o| o.order_id == "800002").unwrap();
    assert_eq!(active.designation_id, "g18-100001");
    assert_eq!(active.starts, d("2026-12-04"));
    assert_eq!(active.ends, d("2027-01-04"));
    assert_eq!(active.diet_name, "Dieta z wyborem 2500 kcal");
    assert_eq!(active.status, "Aktywna");
    assert_eq!(active.value, "2 741,20 zł");

    let day = page.days.iter().find(|x| x.date == d("2026-12-23")).unwrap();
    assert_eq!(day.pid, "800002");
    assert_eq!(day.order_id, "800002");
    assert_eq!(day.weekday, "Środa");
    assert_eq!(day.diet, "Dieta z wyborem 2500 kcal");
    assert_eq!(day.flex_preference, "Po prostu pysznie");
    assert!(day.flex);
    assert!(!day.server_flag);
    assert!(day.set_id.as_deref().is_some_and(|s| s.parse::<u64>().is_ok()));
    assert_eq!(day.closes_at, NaiveDateTime::parse_from_str("2026-12-21 16:00", "%Y-%m-%d %H:%M").ok());

    // Pierwszy dzień, który da się jeszcze zmienić, i dni przypisane do zamówienia.
    assert_eq!(page.minimum_date, Some(d("2026-12-23")));
    let (pid, period) = page.periods.iter().find(|(p, _)| p == "800002").unwrap();
    assert_eq!(pid, "800002");
    assert!(period.contains(&d("2026-12-23")) && !period.contains(&d("2026-12-24")));
    assert!(page.days.windows(2).all(|w| w[0].date <= w[1].date));
}

#[test]
fn deadline_comes_from_the_panel() {
    let page = parse::orders_page(&fixture("diets.json"), &fixture("orders.json"), now()).unwrap();
    let opts = wd_core::FlexOptions { back: 2, hour: 16, minute: 0, minimum_date: d("2026-12-20"), maximum_date: d("2026-12-31"), blocked_days: vec![] };
    // 28.12: reguła "2 dni robocze wstecz, 16:00" dałaby sobotę 26.12 16:00, panel podaje środę 23.12 15:00.
    let day = page.days.iter().find(|x| x.date == d("2026-12-28")).unwrap();
    let deadline = cutoff::day_deadline(day, &opts).with_timezone(&chrono_tz::Europe::Warsaw);
    assert_eq!(deadline.format("%Y-%m-%d %H:%M").to_string(), "2026-12-23 15:00");
}

#[test]
fn parses_menu() {
    let doc = parse::menu(&fixture("menu.json")).unwrap();
    assert_eq!(doc.window(), Some((d("2026-12-20"), d("2026-12-26"))));

    // Dzień z otwartym wyborem: wszystkie warianty, jeden posiłek wybrany przez użytkownika.
    let menu = doc.day_menu(d("2026-12-23"), "800002").unwrap();
    assert_eq!(menu.source, MenuSource::Live);
    assert_eq!(menu.pid, "800002");
    assert_eq!(menu.meals.iter().map(|m| (m.id, m.name.as_str(), m.variants.len())).collect::<Vec<_>>(), vec![
        (1, "Śniadanie", 5),
        (3, "Drugie Śniadanie", 5),
        (4, "Obiad", 5),
        (5, "Podwieczorek", 5),
        (6, "Kolacja", 5),
        (8, "Przekąska", 3),
    ]);
    assert_eq!(menu.chosen_count(), 1);
    let breakfast = &menu.meals[0];
    assert_eq!(breakfast.selected().map(|v| v.id.as_str()), Some("372808"));
    assert_eq!(breakfast.variants.iter().filter(|v| v.preferred).count(), 1);
    // Pozostałe posiłki: nic nie wybrano, ale wiadomo, co przyjedzie domyślnie.
    for meal in &menu.meals[1..] {
        assert!(meal.selected().is_none());
        assert_eq!(meal.variants.iter().filter(|v| v.preferred).count(), 1);
    }
    let v = &breakfast.variants[0];
    assert!(v.name.starts_with("Pasztet z kurczaka"));
    assert_eq!(v.kcal, Some(540.0));
    assert!(v.proteins.is_some() && v.fat.is_some() && v.carbo.is_some() && v.salt.is_some());
    assert!(v.composition.as_deref().is_some_and(|c| !c.is_empty()));
    assert!(!v.allergens.is_empty() && v.allergens.iter().all(|a| !a.contains(',')));
    assert!(v.image.as_deref().is_some_and(|u| u.starts_with("https://cdn.wygodnadieta.pl/")));
    assert_eq!(doc.selection(d("2026-12-23"), 1), Some((true, Some("372808".to_string()))));
    assert_eq!(doc.selection(d("2026-12-23"), 4).map(|s| s.0), Some(false));

    // Dzień po terminie: po jednym daniu na posiłek i to ono jest "wybrane".
    let locked = doc.day_menu(d("2026-12-22"), "800002").unwrap();
    assert_eq!(locked.chosen_count(), 6);
    assert!(locked.meals.iter().all(|m| m.variants.len() == 1));
    assert!(doc.info(d("2026-12-22")).unwrap().locked);
    assert!(!doc.info(d("2026-12-23")).unwrap().locked);

    // Menu jeszcze nieopublikowane i dzień spoza odpowiedzi.
    assert!(doc.day_menu(d("2027-01-01"), "800002").is_none());
    assert!(!doc.info(d("2027-01-01")).unwrap().available);
    assert!(doc.day_menu(d("2026-12-24"), "800002").is_none());

    // Adresy zdjęć i ikon tylko z CDN.
    let images = doc.images();
    assert!(images.iter().any(|(k, _)| k == "p372808"));
    assert!(images.iter().any(|(k, _)| k.starts_with('a')));
    assert!(images.iter().all(|(_, u)| u.starts_with("https://cdn.wygodnadieta.pl/")));
}

#[test]
fn every_fixture_image_passes_the_guard() {
    use wd_core::guard::{check, Method};
    let doc = parse::menu(&fixture("menu.json")).unwrap();
    for (_, address) in doc.images() {
        let url = url::Url::parse(&address).unwrap();
        assert_eq!(check(Method::Get, &url, ""), Ok(()), "{address}");
    }
}

#[test]
fn parses_delivered_day_with_ratings() {
    let (day, images) = parse::rate_day(&fixture("rate_day.json"), "g18-100001", "Dieta z wyborem 2500 kcal").unwrap();
    assert_eq!(day.date, d("2026-12-19"));
    assert_eq!(day.diet, "Dieta z wyborem 2500 kcal");
    assert_eq!(day.meals.iter().map(|m| m.kind.as_str()).collect::<Vec<_>>(), vec!["Śniadanie", "Drugie Śniadanie", "Obiad", "Podwieczorek", "Kolacja", "Przekąska"]);
    let first = day.meals[0].rating.as_ref().unwrap();
    assert_eq!((first.rating, first.comment.as_str(), first.editable), (4, "Bardzo dobre", true));
    assert_eq!(first.designation_id, "g18-100001");
    assert!(first.item_id.chars().all(|c| c.is_ascii_digit()) && !first.item_id.is_empty());
    assert!(!first.menu_name_id.is_empty());
    let second = day.meals[1].rating.as_ref().unwrap();
    assert_eq!((second.rating, second.editable), (0, true));
    assert!(!day.meals[5].rating.as_ref().unwrap().editable);
    assert!(day.meals.iter().all(|m| m.kcal.is_some() && !m.name.is_empty()));
    assert_eq!(images.iter().filter(|(k, _)| k.starts_with('p')).count(), 6);
}

#[test]
fn parses_pending_ratings_and_open_days() {
    let pending = parse::pending_ratings(&fixture("pending.json")).unwrap();
    assert_eq!(pending, vec![d("2026-12-20"), d("2026-12-19"), d("2026-12-18"), d("2026-12-17")]);
    let open = parse::open_days(&fixture("days.json")).unwrap();
    assert!(!open.contains(&d("2026-12-22")));
    assert!(open.contains(&d("2026-12-24")));
}

#[test]
fn rejects_unexpected_shapes() {
    assert!(parse::orders_page("{}", "[]", now()).is_err());
    assert!(parse::menu("<html>").is_err());
    assert!(parse::menu("{}").is_err());
    assert!(parse::rate_day("{}", "g", "d").is_err());
    assert!(parse::open_days("[]").is_err());
    assert!(parse::move_preview("[]").is_err());
}
