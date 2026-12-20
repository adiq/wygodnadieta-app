//! Termin wyboru menu.
//!
//! Panel podaje termin przy każdym dniu ([`DeliveryDay::closes_at`]) i to on obowiązuje.
//! Reguła zapasowa (gdyby terminu zabrakło): dla dnia dostawy D cofamy się o `back` dni, nie licząc niedziel
//! (+1, jeśli D to niedziela - dostawa niedzielna przychodzi w sobotę),
//! i ustawiamy godzinę `hour:minute` czasu polskiego.

use crate::models::{DeliveryDay, FlexOptions};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Europe::Warsaw;

pub fn deadline(day: NaiveDate, opts: &FlexOptions) -> DateTime<Utc> {
    let mut back = opts.back;
    if day.weekday() == Weekday::Sun {
        back += 1;
    }
    let mut d = day;
    while back > 0 {
        d -= Duration::days(1);
        if d.weekday() != Weekday::Sun {
            back -= 1;
        }
    }
    let time = NaiveTime::from_hms_opt(opts.hour, opts.minute, 0).unwrap_or(NaiveTime::MIN);
    let mut local = d.and_time(time);

    // blocked_days: jeśli klucz >= D, wartość < D i wartość < termin → termin = wartość.
    let day_start = day.and_time(NaiveTime::MIN);
    for (key, value) in &opts.blocked_days {
        if *key >= day_start && *value < day_start && *value < local {
            local = *value;
        }
    }

    warsaw_to_utc(local)
}

/// Czas polski → UTC.
pub fn warsaw_to_utc(local: NaiveDateTime) -> DateTime<Utc> {
    Warsaw
        .from_local_datetime(&local)
        .earliest()
        .unwrap_or_else(|| Warsaw.from_utc_datetime(&local))
        .with_timezone(&Utc)
}

/// Termin wyboru menu dla dnia: ten z panelu, a gdy go brak - z reguły zapasowej.
pub fn day_deadline(day: &DeliveryDay, opts: &FlexOptions) -> DateTime<Utc> {
    match day.closes_at {
        Some(local) => warsaw_to_utc(local),
        None => deadline(day.date, opts),
    }
}

/// Czy dzień jest w oknie, w którym serwer pozwala wybierać menu.
pub fn in_window(day: NaiveDate, opts: &FlexOptions) -> bool {
    day >= opts.minimum_date && day <= opts.maximum_date
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> FlexOptions {
        FlexOptions {
            back: 2,
            hour: 16,
            minute: 0,
            minimum_date: NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(),
            maximum_date: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
            blocked_days: vec![],
        }
    }

    fn pl(s: &str) -> String {
        let d = NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        deadline(d, &opts()).with_timezone(&Warsaw).format("%Y-%m-%d %H:%M").to_string()
    }

    #[test]
    fn examples_from_panel() {
        assert_eq!(pl("2026-12-04"), "2026-12-02 16:00"); // pt → śr
        assert_eq!(pl("2026-12-05"), "2026-12-03 16:00"); // sob → czw
        assert_eq!(pl("2026-12-06"), "2026-12-03 16:00"); // nd → czw (dostawa w sobotę)
        assert_eq!(pl("2026-12-07"), "2026-12-04 16:00"); // pn → pt (niedziela nie liczy się)
        assert_eq!(pl("2026-12-08"), "2026-12-05 16:00"); // wt → sob
        assert_eq!(pl("2026-12-09"), "2026-12-07 16:00"); // śr → pn
    }

    #[test]
    fn utc_offset_winter_and_summer() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(deadline(d, &opts()).format("%H:%M").to_string(), "15:00");
        let d = NaiveDate::from_ymd_opt(2026, 7, 3).unwrap();
        assert_eq!(deadline(d, &opts()).format("%H:%M").to_string(), "14:00");
    }

    #[test]
    fn window() {
        let o = opts();
        assert!(!in_window(NaiveDate::from_ymd_opt(2026, 12, 3).unwrap(), &o));
        assert!(in_window(NaiveDate::from_ymd_opt(2026, 12, 4).unwrap(), &o));
        assert!(in_window(NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(), &o));
        assert!(!in_window(NaiveDate::from_ymd_opt(2026, 12, 13).unwrap(), &o));
    }
}
