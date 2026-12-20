//! Składanie menu dnia z dwóch źródeł: menu z panelu / archiwum (wszystkie warianty)
//! oraz dań z dostawy (to, co faktycznie przyjechało, i oceny).

use crate::models::*;
use chrono::NaiveDate;

/// Porównywalna postać nazwy: bez gwiazdki „do podgrzania”, bez wielokrotnych spacji, małymi literami.
fn norm(s: &str) -> String {
    s.trim().trim_end_matches('*').split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn meal_id(kind: &str, index: usize) -> i64 {
    match norm(kind).as_str() {
        "śniadanie" => 1,
        "drugie śniadanie" => 3,
        "obiad" => 4,
        "podwieczorek" => 5,
        "kolacja" => 6,
        "przekąska" => 8,
        _ => 100 + index as i64,
    }
}

fn variant_from(m: &MyMeal, slot: Option<RatingSlot>) -> Variant {
    Variant {
        id: slot.as_ref().map(|r| r.menu_name_id.clone()).unwrap_or_default(),
        name: m.name.clone(),
        name_en: None,
        composition: m.composition.clone(),
        kcal: m.kcal,
        proteins: m.proteins,
        fat: m.fat,
        fat_saturated: m.fat_saturated,
        carbo: m.carbo,
        sugar: m.sugar,
        salt: m.salt,
        allergens: m.allergens.clone(),
        attributes: m.attributes.clone(),
        active: true,
        preferred: false,
        reheat: m.reheat,
        photo_version: None,
        rating: None,
        full_name: None,
        image: m.image.clone(),
        my_rating: slot,
    }
}

/// Łączy menu z panelu/archiwum (`base`) z dniem ze strony „Twoje menu” (`my`).
///
/// - dzień jeszcze edytowalny: liczy się wybór z panelu, niczego nie nadpisujemy;
/// - dzień po terminie: zaznaczone jest to, co faktycznie jest w dostawie, plus oceny;
/// - brak menu: pokazujemy same dania z dostawy.
pub fn compose(base: Option<DayMenu>, my: Option<(&MyMenuDay, bool)>, date: NaiveDate, pid: &str, editable: bool) -> Option<DayMenu> {
    let Some((my, live)) = my else { return base };
    let slot_of = |m: &MyMeal| {
        m.rating.clone().map(|mut r| {
            // Oceniać można tylko dzień świeżo pobrany z panelu i tylko dania, które panel na to pozwala.
            r.editable = live && r.editable;
            r
        })
    };
    match base {
        Some(menu) if editable => Some(menu),
        Some(mut menu) => {
            for (i, mm) in my.meals.iter().enumerate() {
                let slot = slot_of(mm);
                let Some(meal) = menu.meals.iter_mut().find(|x| norm(&x.name) == norm(&mm.kind)) else {
                    menu.meals.push(Meal { id: meal_id(&mm.kind, i), name: mm.kind.clone(), variants: vec![variant_from(mm, slot)] });
                    continue;
                };
                let name = norm(&mm.name);
                let pos = slot
                    .as_ref()
                    .and_then(|r| meal.variants.iter().position(|v| v.id == r.menu_name_id))
                    .or_else(|| {
                        meal.variants
                            .iter()
                            .position(|v| v.full_name.as_deref().is_some_and(|f| norm(f) == name) || norm(&v.name) == name)
                    });
                for v in meal.variants.iter_mut() {
                    v.active = false;
                    v.my_rating = None;
                }
                match pos {
                    Some(p) => {
                        meal.variants[p].active = true;
                        meal.variants[p].my_rating = slot;
                    }
                    None => meal.variants.insert(0, variant_from(mm, slot)),
                }
            }
            Some(menu)
        }
        None => Some(DayMenu {
            date,
            pid: pid.to_string(),
            meals: my
                .meals
                .iter()
                .enumerate()
                .map(|(i, mm)| Meal { id: meal_id(&mm.kind, i), name: mm.kind.clone(), variants: vec![variant_from(mm, slot_of(mm))] })
                .collect(),
            source: MenuSource::Delivered,
            fetched_at: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variant(id: &str, name: &str, active: bool) -> Variant {
        let mut v = variant_from(
            &MyMeal {
                kind: String::new(),
                name: name.into(),
                kcal: None,
                proteins: None,
                fat: None,
                fat_saturated: None,
                carbo: None,
                sugar: None,
                salt: None,
                allergens: vec![],
                composition: None,
                reheat: false,
                rating: None,
                image: None,
                attributes: vec![],
            },
            None,
        );
        v.id = id.into();
        v.full_name = Some(name.into());
        v.active = active;
        v
    }

    fn my_meal(kind: &str, name: &str, slot: Option<&str>) -> MyMeal {
        MyMeal {
            kind: kind.into(),
            name: name.into(),
            kcal: Some(500.0),
            proteins: None,
            fat: None,
            fat_saturated: None,
            carbo: None,
            sugar: None,
            salt: None,
            allergens: vec![],
            composition: None,
            reheat: false,
            rating: slot.map(|id| RatingSlot {
                menu_name_id: id.into(),
                product_id: "327".into(),
                designation_id: "1".into(),
                modified: String::new(),
                item_id: "9".into(),
                rating: 0,
                comment: String::new(),
                editable: true,
            }),
            image: None,
            attributes: vec![],
        }
    }

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()
    }

    fn base() -> DayMenu {
        DayMenu {
            date: date(),
            pid: "1".into(),
            meals: vec![
                Meal { id: 1, name: "Śniadanie".into(), variants: vec![variant("10", "Owsianka", true), variant("11", "Jajecznica ", false)] },
                Meal { id: 4, name: "Obiad".into(), variants: vec![variant("20", "Indyk w sosie", false), variant("21", "Dorsz", false)] },
            ],
            source: MenuSource::Archive,
            fetched_at: None,
        }
    }

    #[test]
    fn locked_day_shows_what_is_delivered() {
        // W archiwum zaznaczona owsianka, ale w dostawie jest jajecznica (zmiana np. z telefonu);
        // obiad bez wyboru - przyjechało danie domyślne, na stronie z gwiazdką „do podgrzania”.
        let my = MyMenuDay {
            date: date(),
            diet: "x".into(),
            meals: vec![my_meal("Śniadanie", "Jajecznica", Some("11")), my_meal("Obiad", "Indyk  w sosie *", None)],
        };
        let m = compose(Some(base()), Some((&my, true)), date(), "1", false).unwrap();
        let active: Vec<&str> = m.meals.iter().map(|x| x.selected().unwrap().id.as_str()).collect();
        assert_eq!(active, ["11", "20"]);
        assert_eq!(m.chosen_count(), 2);
        assert!(m.meals[0].variants[1].my_rating.as_ref().is_some_and(|r| r.editable));
        assert!(m.meals[0].variants[0].my_rating.is_none());
        assert_eq!(m.meals[0].variants.len(), 2, "nic nie dopisujemy, gdy danie jest w archiwum");
    }

    #[test]
    fn editable_day_keeps_panel_choice() {
        let my = MyMenuDay { date: date(), diet: "x".into(), meals: vec![my_meal("Śniadanie", "Jajecznica", None)] };
        let m = compose(Some(base()), Some((&my, true)), date(), "1", true).unwrap();
        assert_eq!(m, base());
    }

    #[test]
    fn without_archive_shows_delivered_dishes_only() {
        let my = MyMenuDay {
            date: date(),
            diet: "x".into(),
            meals: vec![my_meal("Śniadanie", "Jajecznica", Some("11")), my_meal("Kolacja", "Sałatka", Some("31"))],
        };
        // dzień sprzed kilku tygodni: strona już go nie pokazuje, więc ocen nie da się zmienić
        let m = compose(None, Some((&my, false)), date(), "", false).unwrap();
        assert_eq!(m.source, MenuSource::Delivered);
        assert_eq!(m.meals.iter().map(|x| x.id).collect::<Vec<_>>(), [1, 6]);
        assert_eq!(m.meals[1].variants[0].id, "31");
        assert!(m.meals.iter().all(|x| x.variants.len() == 1 && x.variants[0].active));
        assert!(m.meals.iter().all(|x| x.variants[0].my_rating.as_ref().is_some_and(|r| !r.editable)));
    }

    #[test]
    fn unknown_delivered_dish_is_added_to_archived_meal() {
        let my = MyMenuDay { date: date(), diet: "x".into(), meals: vec![my_meal("Obiad", "Pierogi", Some("99"))] };
        let m = compose(Some(base()), Some((&my, true)), date(), "1", false).unwrap();
        let obiad = &m.meals[1];
        assert_eq!(obiad.variants.len(), 3);
        assert_eq!(obiad.selected().unwrap().id, "99");
        // śniadania nie było na stronie - zostaje jak w archiwum
        assert_eq!(m.meals[0].selected().unwrap().id, "10");
    }

    #[test]
    fn nothing_to_compose_from() {
        assert!(compose(None, None, date(), "1", false).is_none());
    }
}
