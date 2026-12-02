//! Nieoficjalny klient panelu klienta wygodnadieta.pl.
//!
//! Bezpieczeństwo: wszystkie żądania przechodzą przez [`guard`], który dopuszcza
//! wyłącznie odczyt menu/zamówień, wybór dania i przeniesienie dnia.
//! Anulowanie zamówienia, zmiana diety/adresu, koszyk itp. są zablokowane.

pub mod client;
pub mod cutoff;
pub mod guard;
pub mod models;
pub mod parse;

pub use client::{Credentials, Error, MoveResult, WdClient};
pub use models::*;
