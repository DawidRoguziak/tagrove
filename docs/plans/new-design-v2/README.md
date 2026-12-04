# Nowy wygląd (design v2)

Status: zrealizowany 2026-12-04. Gałąź `feature/new-design-v2`. Samodzielny plan, nie epik portu GPUI.

Źródło projektu: `docs/design/` (do E0: `docs/new_design/`), czyli cztery pliki design systemu (`design-system-*.md`, palety w YAML), makiety HTML (galeria jasna i ciemna w czterech paletach, media detail, settings) i cztery logo (`logo-*.svg`). Makiety używają Tailwinda z CDN, fontów Google i zdjęć z `googleusercontent`. Wiążą tylko wartości (kolory, miary, fonty, promienie), a nie zachowanie. **Źródło wygrywa z makietą** tam, gdzie makieta czegoś nie pokazuje: wtedy zostaje dzisiejsza funkcja w nowym stylu.

Przed startem przeczytaj `CLAUDE.md`, `docs/frontend/gpui-architecture.md` (zwłaszcza „Traps of the pinned GPUI”), ADR 0047 (statyczne instancje fontów), ADR 0070 (wyspa i zaokrąglone okno) oraz `docs/subsystems/search-tags-and-media-groups.md` (gramatyka, szkic i zastosowany filtr).

## Cel

1. **Nowy system wizualny** w całej aplikacji: role kolorów w stylu Material 3 (powierzchnie tonalne, `on-*`, `outline`, kontenery), promienie 6/12/16/24 i pigułki, odstępy w siatce 4/8 px, ruch 120/220/150 ms.
2. **Cztery palety do wyboru**, każda jasna i ciemna: **Indigo + Amber** (domyślna), **GitHub Primer**, **Obsidian OLED**, **Teal Coral**. Wybór w Ustawieniach → Wygląd (tryb × paleta). Logo w aplikacji zmienia się z paletą.
3. **Fonty**: Sora (nagłówki, nazwa aplikacji), Plus Jakarta Sans (interfejs), JetBrains Mono (ścieżki, wymiary, liczniki, skróty).
4. **Nowy wygląd ekranów**: galeria (wyspa, pasek narzędzi, kafle), ustawienia (karta nagłówka, lewa nawigacja, karty sekcji), lightbox (modal w nowym stylu), wspólne kontrolki, modale, dok zbiorczy, lista tagów.
5. **Jedno nowe zachowanie: chipy w wyszukiwarce.** Ukończone tokeny zapytania rysują się jako pigułki z ×, a zanegowany tag na kolor błędu.

## Decyzje użytkownika (2026-12-04)

| # | Pytanie | Decyzja |
| --- | --- | --- |
| U1 | Paleta | Wszystkie cztery do wyboru; logo podąża za paletą. |
| U2 | Nowe zachowania z makiet | Tylko chipy w wyszukiwarce. **Poza zakresem:** przyciski Odśwież, jasny/ciemny i „Untagged” w nagłówku, serduszko ulubionego na kaflu, liczniki użyć przy podpowiedziach tagów, „Indexed … ago” w lightboxie. |
| U3 | Lightbox | Zostaje modalem z dzisiejszym zachowaniem (zoom/pan, chowany panel, zanikające kontrolki, wideo); zmienia się tylko wygląd. |
| U4 | Rozmiar kafli | Suwak zostaje płynny (140–340 px); nowy wygląd, odstęp 16 px, promień kafla 16 px, bez limitu szerokości siatki. |

## Decyzje (zatwierdzone 2026-12-04; D9, D11 i D15 potwierdzone wprost)

| # | Pytanie | Propozycja | Uzasadnienie |
| --- | --- | --- | --- |
| D1 | Model tokenów | Nowa struktura ról `ThemeColors` nazwanych jak w design systemie: `primary`, `on_primary`, `primary_container`, `on_primary_container`, to samo dla `secondary`, `tertiary` i `error`; `surface`, `surface_dim`, `surface_bright`, `surface_container_{lowest,low,base,high,highest}`, `on_surface`, `on_surface_variant`, `surface_variant`, `outline`, `outline_variant`, `inverse_*`, plus wspólne `accent` (ulubione), `success`, `warning`. Stare pola daisyUI (`base_100`, `text_muted`, `border_soft`, …) znikają po migracji (E9). | Dzisiejsze nazwy opisują zamrożony arkusz Solid, którego już nie ma (ADR 0059–0061). Nowy projekt mówi rolami M3, więc tłumaczenie nazw przy każdej zmianie byłoby źródłem błędów. |
| D2 | Migracja bez „wielkiego wybuchu” | E1 dodaje role i **wylicza z nich stare pola** (jedna tabela mapowania w `theme/tokens.rs`, np. `base_100 → surface_container_lowest`, `text_muted → on_surface_variant`, `border_soft → outline_variant`). Cała aplikacja od razu dostaje nowe kolory, a potem etapy ekranów przechodzą na nazwy ról. E9 usuwa stare pola. | Każdy commit się buduje, a testy okien pozostają zielone. Około 180 odwołań w adapterze i około 200 w modułach „looks” klienta (`controls/button.rs`, `text/visuals.rs`, …) zmienia się po kawałku. |
| D3 | Źródło prawdy palet | Bloki YAML z plików design systemu są kanoniczne. Test klienta czyta je przez `include_str!` i porównuje z `tokens.rs` (4 palety × 2 tryby, każda rola). `parity_tests.rs` (zamrożony `styles.css`) zastępuje ten test i nowa tabela typografii, promieni i ruchu. | Dokument i kod nie mogą się rozjechać; dzisiejsza „parity” chroni stan, który porzucamy. |
| D4 | Miejsce plików projektu | Nieśledzony folder `docs/new_design/` przenosimy do `docs/design/`: `design-system-{indigo,primer,obsidian,teal-coral}.md`, `logo-*.svg` i `mockups/<ekran>.html`. **Przed pierwszym commitem**: prywatne ścieżki w makietach (settings, media detail) zamieniamy na syntetyczne (`/media/library/gifs`), a zdjęcia z `googleusercontent` na puste kafle (zostaje tylko `alt`). Odsyłacze do Tailwind CDN i Google Fonts zostają; makieta nie jest częścią aplikacji. | Repozytorium jest publiczne (CLAUDE.md, „Hard rules”). Makieta ustawień zawierała prywatną ścieżkę katalogu domowego. |
| D5 | Wybór palety: preferencja | `ui-preferences.json` dostaje klucz `palette` (`indigo`, `primer`, `obsidian`, `teal-coral`). Brak klucza albo nieznana wartość oznacza `indigo`, tak jak dziś `theme_or_default`. Klucz `theme` (`light`/`dark`, domyślnie ciemny) zostaje bez zmian. `ThemeName` zostaje; dochodzi `Palette` i `ThemeTokens::for(palette, mode)` jako `const` dla 8 zestawów. Bez śledzenia motywu systemu. | Addytywna zmiana pliku preferencji, bez migracji; stary plik otwiera się na palecie Indigo. |
| D6 | Wygląd → wybór | Sekcja Wygląd z makiety: dwie karty trybu (Jasny/Ciemny, podgląd 96 px, obramowanie 2 px i `check_circle`), a pod nimi rząd czterech kart palety (logo palety, trzy próbki koloru, nazwa). Obie grupy to osobne grupy radiowe obsługiwane klawiaturą, jak dziś `NextTheme`/`PreviousTheme`. Podglądy rysowane z tokenów, nie z kolorów wpisanych w kod (`settings/layout.rs:136`). | Makieta pokazuje tylko tryb; paleta to decyzja U1. |
| D7 | Fonty | Sora i Plus Jakarta Sans (OFL, zmienne TTF z repozytoriów Google Fonts) jako źródła w `assets/fonts/` plus statyczne instancje `gpui:fonts` (ADR 0047). Wagi: Plus Jakarta Sans 500/600/700, Sora 600, JetBrains Mono 500/600. `TYPOGRAPHY` dostaje trzecią rodzinę `display`. Inter usuwamy (pliki, OFL, notices). **Pierwszy krok E2:** sprawdzić, że domyślna instancja obu zmiennych plików ma wagę 400; jeśli nie, dochodzi też statyczna instancja 400. `letterSpacing` z design systemu pomijamy, bo GPUI go nie ma (`gpui-architecture.md`). | Zgodnie z ADR 0047 przypięty GPUI rysuje plik zmienny tylko w instancji domyślnej. |
| D8 | Skala typografii | Gęstość zostaje: tekst bazowy 13 px (`body-sm` 13/18); etykiety 12/16 i 600 (`label-md`) oraz 11/14 (`label-sm`, odznaki); `label-lg` i `body-md` 14/20; tytuły 16/24 i 600 (`title-md`); nagłówki sekcji Sora 20/28; nagłówek strony Sora 24/32; mono 12/16 i 500. Liczby (liczniki, wymiary, rozmiary) zawsze w mono. | Makieta używa `body-md` 14 rzadko. Interfejs dla dużych bibliotek zostaje zwarty. |
| D9 | Ikony | Zestaw zostaje własny (SVG 24, obrys 1,8, `client/icons.rs`). Dorysowujemy w tym samym stylu brakujące: `folder-open`, `folder-plus` (Choose folder), `swap` (Import/Export), `duplicates` (filter_none), `trash-x` (Danger zone), `chevron-up/down` (Information), `grid` (Tile size), `checklist` (Bulk actions), `refresh` (generowanie UUID, reset zoomu). Material Symbols odrzucone. | Spójny obrys z resztą ikon i bez nowej licencji (Apache-2.0) w notices. Makieta wskazuje znaczenie ikony, nie jej kształt. |
| D10 | Logo | Cztery SVG z `docs/design/` trafiają do `assets/logo/`; `ui/logo.rs` wybiera plik według palety. Ikona programu w pakietach (`packaging/linux/icons/*.png`, `Icon=tagrove`) to **logo Indigo**; PNG 16–512 renderujemy raz komendą opisaną w `setup-and-build.md` (`rsvg-convert`), bez nowego skryptu w buildzie. | Ikona w launcherze nie może zależeć od preferencji w profilu. |
| D11 | Wyspa galerii | Wartości z makiety: promień 16, `px 16`, `py 8`, odstęp rzędów 4, linia między rzędami `outline_variant`, nieprzezroczyste tło `surface_container` (ciemny) albo `surface_container_lowest` (jasny), cień `shadow-xl` w ciemnym i `shadow-lg` w jasnym. **Szerokość max 1024 px, wyśrodkowana**; w węższym oknie zostaje reguła ADR 0070 (wewnątrz kolumn kafli). Przyciski okna zostają na końcu pierwszego rzędu, za przyciskiem ustawień, w grupie-pigułce jak klaster narzędzi z makiety (p 2, gap 4, 28 px okrągłe). | Brak rozmycia tła w GPUI (ADR 0070, D10). Odświeżenie i przełącznik motywu z makiety są poza zakresem (U2), więc w klastrze zostają ustawienia i przyciski okna. |
| D12 | Pasek narzędzi | Segment All/Images/GIF/Video: kontener o promieniu 12, zakładki o promieniu 6, aktywna `primary`/`on_primary`. Favorites jako pigułka z ikoną i tekstem (dziś sama ikona). Licznik bez tła chipa, kropka 6 px w kolorze `accent`, mono. Bulk actions jako pigułka wtórna z ikoną `checklist`. Tile size: ikona `grid`, etykieta, suwak 96 px bez `border-l`. Przycisk listy tagów zostaje (nie ma go w makiecie) jako pigułka z ikoną `tag` przed Favorites. | Zachowanie bez zmian; „Untagged” poza zakresem (U2). |
| D13 | Kafle | Promień 16, odstęp 16 (`gallery/geometry.rs` GAP 12 → 16), tło `surface_container`, 1 px `outline_variant`, przy hoverze obrys `primary` w 120 ms; **bez powiększenia 1.02** (każdy hover powodowałby nowy raster miniatury). Odznaki GIF/VIDEO: pigułki 11/14 i 600, wielkie litery, wcięte o 10 px; GIF na `primary_container`, VIDEO na `secondary_container`. Zaznaczenie: pierścień 2 px `primary` i znacznik w `primary`. Tła grup mediów: `primary` z alfą 16% i krawędzią `outline`. Siatka ma boczny odstęp 24 px (dziś 20/34; prawy nadal mieści oś czasu). | Makieta plus to, czego makieta nie pokazuje (zaznaczenie, grupy, ładowanie), wyprowadzone z ról. |
| D14 | Chipy w wyszukiwarce: model | Chip to **ukończony token szkicu**, czyli token, po którym stoi już spacja. Rozbiór robi istniejący `search/tokens.rs`, więc literały w cudzysłowie i `-tag` działają jak dziś. Niedokończony ostatni token zostaje tekstem w polu. Operatory `tags`, `tags:N` i `gN:` też są chipem (neutralnym, mono), a reguła „musi być jedyny” nie zmienia się: walidacja jak dziś. Szkic i zastosowany filtr pozostają rozdzielone (`.claude/rules/search-tags.md`). | Chipy to widok tego samego tekstu szkicu, nie nowy stan, więc gramatyka, podpowiedzi, Ctrl+K i walidacja się nie zmieniają. |
| D15 | Chipy: edycja | × na chipie usuwa token ze szkicu **i od razu wysyła** (jeden submit, jak dziś Enter). Backspace na początku pustego pola przenosi ostatni chip z powrotem do edycji jako tekst (bez wysyłania). Klik w chip niczego nie robi poza ustawieniem fokusu pola. Wybór podpowiedzi zamienia ostatni token w chip i nie wysyła (jak dziś). Strzałki w lewo i w prawo nie wchodzą w chipy. | Usunięcie filtra to częsta akcja „jednym kliknięciem”. Backspace jako cofnięcie do edycji to znany wzorzec pól tokenowych. |
| D16 | Chipy: widok | Pole przestaje być jednym `TextInput` z tekstem w mono: wiersz `[ikona][chipy…][TextInput dla reszty][Ctrl K][Search]`, chipy się nie zawijają; przy przepełnieniu przewijają się w poziomie do kursora (ostatnie widoczne). Chip: pigułka, `pl 8 pr 4 py 2`, 11/14 i 600, × 14 px. Zwykły chip na `surface_container_high`, zanegowany na `error_container`/`on_error_container`. Nazwy dostępności: `search.removeToken` z nazwą tagu (nowy klucz w 11 lokalach); × nie ma tooltipa (stała lista `TOOLTIP_SITES`, ADR o tooltipach). | Makieta; wysokość wyspy się nie zmienia. |
| D17 | Ustawienia | Karta nagłówka z makiety (promień 16, `px 24 py 16`, Back jako pigułka, logo 28, tytuł Sora 24, podtytuł 13) w miejscu dzisiejszej wyspy ustawień; **przyciski okna i powierzchnia przeciągania zostają** (makieta ich nie ma). Nawigacja: pudełko o promieniu 16 na `surface_container_low`, linki o promieniu 12 (`px 14 py 10`, 14/600, ikony 18), aktywny `primary` z alfą 10%, bez krawędzi; Danger zone zawsze w kolorze `error`. Nawigacja zostaje stała (nie przewija się) i działa jak scroll-spy. Karty sekcji: promień 16, padding 24, gap 16, tytuł Sora 20/28. Rząd ścieżki skanowania z makiety (padding 12, promień 12, kafel folderu 36 `primary` z alfą 10%, ścieżka mono 12, przełącznik 36 × 20, Rescan jako pigułka ghost, Remove na `error_container`). Stopka: chipy `ffmpeg`/`ffprobe` z kropką `success` albo `error` dla „not available”, a obok pigułki Render thumbnails / Rescan all / Retry failed (+ Stop w czasie renderu). Opisy operacji jako tekst 13 px pod stopką. Sekcje bez makiety (Language, Import/Export, Duplicate manager, Danger zone, About) dostają ten sam szkielet karty i wiersza; Danger zone to karta z obrysem `error` i tłem `error_container` z alfą 30%. | Makieta pokazuje 2 z 7 sekcji. Wszystkie dzisiejsze funkcje (statusy, „Show more”, potwierdzenia, combobox języka, teksty prawne) zostają. |
| D18 | Tekst interfejsu | Bez zmian treści poza nowymi elementami (`search.removeToken`, nazwy palet w `settings.palette.*`, etykieta „Palette”). Makietowe „Scan on startup” i „Light theme” to nie decyzja: zostaje dzisiejsza treść. | Mniej zmian w 11 lokalach, testach okien i krokach sterownika. |
| D19 | Lightbox | Modal zostaje (U3). Rama okna: promień 16, tło sceny `surface_container_lowest`. Panel boczny: szerokość 360, padding 24, gap 24, nagłówki sekcji 14/600, nazwa pliku 16/600; pola o promieniu 12, wysokość 36; Apply jako pełna pigułka `primary`. Chipy tagów: pigułki `surface_variant` w Plus Jakarta 12/600 (dziś mono w kolorze `primary_text`), wspólne z dokiem zbiorczym (`TagEditor`). Information: chevron zamiast „+/−”, siatka 100 px / reszta, wartości w mono; dalej domyślnie zwinięte. Pasek akcji: pigułka, przyciski 36, pionowe separatory, ulubione wypełnione `accent`, odznaka typu (IMAGE/GIF/VIDEO), usuwanie w `error`. Pasek wideo i jego przyciski z ról zamiast wpisanego zielonego (`lightbox/video/controls.rs:40-78`). Ruch lightboxa zostaje 75/50 ms. | Wygląd z makiety, zachowanie z dziś. |
| D20 | Ruch | `MOTION`: feedback 120 ms (ease-out), wejście 220 ms `cubic-bezier(0.2,0,0,1)`, wyjście 150 ms `cubic-bezier(0.3,0,1,1)`; `Motion` dostaje osobną krzywą wyjścia. Lightbox bez zmian (D19). | Design system, „Motion”. |
| D22 | Kontrast ulubionego | W jasnym trybie wspólny `accent` ma za mały kontrast jako samodzielna ikona (Indigo: 2,05:1 na `surface`). Samodzielne ikony i tekst ulubionego w jasnym trybie biorą `secondary` palety; `accent` zostaje jako wypełnienie, gdy ikona leży na własnym tle (odznaka, pigułka) albo w ciemnym trybie. | Wynik testu kontrastu z E1 (WCAG 3:1 dla grafiki). |
| D21 | ADR | **ADR 0071**: system wizualny v2: role M3 zamiast zamrożonej zgodności z `styles.css`, cztery palety × dwa tryby, preferencja `palette`, YAML jako źródło prawdy, Sora + Plus Jakarta Sans zamiast Inter (aktualizacja odsyłaczy w ADR 0047 przez nowy ADR, nie przez przepisanie). **ADR 0072**: chipy w wyszukiwarce jako widok szkicu (D14–D16). Tabela różnic względem Tauri w `gpui-architecture.md` dostaje wpis „wygląd v2”. | Zmienia kontrakt tokenów, testowaną zgodność, pakowane fonty i licencje (notices) oraz zachowanie pola wyszukiwania. |

## Stan dziś (skrót)

- Tokeny: `client/src/theme.rs` (40 pól `ThemeColors` w nazwach daisyUI, `ThemeName` Light/Dark, domyślnie ciemny), wartości `theme/tokens.rs` (szmaragd `#10b981`/`#087f5b`), `RADII` 4–8 px, `MOTION` 100/150/100. `theme/parity_tests.rs` przypina je do zamrożonego `styles.css`.
- Preferencja: `{"theme": …}` w `ui-preferences.json` (`prefs.rs`, `prefs/file_store.rs`). Przełącznik jest tylko w Ustawieniach → Wygląd (`views/settings.rs:1474`); podglądy mają kolory wpisane w `settings/layout.rs:136`.
- Kolory wpisane poza tokenami: `lightbox/video/controls.rs:40-78` (szmaragd), `lightbox/layout.rs:63,65,193`, `controls/chip.rs:33` (GIF/VIDEO), `controls/scrollbar.rs:434`, `settings/layout.rs:136,155`.
- Fonty: Inter i JetBrains Mono, zmienne plus statyczne instancje (`ui/fonts.rs`, `scripts/gpui-font-instances.py`, `assets/fonts/instances.json`), `packaging/linux/notices.py`, test `tests/process/fonts.rs` (dwie rodziny, UPM 2048 Intera).
- Logo: `assets/tagrove.svg` (szmaragd), `ui/logo.rs`, 28 px w galerii i ustawieniach; ikony pakietów to PNG bez narzędzia do odtworzenia.
- Ikony: własne SVG (22 plus 7 wideo), `client/icons.rs`, `ui/assets.rs`.
- Ekrany: galeria `views/gallery.rs`, `gallery/grid.rs`, `search.rs`, miary `client/shell.rs`, `gallery/layout.rs`, `search/layout.rs`; ustawienia `views/settings.rs` i `settings/*`, miary `client/settings/layout.rs` (134 stałych); lightbox `views/lightbox*`, `client/lightbox/layout.rs`; plansza `views/kit.rs` (wszystkie kontrolki w obu trybach).

## Postęp

- E0, E1: zrobione (2026-12-04).
- E2: zrobione (2026-12-04); instancje z fontTools 4.67.0, Plus Jakarta Sans i Sora z google/fonts `4662aa0`.
- E3: zrobione (2026-12-04); 9 nowych ikon (zamiast `refresh` używamy istniejącego `reset`), logo według palety, ikony pakietów z logo Indigo.
- E4: zrobione (2026-12-04); wygląd kontrolek z ról (`controls/*`, `text/visuals.rs`, nowy `controls/dialog.rs`), tło pola w ciemnym trybie `surface_container` jak w makietach, kolor ulubionego `ThemeTokens::favorite_ink` (D22), plansza `kit` z przełącznikiem palety, osiągalna przez `gpui:control start --scenario kit`.
- E5: zrobione (2026-12-04); wyspa galerii (max 1024 px, wyśrodkowana, `ThemeTokens::island_fill`/`island_shadow`), pasek narzędzi w grupach z cienkimi separatorami, kafle 16/16, siatka 24 px z obu stron (oś czasu przesunięta na `right 14`, pasek pozycji 8 px), dok zbiorczy i lista tagów z ról, alert info jako `primary` 12 % z krawędzią 40 %. Pas przeciągania nad wyspą obejmuje całą szerokość kolumn kafli. Testy portowane z Solid liczą siatkę z odstępem 12 przez `VirtualGrid::with_gap`.
- E6: zrobione (2026-12-04); ADR 0072. Chipy, które się nie mieszczą, są ucinane z lewej (bez przewijania; ADR 0049), niedokończony cudzysłów kończy chipy, `gN:` staje się chipem dopiero po spacji.
- E7: zrobione (2026-12-04); karta nagłówka i strona max 1152 px wyśrodkowane (`settings::layout::columns`), margines przewijania 124 px (nagłówek 84 px + 16 + 24), linia scroll-spy 24 px pod nim; karty trybu i palety jako dwie grupy radiowe (`NextPalette`/`PreviousPalette`), klucze `settings.palette.{label,ariaLabel,indigo,primer,obsidian,tealCoral}` (`settings.palette` nie może być jednocześnie tekstem i obiektem w JSON), karty palety jako cele `button:settings.palette.<nazwa>` sterownika, fakt `palette` w sondzie stanu. Tinty `primary` 10 % (jasny) / 15 % (ciemny) jak w makiecie; Rescan/Remove 28 px.
- E8: zrobione (2026-12-04); lightbox w nowym wyglądzie bez zmian zachowania. Rama o promieniu 16, której własne tło jest tłem sceny (kolumna i scena bez tła, panel zaokrągla rogi przy krawędzi okna dialogu, ADR 0070); w trybie jasnym scena `surface_container_low`, a panel `surface` (jak `main`/`aside` makiety), w ciemnym `surface_container_lowest` i `surface_container_low`. Panel 360 px, padding i odstępy 24, poniżej 640 px 16/12 (szuflada 320 × 360 mieści całe potwierdzenie usunięcia, które teraz kurczy się i przewija). Chipy `TagEditor` wspólne z dokiem. Pasek akcji: pigułka z `island_fill`/`island_shadow`, kompaktowy pasek jako karta o promieniu 16. Pasek wideo z ról trybu ciemnego palety (`style::foreground`, `style::slider` itd.), menu szybkości jak lista podpowiedzi. `Button::fill` dla przycisków pływających nad sceną.
- E9: zrobione (2026-12-04); usunięte `ThemeColors` (pola daisyUI, `derive_colors`, `css_entries`/`by_css_name`/`color_token`, `Shadows::css_entries`) i stare nazwy `RADII`; ostatnie odwołania (rama okna w `views/shell.rs`, testy) czytają role albo `ThemeTokens::island_fill`, bez zmiany pikseli. Test kontrastu zamiast starych par sprawdza `primary` na `surface`, kartach i `surface_container_high` oraz `on_surface_variant` na kartach. ADR 0071, wpis w tabeli różnic `gpui-architecture.md`, przegląd dokumentów (m.in. pasek wideo w `lightbox.md`).

### Odstępstwa od planu

- E1: `ThemeTokens::of(palette, mode)` zamiast `for` (słowo kluczowe); role w osobnej strukturze `ColorRoles` (`tokens.roles`), a nie w nowym `ThemeColors`.
- E3: zamiast nowej ikony `refresh` istniejący `reset`.
- E4: tło pola w ciemnym trybie `surface_container` (jak w makietach), nie `surface_container_lowest`.
- E5: oś czasu przesunięta na `right 14`, pasek pozycji 8 px; testy portowane z Solid liczą siatkę z odstępem 12 (`VirtualGrid::with_gap`).
- E6: chipy, które się nie mieszczą, są ucinane z lewej zamiast przewijania (ADR 0049); niedokończony cudzysłów kończy chipy, `gN:` staje się chipem dopiero po spacji.
- E7: klucze `settings.palette.{label,ariaLabel,…}` zamiast `settings.palette` (JSON nie pozwala na tekst i obiekt pod jednym kluczem); Rescan/Remove 28 px.
- E8: w trybie jasnym scena `surface_container_low`, a panel `surface` (jak w makiecie); poniżej 640 px odstępy 16/12; potwierdzenie usunięcia kurczy się i przewija.
- E5, poprawka po przeglądzie (2026-12-04): wyspa galerii ma limit 1536 px (1024 × 1,5); kontrolki zostają tej samej wielkości, a dodatkowa szerokość idzie w odstępy między grupami. Pas przeciągania rusza okno dopiero po 4 px ruchu z wciśniętym przyciskiem (`window_chrome::DRAG_THRESHOLD`), więc drżący dwuklik na nagłówku maksymalizuje okno. Pusta przestrzeń po obu stronach pola wyszukiwania też jest powierzchnią przeciągania (przeciąganie okna i dwuklik); press zatrzymuje tylko samo pole. Licznik „wyczyść zaznaczenie” w doku przy najechaniu: `error_container` z `on_error_container` dla liczby i krzyżyka.
- E5, poprawka po przeglądzie (2026-12-04): licznik elementów („• N items”) i separator przed nim zniknęły z paska narzędzi wyspy, razem z `shell::item_count`, `count_chip` i kluczem `workspace.itemCount` w 11 lokalach.
- E5, poprawka po przeglądzie (2026-12-04): pole wyszukiwania ma limit 1152 px (dwa razy `max-w-xl`) i wypełnia miejsce między nazwą a klastrem przycisków; przeciąganie okna i dwuklik działają w całej górnej części wyspy poza polem i przyciskami (nazwa, odstępy, padding wyspy u góry i po bokach aż do linii) oraz w pasku nad wyspą; dolny rząd narzędzi okna nie rusza.
- E8, poprawka po przeglądzie (2026-12-04): w panelu lightboxa Information stoi na dole panelu (`mt-auto` z makiety), a chipy tagów są osobnym wierszem nad polem 36 px (sekcja Tagging z makiety bez liczników). Dok zbiorczy zostaje z chipami i polem w jednej ramce.
- D22 (kolor ulubionego w trybie jasnym) dopisane w trakcie, po teście kontrastu z E1.
- Typografia: stare nazwy Tailwinda w `TYPOGRAPHY` (`xs`…`xxl`, `h1_size`, `h2_size`) zostają; E9 usunął tylko stare kolory i promienie.

## Zakres i etapy

Każdy etap to osobny commit (albo kilka), po którym `bun run test:rust` przechodzi, a aplikacja działa. Etapy E5–E8 można robić w dowolnej kolejności po E4.

### E0. Pliki projektu i prywatność

- Przeniesienie z `docs/new_design/` do `docs/design/` (D4) z nowymi nazwami; ścieżki zanonimizowane, zdjęcia usunięte. `docs/design/README.md`: co jest kanoniczne (YAML palet, miary z design systemu), a co ilustracją (HTML).
- Sprawdzenie: w `docs/design` nie ma ścieżek katalogu domowego ani adresów `googleusercontent`, a `bun run privacy:check` przechodzi.

### E1. Tokeny v2 i palety (klient)

- `theme.rs`: `Palette` (`Indigo`, `Primer`, `Obsidian`, `TealCoral`, z `css_name`/`from_css_name`), nowe `ThemeColors` z rolami (D1), `ThemeTokens::for(palette, mode)`, 8 stałych zestawów w `tokens.rs`. Stare pola wyliczane z ról (D2), z tabelą mapowania w komentarzu.
- `Radii` → `sm 6`, `md 12`, `lg 16`, `xl 24`, `full`; stare nazwy (`control`, `panel`, …) jako aliasy do czasu E9. `Shadows` z design systemu (jasny: ambient `0 8 24 -4 / 8%`; ciemny: głównie obrysy). `MOTION` (D20).
- `prefs.rs`: `palette_or_default()`, zapis klucza `palette` (D5). `runtime.rs`: `RuntimeInput::SetPalette`, publikacja razem z motywem; adapter `ui/theme.rs`: `ActiveTheme` trzyma `(palette, mode)`.
- Kolory wpisane w kod (lista ze „Stanu dziś”) przechodzą na role.
- Testy: nowy `theme/design_yaml_tests.rs` (D3) zamiast `parity_tests.rs`; prefs: odczyt bez klucza, nieznana wartość, zapis i odczyt; runtime: `SetPalette` zapisuje i publikuje. Testy okien, które przypinają stare kolory (`controls/scrollbar.rs:641`, `chip.rs:78`, `lightbox/layout.rs:309`), dostają wartości z ról.

### E2. Fonty

- Sprawdzenie domyślnej instancji (D7), potem źródła i OFL w `assets/fonts/`, `INSTANCES`/`LICENSES` w `scripts/gpui-font-instances.py`, `bun run gpui:fonts` (fontTools 4.67.0), `instances.json` i README; usunięcie Intera.
- `ui/fonts.rs`: trzy rodziny (`SANS`, `DISPLAY`, `MONO`), `STATIC_FACES`; `TYPOGRAPHY` z rodziną `display` i skalą D8; `ui/theme.rs::app_root` z nowym fontem bazowym.
- `tests/process/fonts.rs` (trzy rodziny, UPM każdej), testy jednostkowe `fonts.rs`, `packaging/linux/notices.py` z docstringiem, `packaging/tests/test_packaging.py` i skrypty pakietów, które wymieniają pliki fontów.
- Dokumenty: `setup-and-build.md`, `linux-packaging.md` (fragment o systemowym Interze), `assets/fonts/README.md`.

### E3. Ikony i logo

- Nowe SVG (D9) w `assets/icons/`, wpisy w `IconName`, `ui/assets.rs`; plansza ikon w `kit`.
- `assets/logo/{indigo,primer,obsidian,teal-coral}.svg`, `ui/logo.rs` według palety; `assets/tagrove.svg` znika albo staje się kopią Indigo, jeśli coś poza aplikacją go potrzebuje (sprawdzić `rg tagrove.svg`).
- PNG ikon pakietów z logo Indigo (D10); `test_packaging.py` sprawdza rozmiary, więc nazwy plików zostają.

### E4. Wspólne kontrolki

- Moduły „looks” klienta: `controls/button.rs` (pigułki; warianty primary, secondary z obrysem, ghost, danger na `error_container`, icon 28/32/36), `controls/segmented.rs` (12/6, D12), `controls/chip.rs`, `text/visuals.rs` (pole: promień 12, obrys `outline_variant`, fokus 2 px `primary`), przełącznik 36 × 20, `controls/slider.rs`, `controls/tooltip.rs` (`inverse_surface`), `controls/alert.rs`, nakładkowy scrollbar, pierścień fokusu (ADR 0056, kolor `primary`).
- Adapter: `ui/*` czyta nowe looks; modale (`ui/modal.rs`): promień 24, `surface_container_low`, tło przyciemnienia z `scrim`.
- `views/kit.rs`: plansza dostaje przełącznik palety (wszystkie 4 × 2), a test okna `tests/views/kit.rs` renderuje każdą kombinację.

### E5. Galeria

- Wyspa (D11), pasek narzędzi (D12), kafle i odznaki (D13), stany puste, baner błędu, stopka statusu, oś czasu i pasek pozycji z ról.
- `client/shell.rs` (moduł `island` i miary rzędów), `gallery/layout.rs`, `gallery/geometry.rs` (GAP 16), `views/gallery.rs`, `gallery/grid.rs`, `gallery/selection.rs`, `gallery/position.rs`; dok zbiorczy (`views/bulk_dock.rs`, `bulk/layout.rs`) jako pływająca pigułka-wyspa w tym samym stylu; modal listy tagów (`views/tag_list.rs`, `search/tag_list/layout.rs`).
- Testy: `virtual_grid` i `gallery/geometry` (odstęp 16, szerokość wyspy z limitem 1024 i reguła wąskiego okna), testy okien galerii, które mierzą wyspę i kafle.

### E6. Chipy w wyszukiwarce

- Klient: `search/chips.rs` (czysta funkcja: szkic → `Vec<Chip { range, label, kind: Tag | NegatedTag | Operator }>` plus pozostały tekst), `search/model.rs` (`remove_chip(i)` jako edycja szkicu plus submit, `unchip_last()`), testy jednostkowe: literały w cudzysłowie, `-"tags"`, niedokończony cudzysłów, operator solo, Unicode, podwójne spacje.
- Adapter: `views/search.rs`: wiersz chipów, `TextInput` na resztę, Backspace na początku, przewijanie w poziomie, × z nazwą dostępności. Podpowiedzi liczą pozycję kotwicy od pola tekstu, nie od całej pigułki.
- Lokale: `search.removeToken` w 11 plikach (`bun run locale:check`).
- Testy okien: wpisanie `cat -dog ` daje dwa chipy (drugi zanegowany), × wysyła i aktualizuje wynik, Backspace cofa chip do tekstu, operator solo nadal pokazuje walidację. Sterownik E2E: kroki i cele `@search-chip-*` w `e2e/gpui/`, przepisy `verify-mediatagger`.
- Dokumenty: `search-tags-and-media-groups.md` (sekcja o polu wyszukiwania), ADR 0072.

### E7. Ustawienia

- Karta nagłówka, nawigacja, karty sekcji, rząd ścieżki, stopka skanowania, Wygląd z wyborem palety (D6, D17); reszta sekcji w tym samym szkielecie.
- `client/settings/layout.rs` (miary), `settings/navigation.rs` (ikony linków: `folder-open`, `palette`, `languages`, `swap`, `duplicates`, `trash-x`, `info`), `views/settings.rs`, `settings/import_export.rs`, `settings/duplicates.rs` (resolver: promienie i pigułki).
- Lokale: `settings.palette`, `settings.palette.{indigo,primer,obsidian,tealCoral}`.
- Testy okien ustawień (`*_window`): grupa radiowa palety klawiaturą, zapis preferencji, przełączenie odświeża całe okno; scroll-spy nadal zaznacza właściwy link.

### E8. Lightbox

- D19: `client/lightbox/layout.rs`, `views/lightbox.rs`, `lightbox/stage.rs` (pasek akcji), `lightbox/sidebar.rs`, `views/tag_editor.rs` (chipy, wspólne z dokiem), `lightbox/video.rs` i `lightbox/video/controls.rs`.
- Testy okien lightboxa (`lightbox_render` i inne): szerokość panelu 360, pasek akcji, Information z chevronem.

### E9. Sprzątanie i weryfikacja

- Usunięcie starych pól `ThemeColors` i aliasów `RADII` (D2); `rg` nie znajduje `base_100`, `text_muted`, `border_soft` itp.
- Dokumenty: `gpui-architecture.md` (tokeny, fonty, tabela różnic), `system-overview.md` (motyw, logo), `testing.md` (nowe testy, plansza `kit`), `setup-and-build.md`, `linux-packaging.md`, ADR 0071 i 0072 w `docs/adr/README.md`, `.claude/rules/gpui-port.md`, jeśli wspomina coś nieaktualnego.
- `bun run test:all` (z `test:e2e:gpui`), sesja `gpui:control` ze zrzutami: galeria, ustawienia i lightbox w 4 paletach × 2 trybach, porównane z makietami. Ręczny przegląd na prawdziwym pulpicie (rogi okna, cień, fonty), wg listy w `testing.md`.

## Poza zakresem

Przyciski Odśwież i jasny/ciemny w nagłówku, filtr „Untagged”, serduszko ulubionego na kaflu, liczniki użyć tagów, „Indexed … ago”, lightbox jako pełne okno, suwak w 5 krokach, limit szerokości siatki 1600 px, powiększenie kafla przy hoverze, rozmycie tła wyspy, śledzenie motywu systemu, `letterSpacing`. Każde z nich to osobny plan.

## Ryzyka

- **Kontrast palet.** Obsidian OLED w trybie jasnym i Teal Coral mają mało sprawdzone pary tekst/tło na `surface_container_*`. Test E1 liczy kontrast WCAG dla par `on_surface`/`surface_container_*` i `on_primary`/`primary` (≥ 4,5:1) i wskazuje role do poprawy przed E5.
- **Rozmiar binarki.** Zmierzone w E2: osadzone fonty spadają z 2,66 MB do 1,05 MB (Inter był największy).
- **Testy okien przypinające miary.** Zmiany miar w E5–E8 ruszą wiele asercji pikselowych; każdy etap aktualizuje je razem z kodem, nigdy przez `#[ignore]`.
- **Chipy a podpowiedzi.** Kotwica listy podpowiedzi i zakres podświetlenia (`ranges`) liczone dziś od początku pola muszą przejść na pole reszty; to najczęstsze źródło błędów w E6.
