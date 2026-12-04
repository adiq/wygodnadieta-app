//! Czysta logika progów przypomnień (bez zegara i bez Tauri - łatwa do testowania).
//!
//! Zasada: dla każdego dnia bez wybranego menu liczy się **najbliższy terminowi próg,
//! który już minął, a nie został zgłoszony**. Jeśli aplikacja nie działała, gdy próg
//! mijał (komputer wyłączony, uśpiony, brak sieci), przypomnienie przychodzi przy
//! pierwszej okazji - jedno, nie po jednym za każdy przegapiony próg.

/// Opóźnienie, powyżej którego przypomnienie uznajemy za zaległe (a nie „na czas”).
/// Harmonogram tyka co 5 minut, więc kwadrans to już przegapiony próg.
const LATE_AFTER_H: f64 = 0.25;

/// Gdy po zaległym przypomnieniu kolejny próg wypada za mniej niż tyle godzin,
/// pomijamy go - użytkownik dostał powiadomienie przed chwilą.
const MERGE_NEXT_WITHIN_H: f64 = 1.0 / 3.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Próg (w godzinach przed terminem), którego dotyczy przypomnienie.
    pub threshold: u32,
    /// Przypomnienie zaległe: próg minął, gdy aplikacja nie mogła go zgłosić.
    pub overdue: bool,
    /// Progi do oznaczenia jako zgłoszone po wysłaniu powiadomienia.
    pub mark: Vec<u32>,
}

/// Czy i o którym progu przypomnieć dla dnia, do którego terminu zostało `hours_left` godzin.
pub fn due(hours_left: f64, thresholds: &[u32], notified: &[String]) -> Option<Hit> {
    if hours_left <= 0.0 {
        return None;
    }
    let done = |t: u32| notified.iter().any(|n| *n == t.to_string());
    let mut passed: Vec<u32> = thresholds.iter().copied().filter(|t| hours_left <= *t as f64).collect();
    passed.sort_unstable();
    passed.dedup();
    let threshold = passed.iter().copied().find(|t| !done(*t))?;
    let overdue = hours_left <= threshold as f64 - LATE_AFTER_H;
    let mut mark = passed;
    if overdue {
        // Najbliższy próg, który dopiero nadejdzie.
        let next = thresholds.iter().copied().filter(|t| (*t as f64) < hours_left).max();
        if let Some(n) = next.filter(|n| hours_left - *n as f64 <= MERGE_NEXT_WITHIN_H) {
            mark.push(n);
        }
    }
    Some(Hit { threshold, overdue, mark })
}

/// Cisza nocna wstrzymuje przypomnienia, z dwoma wyjątkami: ostatni próg przed
/// terminem oraz zaległe przypomnienie tuż po uruchomieniu aplikacji (ktoś właśnie
/// włączył komputer, a następnej okazji przed terminem może nie być).
pub fn allowed(hit: &Hit, quiet: bool, last_call: u32, just_started: bool) -> bool {
    !quiet || hit.threshold == last_call || (just_started && hit.overdue)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &[u32] = &[48, 24, 6, 4, 2, 1];

    fn n(list: &[u32]) -> Vec<String> {
        list.iter().map(|t| t.to_string()).collect()
    }

    /// Symuluje działanie aplikacji: wysyła przypomnienie i zapamiętuje progi.
    fn fire(hours_left: f64, notified: &mut Vec<String>) -> Option<Hit> {
        let hit = due(hours_left, T, notified)?;
        for t in &hit.mark {
            if !notified.contains(&t.to_string()) {
                notified.push(t.to_string());
            }
        }
        Some(hit)
    }

    #[test]
    fn app_started_three_hours_before_deadline_sends_one_overdue_reminder() {
        // Progi 48/24/6/4/2/1, aplikacja pierwszy raz działa 3 h przed terminem.
        let mut notified = vec![];
        let hit = fire(3.0, &mut notified).expect("zaległe przypomnienie od razu");
        assert_eq!(hit.threshold, 4);
        assert!(hit.overdue);
        assert_eq!(notified, n(&[4, 6, 24, 48]), "przegapione progi zgłoszone jednym powiadomieniem");
        // kolejne tyknięcia nie powtarzają powiadomienia...
        assert_eq!(fire(2.9, &mut notified), None);
        assert_eq!(fire(2.1, &mut notified), None);
        // ...aż do następnego progu, już o czasie
        let next = fire(2.0, &mut notified).unwrap();
        assert_eq!((next.threshold, next.overdue), (2, false));
        assert_eq!(fire(1.9, &mut notified), None);
        assert_eq!(fire(0.98, &mut notified).map(|h| h.threshold), Some(1));
        assert_eq!(fire(0.5, &mut notified), None);
    }

    #[test]
    fn reminders_on_time_when_app_runs_continuously() {
        let mut notified = vec![];
        assert_eq!(fire(50.0, &mut notified), None);
        let h = fire(47.95, &mut notified).unwrap();
        assert_eq!((h.threshold, h.overdue, h.mark.clone()), (48, false, vec![48]));
        assert_eq!(fire(30.0, &mut notified), None);
        assert_eq!(fire(23.99, &mut notified).map(|h| (h.threshold, h.overdue)), Some((24, false)));
    }

    #[test]
    fn computer_off_between_thresholds() {
        // 24 h zgłoszone, potem komputer wyłączony do 5 h przed terminem.
        let mut notified = n(&[48, 24]);
        let h = fire(5.0, &mut notified).unwrap();
        assert_eq!((h.threshold, h.overdue), (6, true));
        // 30 min przed terminem: ostatni próg też przegapiony
        let mut notified = n(&[48, 24, 6]);
        let h = fire(0.5, &mut notified).unwrap();
        assert_eq!((h.threshold, h.overdue), (1, true));
        assert_eq!(fire(0.4, &mut notified), None);
    }

    #[test]
    fn overdue_reminder_swallows_threshold_minutes_away() {
        // Start 2 h 05 min przed terminem: zaległe „4 h” i za 5 minut „2 h” - wystarczy jedno.
        let mut notified = vec![];
        let h = fire(2.0 + 5.0 / 60.0, &mut notified).unwrap();
        assert_eq!((h.threshold, h.overdue), (4, true));
        assert!(notified.contains(&"2".to_string()));
        assert_eq!(fire(2.0, &mut notified), None);
        assert_eq!(fire(1.0, &mut notified).map(|h| h.threshold), Some(1));
        // ale próg odległy o godzinę zostaje
        let mut notified = vec![];
        fire(3.0, &mut notified).unwrap();
        assert!(!notified.contains(&"2".to_string()));
    }

    #[test]
    fn nothing_when_no_threshold_passed_or_deadline_gone() {
        assert_eq!(due(60.0, T, &[]), None);
        assert_eq!(due(0.0, T, &[]), None);
        assert_eq!(due(-3.0, T, &[]), None);
        assert_eq!(due(3.0, &[], &[]), None);
    }

    #[test]
    fn quiet_hours() {
        let late = Hit { threshold: 4, overdue: true, mark: vec![] };
        let on_time = Hit { threshold: 4, overdue: false, mark: vec![] };
        let last = Hit { threshold: 1, overdue: false, mark: vec![] };
        assert!(allowed(&on_time, false, 1, false));
        assert!(!allowed(&on_time, true, 1, false));
        assert!(!allowed(&late, true, 1, false), "w nocy zaległe czeka do rana...");
        assert!(allowed(&late, true, 1, true), "...chyba że aplikacja właśnie wystartowała");
        assert!(!allowed(&on_time, true, 1, true));
        assert!(allowed(&last, true, 1, false), "ostatni próg zawsze");
    }
}
