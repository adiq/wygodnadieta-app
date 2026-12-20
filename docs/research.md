# Research panelu wygodnadieta.pl i plan aplikacji

## 1. Cel
Aplikacja na Windowsa w zasobniku systemowym, która:
1. Regularnie sprawdza panel i wykrywa dni dostawy **bez wybranego menu** w całym dostępnym oknie (obecnie około 9 dni w przód).
2. Wysyła powiadomienie Windows z listą dni bez wyboru i czasem do **cutoffu**. Kliknięcie otwiera aplikację na tym dniu.
3. Pokazuje menu dnia jak strona: zakładki posiłków (Śniadanie, Drugie śniadanie, Obiad, Podwieczorek, Kolacja, Przekąska), karty wariantów ze zdjęciem, nazwą, kcal, makro, alergenami, składem i oceną.
4. Wybór wariantu klikiem, zapisywany od razu, tak jak na stronie.
5. Przeniesienie dnia na inny termin, z podglądem skutków finansowych przed potwierdzeniem.
6. **Nigdy** nie anuluje zamówienia (sekcja 4).

## 2. Mapa endpointów (nowy panel, zweryfikowana na koncie 2026-12-20)

W grudniu 2026 serwis został przepisany (Next.js). Stare adresy (`/pl/popuplogin`, `/flexmenu/*`,
`/pl/konto/*`, `/menu_photo/*`) zwracają 404 albo przekierowują na `/pl/logowanie`. Panel jest pod
`/pl/panel/...`, a dane idą przez API w JSON-ie.

Wspólne: host `https://www.wygodnadieta.pl`, ciasteczko sesji `wd_session`, treść i odpowiedzi w JSON-ie
(`Content-Type: application/json`), nagłówek `Origin` z adresem serwisu. Błędy mają postać
`{"error":{"code":"…","message":"…"}}`; brak sesji to 401 z kodem `client_session_*`.
Zdjęcia dań i ikony leżą na `https://cdn.wygodnadieta.pl` i nie wymagają sesji.

### 2.1 Odczyt (bezpieczne)
| # | Metoda i ścieżka | Odpowiedź / uwagi |
|---|---|---|
| R1 | `POST /api/auth/login` | Treść `{email, password}`. Sukces ustawia `wd_session`; błąd to 401 `invalid_credentials`. reCAPTCHA jest tylko przy rejestracji. |
| R2 | `GET /api/auth/session` | `{user, expiresAt}` albo 401. |
| R3 | `GET /api/account/diets` | Lista diet. Każda ma `id` (np. `g18-123456`), `withMenuChoice`, `dietDays` oraz mapy po dacie: `dayOrders` (numery zamówień), `daySetIds` (identyfikator dnia w zamówieniu), `dayClosesAt` (**termin wyboru menu**, czas polski), `dayOrderKcal`, `daysInfo` (`menuSelected`, `ratable`, `menuPending`), `deliveredOn` (faktyczny dzień dostawy, np. przed świętami). |
| R4 | `GET /api/account/orders` | Lista zamówień: `id`, `statusLabel`, `menuType`, `kcalLabel`, `startDate`, `endDate`, `value`, `dietId`. |
| R5 | `GET /api/account/diets/{id}/menu?order={zamówienie}` | Menu **wszystkich** dni od dziś do końca opublikowanego okna w jednej odpowiedzi: `meals` (posiłki), `dishes` (dania ze składem, makro, alergenami, atrybutami i adresem zdjęcia) oraz `days`. Dzień ma `options` (dania do wyboru per posiłek), `selection` (danie, które przyjedzie), `chosenMeals` (posiłki z wyborem użytkownika), `locked`, `available`, `selectionClosesAt`. |
| R6 | `GET /api/account/diets/{id}/ratings/pending` | Dni, które można teraz ocenić (`iso`, `ratable`, `rated`, `closesAt`) - ok. 4 dni wstecz. |
| R7 | `GET /api/account/diets/{id}/ratings/day/{data}` | Dania z dostawy danego dnia (działa także dla starszych dni): `items[]` z `itemId`, `dish`, `stars`, `note`, `ratable`. |
| R8 | `GET /api/account/diets/{id}/days?order={zamówienie}` | Dni, na które można przenieść dostawę: `date`, `open`, `closesAt`, `deliveredOn`. |
| R9 | `GET /api/account/notices`, `GET /api/account/notices/history` | Komunikaty: aktywne oraz historia (`id`, `title`, `html`, `publishedAt`, `dismissedAt`). Aplikacja zamienia HTML na zwykły tekst. Zamknięcie komunikatu to `POST /api/account/notices/{id}/dismiss` bez treści - tylko po kliknięciu „Zamknij w panelu”. |

**Status dnia: trzy niezależne wskaźniki**
1. **Serwerowa flaga dnia** `daysInfo[data].menuSelected` w R3.
2. **Kompletność posiłków**: w R5 liczymy posiłki z `chosenMeals`, np. „4/6”. Bez wyboru przyjeżdża danie z `selection` (domyślne wg preferencji).
3. **Stan lokalny aplikacji** (`state.json`): kiedy dzień otwarto w aplikacji, kiedy go zmieniono, czy użytkownik oznaczył „OK, zostawiam domyślne”.

**Termin wyboru** podaje serwer (`dayClosesAt`, `selectionClosesAt`) i to on obowiązuje. Stara reguła
(2 dni robocze wstecz, bez niedziel, 16:00) została tylko jako zapas - przed świętami terminy są inne
(np. dla 28.12 termin to 23.12 15:00).

Numer zamówienia jest stały, więc dane lokalne są kluczowane `RRRR-MM-DD_zamówienie_produkt`.

### 2.2 Zapis (jedyne dozwolone w aplikacji)
| # | Metoda i ścieżka | Treść | Uwagi |
|---|---|---|---|
| W1 | `PUT /api/account/diets/{id}/menu/selection` | `{iso, mealId, dishId, orderId}` | Wybór dania. Po terminie błąd `selection_closed`. Aplikacja po zapisie pobiera menu ponownie i sprawdza `selection` oraz `chosenMeals`. |
| W2a | `POST /api/account/orders/{zamówienie}/sets/reschedule` | `{moves:[{setId, date}], preview:true}` | **Podgląd** przeniesienia dnia: `difference`, `toPay`, `requiresPayment`, `valueTo`. Nic nie zmienia. |
| W2b | `POST /api/account/orders/{zamówienie}/sets/reschedule` | `{moves:[{setId, date}], acceptValueTo:null}` | **Właściwe przeniesienie**, bez zgody na dopłatę (przy wzroście ceny serwer odmawia kodem `value_increase`). |
| W3 | `PUT /api/account/diets/{id}/ratings/day/{data}` | `{itemId, stars, note}` | Ocena dania z dostawy (1-5, uwagi). Po terminie `rating_closed` / `rating_locked`. |

Format zapisów pochodzi z kodu panelu (`saveMenuSelection`, `saveDayRating`, `previewRescheduleSets`,
`rescheduleSets`).

### 2.3 ⛔ Zakazane (blocklist w kodzie)
| Ścieżka | Co robi |
|---|---|
| `/api/account/orders/{id}/sets/diet`, `/preference` | zmiana diety, kaloryczności, preferencji |
| `/api/account/orders/{id}/sets/address`, `/recipient`, `/api/account/addresses` | adresy i odbiorca |
| `/api/account/orders/{id}/pay`, `/api/payments/*`, `/api/account/saldo/*` | płatności |
| `/api/account/orders/{id}/addons/*`, `/pending-change` | dodatki, cofanie zmian |
| `/api/orders`, `/api/cart/*`, `/api/vouchers` | nowe zamówienia, koszyk, vouchery |
| `/api/account` (PUT), `/api/auth/password/*`, `/api/auth/logout`, `/api/account/subaccounts` | dane konta |

Allowlista w `guard.rs` dopuszcza wyłącznie R1-R8 i W1-W3 (plus obrazki z CDN), więc wszystko inne - także
endpointy, które pojawią się w przyszłości - jest odrzucane.

## 3. Architektura

**Tauri 2** (Rust + Svelte 5 w WebView2). Szczegóły w README.

- `src-tauri/wd-core`: czysty Rust, bez Tauri. `guard` (allowlist/blocklist), `client` (sesja, re-login, zapis z weryfikacją), `parse` (HTML zamówień + JSON `/flexmenu/*`), `cutoff` (termin wyboru).
- `src-tauri/src`: zasobnik, harmonogram, powiadomienia Windows (`tauri-winrt-notification`), Menedżer poświadczeń (`keyring`), stan lokalny, komendy dla UI.
- `src/`: UI w Svelte (lista dni z trzema wskaźnikami, karty dań, przenoszenie dnia, ustawienia). Poza Tauri działa na danych testowych.

## 4. Bezpieczeństwo: nie anulować zamówienia
1. `SafeHttpHandler` przepuszcza **tylko** ścieżki z 2.1 i 2.2 (dokładne dopasowanie metody i ścieżki). Wszystko inne rzuca wyjątek przed wysłaniem.
2. Twarda blocklista podciągów (`anuluj`, `cancel`, `zmien_`, `koszyk`, `cart`, `reorder`, `rezygn`, `delete`, `usun`) sprawdzana dodatkowo, nawet gdyby ktoś dopisał coś do allowlisty.
3. Klient nie podąża za linkami z HTML i nie wysyła formularzy z HTML. Zna tylko stałe ścieżki z kodu.
4. Po każdym W2b aplikacja pobiera R2 ponownie i porównuje liczbę dni i status zamówienia. Jeśli coś się nie zgadza, pokazuje alert i blokuje zapisy do restartu.
5. Testy jednostkowe: handler odrzuca każdą ścieżkę z 2.3; parser działa na zapisanych (zanonimizowanych) fixture'ach.

## 5. Etapy
1. ✅ Research endpointów odczytu i mapa zapisu.
2. ✅ Testowy zapis W1 (12-04, cały dzień). W2 testujemy dopiero w gotowej aplikacji: najpierw tylko symulacja `?s=1`.
3. ✅ Core: klient, parsery, cutoff, testy.
4. ✅ Przypomnienia: zasobnik, harmonogram, toasty, Menedżer poświadczeń, autostart.
5. ✅ UI wyboru menu.
6. ✅ Przenoszenie dni (symulacja, potwierdzenie, weryfikacja). Jeszcze nie testowane na żywo.
7. ✅ Build `.exe` w GitHub Actions + README.

## 6. Ryzyka
- Nieoficjalne API: zmiana strony psuje aplikację. Wtedy pokazuje błąd i link do panelu, zamiast milczeć.
- `/flexmenu/*` zwraca JSON, więc jest stabilniejsze niż parsowanie HTML. HTML parsujemy tylko w R2 (lista dni i `pid`).
- Odpytywanie: kilka do kilkunastu żądań co 3 h, czyli ruch na poziomie zwykłego użytkownika.
