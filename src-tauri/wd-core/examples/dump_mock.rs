//! Generuje dane do podglądu UI w przeglądarce (src/lib/mock/*.json) z fixture'ów.
use chrono::NaiveDate;
fn main() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");
    let out = std::env::args().nth(1).expect("katalog wyjściowy");
    let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
    for (src, dst) in [("menu_selected_inttypes.json", "menu-selected.json"), ("menu_unselected_strtypes.json", "menu-empty.json")] {
        let body = std::fs::read_to_string(format!("{dir}{src}")).unwrap();
        let m = wd_core::parse::day_menu(&body, d, "21434765").unwrap().unwrap();
        std::fs::write(format!("{out}/{dst}"), serde_json::to_string_pretty(&m).unwrap()).unwrap();
    }
    let p = wd_core::parse::orders_page(&std::fs::read_to_string(format!("{dir}zamowienia.html")).unwrap()).unwrap();
    std::fs::write(format!("{out}/orders.json"), serde_json::to_string_pretty(&p).unwrap()).unwrap();
}
