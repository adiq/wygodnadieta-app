# Wygodna Dieta - Przypominajka

Aplikacja na Windows, która pilnuje wyboru menu w [Wygodnej Diecie](https://www.wygodnadieta.pl) z wyprzedzeniem.
Działa w tle w zasobniku systemowym, przypomina przed terminem wyboru i pozwala wybierać dania (ze zdjęciami, kcal,
makro, alergenami i składem), oceniać to, co przyjechało, oraz przenosić dni dostawy - bez wchodzenia na stronę.

**[⬇ Pobierz najnowszy instalator (Windows)](https://github.com/adiq/wygodnadieta-app/releases/latest/download/WygodnaDietaPrzypominajka-instalator.exe)**
· [wszystkie wersje](https://github.com/adiq/wygodnadieta-app/releases)

> Nieoficjalne narzędzie. Korzysta z tego samego API co panel klienta na stronie (od wersji 0.2.1 - z nowego
> panelu uruchomionego w grudniu 2026).

## Co potrafi

- **Lista dni dostawy** z trzema wskaźnikami na każdy dzień:
  - **X/6 posiłków** z wybranym daniem,
  - **flaga serwera** (panel oznacza dzień jako „menu wybrane”),
  - **stan lokalny** (oglądane / zmieniane w aplikacji, „zostaw domyślne”).
- **Termin wyboru** prosto z panelu (także nietypowe terminy przed świętami) z odliczaniem.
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
- **Oceny dań** jak w panelu: gwiazdki 1-5 i uwagi do 200 znaków dla dań z dostawy
  (panel przyjmuje oceny przez kilka dni po dostawie).
- **Komunikaty** z panelu (np. zmiany dostaw przed świętami) i od autorów aplikacji: bez wyskakujących okienek,
  nowe sygnalizuje tylko pulsująca kropka przy dzwonku w oknie. Otwarcie listy gasi kropkę lokalnie;
  komunikat z panelu można też zamknąć w serwisie przyciskiem „Zamknij w panelu”.
- **Aktualizacje z GitHuba**: aplikacja sprawdza nowe wydania i po kliknięciu pobiera instalator, weryfikuje go
  i instaluje.
- **Praca w tle**: autostart z Windows (bez okna), zamknięcie okna chowa aplikację do zasobnika, ikona z czerwoną
  kropką, gdy coś czeka na wybór. Blisko terminu sprawdza panel co 30 min.
- **Automatyczne logowanie**: login i hasło w Menedżerze poświadczeń Windows; gdy sesja wygaśnie, aplikacja loguje się sama.
- Jasny i ciemny motyw zgodny z systemem.

## Bezpieczeństwo

Aplikacja **nie może** anulować zamówienia ani zmienić diety, adresu, preferencji czy koszyka.
Każde żądanie przechodzi przez `wd-core/src/guard.rs`:

1. **Allowlist** - dozwolone są wyłącznie: logowanie, odczyt zamówień, menu, ocen i komunikatów, wybór dania
   (`menu/selection`), przeniesienie jednego dnia (`sets/reschedule`: podgląd albo zapis bez zgody na dopłatę)
   ocena dania (`ratings/day`) i zamknięcie komunikatu (`notices/{id}/dismiss`, bez treści). Każdy zapis ma sprawdzaną treść: przechodzą tylko znane pola o poprawnym kształcie.
2. **Blocklist** słów w adresie i treści (`cancel`, `pay`, `address`, `sets/diet`, `cart`, `password`, …) - niezależna druga warstwa.
3. Przeniesienie dnia wymaga wcześniejszej symulacji tych samych dni; po operacji zamówienia są pobierane ponownie
   i porównywane (liczba zamówień, statusy, liczba dni, dni źródłowy/docelowy). Każda niezgodność **blokuje zapisy** do restartu.
4. Wybór dania jest weryfikowany ponownym odczytem menu, a ocena - ponownym odczytem dań z dostawy.
5. Zdjęcia dań też idą przez allowlistę (protokół `wdimg` w aplikacji, tylko obrazki z CDN serwisu), nie bezpośrednio z okna.

Testy (`cargo test` w `src-tauri/wd-core`) sprawdzają m.in., że zmiana diety, adresu, płatności, dodatków
i pozostałe niebezpieczne ścieżki są odrzucane.

## Instalacja

1. Pobierz [najnowszy instalator](https://github.com/adiq/wygodnadieta-app/releases/latest/download/WygodnaDietaPrzypominajka-instalator.exe)
   (link zawsze prowadzi do ostatniego wydania).
2. Uruchom pobrany plik. Windows może pokazać ostrzeżenie SmartScreen, bo instalator nie jest podpisany -
   wybierz „Więcej informacji” → „Uruchom mimo to”.
3. Przy pierwszym uruchomieniu podaj e-mail i hasło do panelu wygodnadieta.pl.

Kolejne wersje aplikacja proponuje sama (Ustawienia → Aktualizacje).

## Dane na dysku

Wszystko leży w katalogu konfiguracji aplikacji (`%APPDATA%\pl.wygodnareminder.app`):

| Plik | Co zawiera |
|---|---|
| `cache.json` | ostatnia lista zamówień i dni oraz okno wyboru - z tego aplikacja startuje, zanim odpowie panel |
| `menus/RRRR-MM-DD_zamówienie_produkt.json` | pełne menu dnia (wszystkie warianty), zapisywane przy każdym odświeżeniu, dopóki panel je zwraca |
| `mymenu.json` | dania z dostawy i oceny |
| `notices.json` | komunikaty z panelu i od autorów oraz to, które już widziałeś |
| `photos/` | zdjęcia dań i ikony atrybutów |
| `state.json`, `settings.json` | stan lokalny dni (oglądane, wysłane przypomnienia) i ustawienia |

Historia jest przycinana do liczby dni z ustawień (domyślnie 90; zdjęcia to ok. 3 MB na dzień).
Login, hasło i sesja są w Menedżerze poświadczeń Windows, nie w plikach.

## Aktualizacje

Aplikacja co 12 godzin pyta API GitHuba o najnowsze wydanie tego repozytorium. Gdy jest nowsze, pokazuje to
w oknie; po kliknięciu „Zainstaluj” pobiera instalator, sprawdza rozmiar i sumę SHA-256 podaną przez API,
uruchamia go i zamyka się. Nic nie instaluje się bez kliknięcia.

Zapytania idą bez logowania i wyłącznie do `api.github.com` (publiczne API, limit 60 zapytań na godzinę na adres IP).
Automatyczne sprawdzanie można wyłączyć w Ustawienia → Aktualizacje.

## Komunikaty od autorów

Aplikacja przy każdym odświeżeniu pobiera [`notices.json`](notices.json) z gałęzi `main` tego repozytorium
(`raw.githubusercontent.com`, bez logowania) i pokazuje wpisy przy dzwonku, obok komunikatów z panelu.
Działa to niezależnie od panelu, więc da się ostrzec użytkowników także wtedy, gdy serwis zmieni API
i aplikacja przestanie działać. Żeby dodać komunikat, dopisz wpis i wypchnij na `main` (GitHub odświeża plik w ok. 5 minut):

```json
{
  "notices": [
    {
      "id": "2026-12-20-nowy-panel",
      "title": "Zaktualizuj aplikację",
      "text": "Wersje do 0.2.0 przestały działać po zmianie panelu.\n\nZainstaluj najnowszą wersję.",
      "published_at": "2026-12-20T18:00:00+01:00",
      "max_version": "0.2.0"
    }
  ]
}
```

- `id` - stały i unikalny; po nim aplikacja pamięta, że komunikat był już widziany (zmiana `id` pokaże go ponownie).
- `text` - zwykły tekst (bez HTML i linków do kliknięcia), `\n\n` rozdziela akapity; do 4000 znaków, tytuł do 200.
- `min_version`, `max_version` - opcjonalny zakres wersji aplikacji (włącznie), których komunikat dotyczy.
- Wpis starszy niż 30 dni (wg `published_at`) nie jest już sygnalizowany jako nowy, np. po świeżej instalacji.
- Usunięcie wpisu z pliku usuwa go z aplikacji. Komunikaty obsługują wersje od 0.2.2.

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
WD_SESSION=<wartość ciasteczka wd_session> cargo run --example live_read
```

## Struktura

```
src/                      UI (SvelteKit SPA, Svelte 5)
  lib/components/         DayList, DayView, VariantCard, RatingStars, MoveDayDialog, SettingsPanel, LoginForm
  lib/api.ts              invoke() do Rusta albo mock w przeglądarce
src-tauri/
  src/                    zasobnik, harmonogram przypomnień, toasty, komendy, Menedżer poświadczeń,
                          archiwum na dysku (archive), aktualizacje (update)
  wd-core/                klient panelu: guard, client, parse (odpowiedzi JSON), cutoff; czysta logika: progi
                          przypomnień (schedule), składanie menu z dostawą (compose), wydania (release)
                          + testy na zanonimizowanych odpowiedziach API
docs/research.md          mapa endpointów panelu i wyniki researchu
design/                   ikona (SVG) i skrypt renderujący PNG
```

## Licencja

[MIT](LICENSE). Projekt nie jest powiązany z serwisem Wygodna Dieta.
