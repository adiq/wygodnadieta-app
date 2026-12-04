# Research panelu wygodnadieta.pl i plan aplikacji

## 1. Cel
Aplikacja na Windowsa w zasobniku systemowym, która:
1. Regularnie sprawdza panel i wykrywa dni dostawy **bez wybranego menu** w całym dostępnym oknie (obecnie około 9 dni w przód).
2. Wysyła powiadomienie Windows z listą dni bez wyboru i czasem do **cutoffu**. Kliknięcie otwiera aplikację na tym dniu.
3. Pokazuje menu dnia jak strona: zakładki posiłków (Śniadanie, Drugie śniadanie, Obiad, Podwieczorek, Kolacja, Przekąska), karty wariantów ze zdjęciem, nazwą, kcal, makro, alergenami, składem i oceną.
4. Wybór wariantu klikiem, zapisywany od razu, tak jak na stronie.
5. Przeniesienie dnia na inny termin, z podglądem skutków finansowych przed potwierdzeniem.
6. **Nigdy** nie anuluje zamówienia (sekcja 4).

## 2. Mapa endpointów (zweryfikowana na koncie, 2026-12-02)

Wspólne dla wszystkich: host `https://www.wygodnadieta.pl`, ciasteczko sesji `wdsession` (PHP, 30 dni), body `application/x-www-form-urlencoded`, nagłówek `X-Requested-With: XMLHttpRequest` dla AJAX.

### 2.1 Odczyt (bezpieczne)
| # | Metoda i ścieżka | Parametry | Odpowiedź / uwagi |
|---|---|---|---|
| R1 | `POST /pl/popuplogin` | `login`, `pass` | `{data:""}` przy sukcesie, `{data:"komunikat", suggest_reset}` przy błędzie. Bez reCAPTCHA. |
| R2 | `GET /pl/konto/zamowienia` | - | HTML. Bez sesji zwraca 302 na `/?autologin=1` (detekcja wygaśnięcia). Zawiera: `tr.order-row[data-id, data-designation_id, data-starts, data-ends]` + status w 5. kolumnie; per zamówienie `input#period-inp_{pid}` (lista dat CSV); per dzień `input.day_{pid}_{YYYY-MM-DD}[data-pid, data-order-id, data-flex, data-weekday, data-hour, data-diet, data-flex_preference, data-flex-changed-date]`; `var minimum_date_str` (najwcześniejszy dzień do modyfikacji); link `/pl/konto/menu/{designation_id}`. |
| R3 | `POST /flexmenu/options` | - | `{success, data:{back:2, hour:"16:00", minimum_date, maximum_date, blocked_days:{}}}`. Okno wyboru to `minimum_date…maximum_date` (dziś 12-04…12-12). |
| R4 | `POST /pl/flexmenu/menu` | `date=YYYY-MM-DD`, `pid` | `{success, data:[meal], trans:{…}}`. `meal = {id, name, variants:[…]}`. `variant = {id, name, name_en, composition, kcal, proteins, fat, fat_saturated, carbo, sugar, salt, allergens, attributes:[{id,name}], active:"0"/"1", preferred:"0"/"1", photo_version, meal:{id, average_rating, name}}`. Poza oknem zwraca `success:false` - **także dla dni po terminie wyboru** (sprawdzone 2026-12-04: `minimum_date` = 12-08, dni 12-04…12-07 już bez menu), dlatego aplikacja zapisuje menu lokalnie. Wczytanie menu nie zmienia stanu po stronie serwera (sprawdzone). |
| R5 | `GET /menu_photo/{variantId}?v={photo_version}` | - | `image/webp` (~100 kB), działa bez sesji. |
| R6 | `GET /files/attributes/{attrId}.png` | - | Ikony atrybutów (wegański, bez glutenu…). |
| R7 | `GET /pl/konto/menu/{designation_id}` | - | HTML „Twoje menu”: dni od ok. 3 dni wstecz do ok. 10 naprzód, `div.slide[data-date]` z posiłkami (`.type`, `.kcal`, `.description`, `.nutrient`, `.allergens`, `.composition`). To, co faktycznie jest w dostawie - także gdy nic nie wybrano (danie domyślne). Dla dni dostarczonych (dziś i kilka wstecz) każdy posiłek ma `div.rating[data-menu_name_id, data-product_id, data-designation_id, data-modified, data-rating]` + `textarea.rating-description-input`. `menu_name_id` = `variant.id` z R4. Gwiazdka na końcu nazwy = danie do podgrzania. |

**Status dnia: trzy niezależne wskaźniki** (zweryfikowane testowym zapisem 4.12):
1. **Serwerowa flaga dnia** `data-flex-changed-date` w R2. Zmienia się z 0 na 1 po pierwszym `change_meal` dla tego dnia. **Samo wczytanie menu (R4) jej nie ustawia**, co sprawdziłem: po wczytaniu 12-04…12-12 flaga była 1 tylko dla dnia, w którym był zapis. Strona ustawia ją po otwarciu menu wyłącznie lokalnie w JS. Koszt: jeden GET na wszystkie dni.
2. **Kompletność posiłków**: w R4 liczymy posiłki z wariantem `active==1`, np. „4/6”. Flaga z punktu 1 nie odróżnia wyboru częściowego od pełnego, a ten wskaźnik tak.
3. **Stan lokalny aplikacji** (`state.json`): kiedy dzień otwarto w aplikacji, kiedy go zmieniono, czy użytkownik oznaczył „OK, zostawiam domyślne”.

W UI: pasek dni pokazuje flagę serwera (●/○), licznik X/6 i ikonę „oglądane lokalnie”.
`active` i `preferred` przychodzą raz jako string `"0"`, raz jako int `0`, więc trzeba normalizować. `preferred` jak dotąd zawsze wynosi 0; prawdopodobnie serwer ustawia je dopiero przy automatycznym przydziale po cutoffie (do obserwacji).

**Cutoff wyboru** (logika z `flex-menu.js`, `calculateRemainingTime`): dla dnia D cofamy się o `back` (2) dni, **nie licząc niedziel**, plus jeden dodatkowy, jeśli D to niedziela. Wynik o godzinie `hour` (16:00) czasu Polski, z poprawką na `blocked_days`. Przykłady: pt 04.12 → śr 02.12 16:00; sob 05.12 → czw 03.12 16:00; nd 06.12 → czw 03.12 16:00 (niedziela dostarczana w sobotę).

### 2.2 Zapis (jedyne dozwolone w aplikacji)
| # | Metoda i ścieżka | Parametry | Uwagi |
|---|---|---|---|
| W1 | `POST /flexmenu/change_meal` | `date`, `pid`, `mid` (= `meal.id`, np. 1 Śniadanie, 3 II śn., 4 Obiad, 5 Podwieczorek, 6 Kolacja, 8 Przekąska), `nid` (= `variant.id`; `0` = „wg preferencji”) | `{"success":true,"message":"","data":[]}`. Zapis per posiłek. ✅ **Zweryfikowane 2026-12-02** (6 posiłków na 12-04): `active` przestawia się od razu, inne dni nietknięte, zamówienie (kwota, status, dni) bez zmian. |
| W2a | `POST /pl/konto/przenies_dzien?s=1` | `o_pid`, `day_from`, `day_to`, `balance=0`, `designation_id` | **Symulacja**: `{status, orders:{…old_price,new_price,old_promo,old_discount_code_is_master}, info}`. Błąd `info=="moveday_flex_day_exists"` oznacza, że na docelowy dzień jest już inna dieta z wyborem. |
| W2b | `POST /pl/konto/przenies_dzien` | jak wyżej | **Właściwe przeniesienie** (zwykły submit formularza, przekierowanie). Docelowy dzień: od `minimum_date` z R3, maksymalnie `minimum_date + 94` dni; nie może być dniem już zajętym w zamówieniu; przy niedzieli dostawa w sobotę. Zmiana może wpłynąć na cenę (promocja „Więcej za mniej”, cena miesięczna przy ≥ 20 dniach roboczych), więc aplikacja **zawsze** pokazuje komunikat z W2a i wymaga potwierdzenia. |

| W3 | `POST /konto/change_rating` | `rating` (1-5), `menu_name_id`, `product_id`, `designation_id`, `description` (uwagi, do 200 znaków), `modified` (z `data-modified`) | Ocena dania z dostawy, `{success}`. Strona wysyła to po kliknięciu gwiazdki; przycisk „Zapisz” wysyła to samo ponownie z uwagami. Aplikacja po zapisie pobiera R7 i sprawdza `data-rating`. ⚠️ Zapis **nie był testowany na żywo** (to byłaby prawdziwa ocena w imieniu użytkownika). |

**`pid` nie jest stały.** Między 2026-12-02 a 2026-12-04 `pid` bieżącego zamówienia zmienił się z 21434765 na 21435237 (zamówienie przeszło do realizacji), a `order_id` (478162) został. Dane lokalne są więc kluczowane `data_zamówienie_produkt`, nie `pid`.

### 2.3 ⛔ Zakazane (blocklist w kodzie)
| Ścieżka | Co robi |
|---|---|
| `/pl/konto/anuluj_zamowienie` | **anulowanie zamówienia** |
| `/pl/konto/zmien_diete` | zmiana diety / kaloryczności (resetuje wybory, zmienia cenę) |
| `/pl/konto/zmien_adres` | zmiana adresu |
| `/pl/konto/zmien_preferencje` | zmiana preferencji wyboru |
| `/pl/koszyk*`, `/pl/cart_*` | koszyk i ponowne zamówienie (`reorder`) |
| `/days_extra_info/approve`, `/touch` | potwierdzenia, tracking; niepotrzebne |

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
