use chrono::NaiveDate;
use wd_core::{client::verify_move, parse};

fn fx(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

#[test]
fn parses_orders_page() {
    let p = parse::orders_page(&fx("zamowienia.html")).unwrap();
    assert_eq!(p.designation_id.as_deref(), Some("122128"));
    assert_eq!(p.minimum_date, Some(d("2026-12-03")));
    assert_eq!(p.orders.len(), 3);
    let cur = &p.orders[0];
    assert_eq!(cur.order_id, "478162");
    assert_eq!((cur.starts, cur.ends), (d("2026-12-04"), d("2026-12-31")));
    assert!(cur.diet_name.contains("Z wyborem menu 2500 kcal"), "{}", cur.diet_name);
    assert_eq!(cur.status, "Oczekuje na realizację");
    assert_eq!(p.orders[1].status, "Zrealizowano");

    let dec: Vec<_> = p.days.iter().filter(|x| x.pid == "21434765").collect();
    assert_eq!(dec.len(), 28);
    let first = dec[0];
    assert_eq!(first.date, d("2026-12-04"));
    assert_eq!(first.weekday, "Piątek");
    assert_eq!(first.delivery_hour, "08:30");
    assert!(first.flex);
    assert!(first.server_flag, "4.12 ma wybrane menu → flaga 1");
    assert!(dec[1..].iter().all(|x| !x.server_flag));

    let (_, period) = p.periods.iter().find(|(pid, _)| pid == "21434765").unwrap();
    assert_eq!(period.len(), 28);
}

#[test]
fn parses_options() {
    let o = parse::flex_options(&fx("options.json")).unwrap().unwrap();
    assert_eq!((o.back, o.hour, o.minute), (2, 16, 0));
    assert_eq!(o.minimum_date, d("2026-12-04"));
    assert_eq!(o.maximum_date, d("2026-12-12"));
    assert!(o.blocked_days.is_empty());
    assert!(parse::flex_options(r#"{"success":false,"message":"","data":[]}"#).unwrap().is_none());
}

#[test]
fn parses_menu_with_string_types_unselected() {
    let m = parse::day_menu(&fx("menu_unselected_strtypes.json"), d("2026-12-04"), "21434765").unwrap().unwrap();
    assert_eq!(m.meals.len(), 6);
    assert_eq!(m.meals.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
        ["Śniadanie", "Drugie śniadanie", "Obiad", "Podwieczorek", "Kolacja", "Przekąska"]);
    assert_eq!(m.chosen_count(), 0);
    let v = &m.meals[0].variants[0];
    assert_eq!(v.id, "368962");
    assert_eq!(v.kcal, Some(540.0));
    assert_eq!(v.proteins, Some(32.8));
    assert_eq!(v.rating, Some(4.73));
    assert!(v.allergens.contains(&"jaja".to_string()));
    assert_eq!(v.attributes.len(), 2);
    assert!(v.full_name.as_deref().unwrap().ends_with("pieczywo żytnie"));
}

#[test]
fn parses_menu_with_int_types_selected() {
    let m = parse::day_menu(&fx("menu_selected_inttypes.json"), d("2026-12-04"), "21434765").unwrap().unwrap();
    assert_eq!(m.chosen_count(), 6);
    assert_eq!(m.meals[0].selected().unwrap().id, "368962");
    assert_eq!(m.meals[2].selected().unwrap().id, "369031");
}

#[test]
fn menu_unavailable_is_none() {
    assert!(parse::day_menu(r#"{"success":false,"message":"","data":[]}"#, d("2026-12-13"), "1").unwrap().is_none());
}

#[test]
fn move_simulation_parsing() {
    let s = parse::move_simulation(r#"{"status":true,"orders":{"478162":{"old_price":"2741.20","new_price":"2760.00","old_promo":"","old_discount_code_is_master":"1"}}}"#).unwrap();
    assert!(s.ok);
    assert_eq!(s.price_delta, -18.8);
    let s = parse::move_simulation(r#"{"status":false,"info":"moveday_flex_day_exists"}"#).unwrap();
    assert!(!s.ok);
    assert_eq!(s.info.as_deref(), Some("moveday_flex_day_exists"));
}

#[test]
fn verify_move_detects_problems() {
    let before = parse::orders_page(&fx("zamowienia.html")).unwrap();
    // brak zmiany = dzień nie został przeniesiony
    let p = verify_move(&before, &before, "21434765", d("2026-12-10"), d("2027-01-04"));
    assert!(p.iter().any(|x| x.contains("nadal jest")));
    // poprawne przeniesienie
    let mut after = before.clone();
    let per = &mut after.periods.iter_mut().find(|(p, _)| p == "21434765").unwrap().1;
    per.retain(|x| *x != d("2026-12-10"));
    per.push(d("2027-01-04"));
    assert!(verify_move(&before, &after, "21434765", d("2026-12-10"), d("2027-01-04")).is_empty());
    // zmiana statusu = alarm
    after.orders[0].status = "Anulowane".into();
    assert!(!verify_move(&before, &after, "21434765", d("2026-12-10"), d("2027-01-04")).is_empty());
    // zniknięcie zamówienia = alarm
    after.orders.remove(0);
    assert!(!verify_move(&before, &after, "21434765", d("2026-12-10"), d("2027-01-04")).is_empty());
}

#[test]
fn parses_my_menu_page() {
    let days = parse::my_menu(&fx("twoje_menu.html")).unwrap();
    assert_eq!(days.iter().map(|x| x.date).collect::<Vec<_>>(), [d("2026-12-04"), d("2026-12-08")]);

    let today = &days[0];
    assert_eq!(today.diet, "Z wyborem menu 2500 kcal");
    assert_eq!(today.meals.iter().map(|m| m.kind.as_str()).collect::<Vec<_>>(),
        ["Śniadanie", "Drugie śniadanie", "Obiad", "Podwieczorek", "Kolacja", "Przekąska"]);
    let b = &today.meals[0];
    assert_eq!(b.name, "Pasta jajeczna ze szczypiorkiem, plasterki sera mimolette, pomidorki koktajlowe, pieczywo żytnie");
    assert_eq!(b.kcal, Some(540.0));
    assert_eq!((b.fat, b.fat_saturated, b.carbo, b.sugar, b.proteins, b.salt),
        (Some(31.2), Some(12.7), Some(29.5), Some(5.2), Some(32.8), Some(2.29)));
    assert_eq!(b.allergens, ["zboża zawierające gluten", "jaja", "mleko", "gorczyca"]);
    assert!(b.composition.as_deref().unwrap().starts_with("jaja kurze gotowane"));
    let r = b.rating.as_ref().unwrap();
    assert_eq!((r.menu_name_id.as_str(), r.product_id.as_str(), r.designation_id.as_str(), r.modified.as_str()),
        ("368962", "327", "122128", "1796425200"));
    assert_eq!(r.rating, 4);
    assert_eq!(r.comment, "Bardzo dobre, mogłoby być cieplejsze");
    assert!(r.editable);
    // pozostałe dania z dostawy: miejsce na ocenę jest, oceny jeszcze nie ma
    assert!(today.meals[1..].iter().all(|m| m.rating.as_ref().is_some_and(|r| r.rating == 0 && r.comment.is_empty())));

    // przyszły dzień: dania są, ocen jeszcze nie można wystawić
    let future = &days[1];
    assert_eq!(future.meals.len(), 6);
    assert!(future.meals.iter().all(|m| m.rating.is_none()));
    // gwiazdka przy nazwie = danie do podgrzania; nie należy do nazwy
    assert!(future.meals.iter().any(|m| m.reheat));
    assert!(future.meals.iter().all(|m| !m.name.ends_with('*') && !m.name.is_empty()));

    assert!(parse::my_menu("<html><body>logowanie</body></html>").is_err());
}
