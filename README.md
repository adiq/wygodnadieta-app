# Wygodna Dieta - Przypominajka

Aplikacja na Windows, która pilnuje wyboru menu w [Wygodnej Diecie](https://www.wygodnadieta.pl) z wyprzedzeniem.
Działa w tle w zasobniku systemowym, przypomina przed terminem wyboru i pozwala wybierać dania (ze zdjęciami, kcal,
makro, alergenami i składem) oraz przenosić dni dostawy - bez wchodzenia na stronę.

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
  - nowe menu dostępne (okno wyboru przesuwa się co dzień),
  - codzienne podsumowanie.
- **Praca w tle**: autostart z Windows (bez okna), zamknięcie okna chowa aplikację do zasobnika, ikona z czerwoną
  kropką, gdy coś czeka na wybór. Blisko terminu sprawdza panel co 30 min.
- **Automatyczne logowanie**: login i hasło w Menedżerze poświadczeń Windows; gdy sesja wygaśnie, aplikacja loguje się sama.
- Jasny i ciemny motyw zgodny z systemem.

## Bezpieczeństwo

Aplikacja **nie może** anulować zamówienia ani zmienić diety, adresu, preferencji czy koszyka.
Każde żądanie przechodzi przez `wd-core/src/guard.rs`:

1. **Allowlist** - dozwolone są wyłącznie: odczyt zamówień i menu, logowanie, `/flexmenu/change_meal`
   oraz `/pl/konto/przenies_dzien` (symulacja i potwierdzenie).
2. **Blocklist** słów w URL i treści (`anuluj`, `cancel`, `zmien`, `koszyk`, `cart`, `reorder`, …) - niezależna druga warstwa.
3. Przeniesienie dnia wymaga wcześniejszej symulacji tych samych dni; po operacji zamówienia są pobierane ponownie
   i porównywane (liczba zamówień, statusy, liczba dni, dni źródłowy/docelowy). Każda niezgodność **blokuje zapisy** do restartu.
4. Wybór dania jest weryfikowany ponownym odczytem menu.

Testy (`cargo test` w `src-tauri/wd-core`) sprawdzają m.in., że `/pl/konto/anuluj_zamowienie` i pozostałe
niebezpieczne ścieżki są odrzucane.

## Instalacja

Pobierz instalator z **Releases** (albo najnowszy build z **Actions → build → Artifacts**),
uruchom `Wygodna Dieta Przypominajka_x.y.z_x64-setup.exe`, przy pierwszym uruchomieniu podaj e-mail i hasło do panelu.

## Wydanie wersji

Release powstaje z już zbudowanego i przetestowanego artefaktu, bez ponownego budowania:
**Actions → release → Run workflow**, podaj ID uruchomienia `build` i tag (np. `v0.1.0`).
Tag wskazuje commit, z którego zbudowano artefakt.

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
`?now=2026-12-03T15:00` przestawia zegar. Hasło w podglądzie: `demo`.

Odczyt na żywym koncie (tylko odczyt):

```bash
cd src-tauri/wd-core
WD_SESSION=<wartość ciasteczka wdsession> cargo run --example live_read
```

## Struktura

```
src/                      UI (SvelteKit SPA, Svelte 5)
  lib/components/         DayList, DayView, VariantCard, MoveDayDialog, SettingsPanel, LoginForm
  lib/api.ts              invoke() do Rusta albo mock w przeglądarce
src-tauri/
  src/                    zasobnik, harmonogram przypomnień, toasty, komendy, Menedżer poświadczeń
  wd-core/                klient panelu: guard, client, parse, cutoff (+ testy na zanonimizowanych fixture'ach)
docs/research.md          mapa endpointów panelu i wyniki researchu
design/                   ikona (SVG) i skrypt renderujący PNG
```
