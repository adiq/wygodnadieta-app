# Wygodna Dieta - Przypominajka

Aplikacja na Windows, która pilnuje wyboru menu w [Wygodnej Diecie](https://www.wygodnadieta.pl) z wyprzedzeniem.
Działa w tle w zasobniku systemowym, przypomina przed terminem wyboru i pozwala wybierać dania (ze zdjęciami, kcal,
makro, alergenami i składem), oceniać to, co przyjechało, oraz przenosić dni dostawy - bez wchodzenia na stronę.

> Nieoficjalne narzędzie. Korzysta z tych samych endpointów co panel klienta (brak publicznego API).

## Co potrafi

- **Lista dni dostawy** z trzema wskaźnikami na każdy dzień:
  - **X/6 posiłków** z wybranym daniem (z `/flexmenu/menu`),
  - **flaga serwera** (`data-flex-changed-date` z panelu - ustawia się po pierwszym zapisie, samo otwarcie menu jej nie zmienia),
  - **stan lokalny** (oglądane / zmieniane w aplikacji, „zostaw domyślne”).
- **Termin wyboru** liczony jak w panelu (2 dni robocze wstecz, bez niedziel, do 16:00) z odliczaniem.
- **Wybór dania jednym kliknięciem** - zapis od razu, potem automatyczne przejście do kolejnego posiłku.
- **Przeniesienie dnia**: kalendarz → podgląd skutków (symulacja serwera, wpływ na cenę) → potwierdzenie → weryfikacja.
- **Powiadomienia Windows** z przyciskami „Wybierz menu” / „Za godzinę”:
  - progi przed terminem (domyślnie 48 h, 24 h, 6 h, 2 h; ostatni także w ciszy nocnej),
  - **zaległe przypomnienia**: jeśli komputer był wyłączony, gdy mijał próg, przypomnienie przychodzi zaraz po
    uruchomieniu aplikacji - jedno, nie po jednym za każdy przegapiony próg (także w ciszy nocnej i bez sieci),
  - nowe menu dostępne (okno wyboru przesuwa się co dzień),
  - codzienne podsumowanie.
- **Dane zapisane lokalnie**: menu każdego dnia (wszystkie warianty) i zdjęcia dań trafiają na dysk. Podgląd działa
  bez sieci i po terminie wyboru, kiedy panel menu dnia już nie zwraca; minione dni są w sekcji „Historia”.
- **Oceny dań** jak na stronie „Twoje menu”: gwiazdki 1-5 i uwagi do 200 znaków dla dań z dostawy
  (panel przyjmuje oceny przez kilka dni po dostawie).
- **Aktualizacje z GitHuba**: aplikacja sprawdza nowe wydania i po kliknięciu pobiera instalator, weryfikuje go
  i instaluje.
- **Praca w tle**: autostart z Windows (bez okna), zamknięcie okna chowa aplikację do zasobnika, ikona z czerwoną
  kropką, gdy coś czeka na wybór. Blisko terminu sprawdza panel co 30 min.
- **Automatyczne logowanie**: login i hasło w Menedżerze poświadczeń Windows; gdy sesja wygaśnie, aplikacja loguje się sama.
- Jasny i ciemny motyw zgodny z systemem.

## Bezpieczeństwo

Aplikacja **nie może** anulować zamówienia ani zmienić diety, adresu, preferencji czy koszyka.
Każde żądanie przechodzi przez `wd-core/src/guard.rs`:

1. **Allowlist** - dozwolone są wyłącznie: odczyt zamówień i menu, logowanie, `/flexmenu/change_meal`,
   `/pl/konto/przenies_dzien` (symulacja i potwierdzenie) oraz `/konto/change_rating` (ocena dania: tylko znane pola,
   ocena 1-5, liczbowe identyfikatory).
2. **Blocklist** słów w URL i treści (`anuluj`, `cancel`, `zmien`, `koszyk`, `cart`, `reorder`, …) - niezależna druga warstwa.
3. Przeniesienie dnia wymaga wcześniejszej symulacji tych samych dni; po operacji zamówienia są pobierane ponownie
   i porównywane (liczba zamówień, statusy, liczba dni, dni źródłowy/docelowy). Każda niezgodność **blokuje zapisy** do restartu.
4. Wybór dania jest weryfikowany ponownym odczytem menu, a ocena - ponownym odczytem strony „Twoje menu”.
5. Zdjęcia dań też idą przez allowlistę (protokół `wdimg` w aplikacji), nie bezpośrednio z okna.

Testy (`cargo test` w `src-tauri/wd-core`) sprawdzają m.in., że `/pl/konto/anuluj_zamowienie` i pozostałe
niebezpieczne ścieżki są odrzucane.

## Instalacja

Pobierz instalator z **Releases** (albo najnowszy build z **Actions → build → Artifacts**),
uruchom `Wygodna Dieta Przypominajka_x.y.z_x64-setup.exe`, przy pierwszym uruchomieniu podaj e-mail i hasło do panelu.

## Dane na dysku

Wszystko leży w katalogu konfiguracji aplikacji (`%APPDATA%\pl.wygodnareminder.app`):

| Plik | Co zawiera |
|---|---|
| `cache.json` | ostatnia lista zamówień i dni oraz okno wyboru - z tego aplikacja startuje, zanim odpowie panel |
| `menus/RRRR-MM-DD_zamówienie_produkt.json` | pełne menu dnia (wszystkie warianty), zapisywane przy każdym odświeżeniu, dopóki panel je zwraca |
| `mymenu.json` | dania z dostawy i oceny ze strony „Twoje menu” |
| `photos/` | zdjęcia dań i ikony atrybutów |
| `state.json`, `settings.json` | stan lokalny dni (oglądane, wysłane przypomnienia) i ustawienia |

Historia jest przycinana do liczby dni z ustawień (domyślnie 90; zdjęcia to ok. 3 MB na dzień).
Login, hasło, sesja i token GitHuba są w Menedżerze poświadczeń Windows, nie w plikach.

## Aktualizacje

Aplikacja co 12 godzin pyta API GitHuba o najnowsze wydanie tego repozytorium. Gdy jest nowsze, pokazuje to
w oknie; po kliknięciu „Zainstaluj” pobiera instalator, sprawdza rozmiar i sumę SHA-256 podaną przez API,
uruchamia go i zamyka się. Nic nie instaluje się bez kliknięcia.

Repozytorium jest prywatne, więc potrzebny jest token: GitHub → Settings → Developer settings → Fine-grained
tokens, dostęp tylko do tego repozytorium, uprawnienie **Contents: Read-only**. Wkleja się go raz w
Ustawienia → Aktualizacje. Po upublicznieniu repozytorium token nie jest potrzebny.

## Wydanie wersji

1. Podbij wersję w `package.json`, `src-tauri/tauri.conf.json` i `src-tauri/Cargo.toml` (ta sama w trzech miejscach).
2. Po wypchnięciu na `main` workflow `build` buduje instalator - pobierz artefakt i przetestuj.
3. **Actions → release → Run workflow**: podaj ID uruchomienia `build`, tag (np. `v0.2.0`) i opcjonalnie opis zmian.
   Release powstaje z tego samego, już przetestowanego artefaktu, bez ponownego budowania. Tag wskazuje commit,
   z którego zbudowano artefakt, i musi zgadzać się z wersją instalatora (workflow to sprawdza).

## Rozwój

Wymagania: Node 22, Rust stable, na Windows - WebView2 (jest w Windows 10/11).

```bash
npm install
npm run tauri dev        # aplikacja
npm run dev              # sam UI w przeglądarce na danych testowych (http://localhost:1420)
npm run check            # svelte-check
cd src-tauri/wd-core && cargo test
```

Podgląd UI w przeglądarce działa bez backendu (`src/lib/mock.ts`): `?nocreds` pokazuje ekran logowania,
`?now=2026-12-05T10:00` przestawia zegar (dni przed tą datą trafiają do historii, dzisiejszy i trzy wcześniejsze
można oceniać), `?offline` pokazuje tryb bez sieci, `?update` - dostępną aktualizację. Hasło w podglądzie: `demo`.

Odczyt na żywym koncie (tylko odczyt):

```bash
cd src-tauri/wd-core
WD_SESSION=<wartość ciasteczka wdsession> cargo run --example live_read
```

## Struktura

```
src/                      UI (SvelteKit SPA, Svelte 5)
  lib/components/         DayList, DayView, VariantCard, RatingStars, MoveDayDialog, SettingsPanel, LoginForm
  lib/api.ts              invoke() do Rusta albo mock w przeglądarce
src-tauri/
  src/                    zasobnik, harmonogram przypomnień, toasty, komendy, Menedżer poświadczeń,
                          archiwum na dysku (archive), aktualizacje (update)
  wd-core/                klient panelu: guard, client, parse, cutoff; czysta logika: progi przypomnień (schedule),
                          składanie menu z dostawą (compose), wydania (release) + testy na zanonimizowanych fixture'ach
docs/research.md          mapa endpointów panelu i wyniki researchu
design/                   ikona (SVG) i skrypt renderujący PNG
```
