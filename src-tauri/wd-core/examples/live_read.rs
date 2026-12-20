//! Test odczytu na żywym koncie (tylko odczyt): WD_SESSION=<wd_session> cargo run --example live_read
use wd_core::{cutoff, WdClient};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let c = WdClient::new();
    c.restore_session_cookie(&std::env::var("WD_SESSION")?);
    let page = c.orders().await?;
    println!("zamówień: {}, dni: {}, min: {:?}", page.orders.len(), page.days.len(), page.minimum_date);
    let o = c.flex_options().await?;
    println!("okno: {} - {}", o.minimum_date, o.maximum_date);
    for d in page.days.iter().filter(|d| cutoff::in_window(d.date, &o)) {
        let m = c.day_menu(d.date, &d.pid).await?;
        let n = m.as_ref().map(|m| m.chosen_count()).unwrap_or(0);
        let total = m.as_ref().map(|m| m.meals.len()).unwrap_or(0);
        let variants: usize = m.as_ref().map(|m| m.meals.iter().map(|x| x.variants.len()).sum()).unwrap_or(0);
        println!(
            "{} {:<12} flaga={} wybrane {n}/{total} wariantów {variants} termin={}",
            d.date,
            d.weekday,
            d.server_flag as u8,
            cutoff::day_deadline(d, &o).with_timezone(&chrono_tz::Europe::Warsaw).format("%a %d.%m %H:%M")
        );
    }
    let mine = c.my_menu(&[]).await?;
    for d in &mine {
        let rated = d.meals.iter().filter(|m| m.rating.as_ref().is_some_and(|r| r.rating > 0)).count();
        let open = d.meals.iter().filter(|m| m.rating.as_ref().is_some_and(|r| r.editable)).count();
        println!("dostawa {}: dań {}, ocenionych {rated}, do oceny {open}", d.date, d.meals.len());
    }
    for n in c.notices().await? {
        println!("komunikat {} [{}] zamknięty={} znaków={}", n.id, n.title, n.dismissed, n.text.chars().count());
    }
    println!("sesja: {}", c.session_cookie().is_some());
    Ok(())
}
