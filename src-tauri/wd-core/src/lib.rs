//! Nieoficjalny klient panelu klienta wygodnadieta.pl.
//!
//! Bezpieczeństwo: wszystkie żądania przechodzą przez [`guard`], który dopuszcza
//! wyłącznie odczyt menu/zamówień, wybór dania, przeniesienie dnia i ocenę dania.
//! Anulowanie zamówienia, zmiana diety/adresu, płatności, koszyk itp. są zablokowane.

pub mod client;
pub mod compose;
pub mod cutoff;
pub mod guard;
pub mod models;
pub mod parse;
pub mod release;
pub mod schedule;

pub use client::{Credentials, Error, MoveResult, WdClient};
pub use models::*;
