# Pływający nagłówek i zaokrąglone okno

Status: zrealizowany 2026-12-01 ([ADR 0070](../../adr/0070-gpui-floating-header-and-rounded-window.md)). Odstępstwa od planu przy realizacji:

- Nagłówek ustawień to ta sama wyspa, ale w przepływie strony (strona nie przewija się pod nim); pod wyspą przewija się tylko galeria.
- Pasek pozycji i oś czasu biegną przez całą wysokość viewportu obok wyspy (4 px od jego góry i dołu), a nie od dolnej krawędzi wyspy.
- Skok do pierwszego rzędu (Home na osi czasu) wraca na samą górę wyniku, a nie tylko pod wyspę.
- Pas przeciągania okna jest tylko nad wyspą (bez marginesów bocznych, które należą do siatki).
- Wyspa galerii stoi 24 px wewnątrz kolumn kafli (44 px od lewej, 58 px od prawej krawędzi okna), a nie 20 px od krawędzi; `island::SIDE = 20` dotyczy tylko wyspy ustawień.
- `GridGeometry` dostała pole `cover` (zamiast `cover_top`), a `GAP_BELOW` nie powstało: pierwszy rząd leży 20 px pod wyspą (ADR 0070).
- Pierwsza wersja nie sprawdza rogów ani cienia na prawdziwym pulpicie: Xvfb nie ma kompozytora, więc sesje E2E rysują prostokąt (lista w `testing.md`, „Manual checks on a real desktop”). Samodzielny plan, nie epik portu GPUI.

Przed startem przeczytaj `CLAUDE.md`, `docs/frontend/gpui-architecture.md` (zwłaszcza „Traps of the pinned GPUI”: `overflow_hidden` przycina do prostokąta) i `docs/subsystems/library-query-and-gallery.md` (lead, wirtualna siatka).

## Cel

1. Górny nagłówek galerii staje się **pływającą wyspą**: odsunięty o 20 px od lewej i prawej krawędzi okna i o 10 px od góry, z zaokrąglonymi rogami, cieniem i obramowaniem. Siatka przewija się **pod** wyspą, a górny odstęp (lead) sprawia, że w pozycji 0 pierwszy rząd leży w całości pod nią.
2. Wnętrze wyspy jest **bardziej zbite i zaokrąglone**: niższe rzędy, mniejsze odstępy, kontrolki w kształcie pigułek.
3. Przyciski okna (minimalizuj, maksymalizuj, zamknij) dostają nowe miejsce i wygląd pasujący do wyspy.
4. **Okno ma zaokrąglone rogi** jak nowoczesna aplikacja macOS, z cieniem; rogi są proste, gdy okno jest zmaksymalizowane, pełnoekranowe, kafelkowane albo gdy system nie umie przezroczystości.

## Stan dziś

- Okno: `WindowDecorations::Client` (`media_tagger_gpui/src/window.rs`, `main_window_options`), nieprzezroczyste tło, prostokąt. Uchwyty zmiany rozmiaru 4/8 px przy krawędziach (`client/src/window_chrome.rs`, `views/chrome.rs`).
- Nagłówek galerii: `GalleryView::header` (`views/gallery.rs`), blok `flex_none` nad `workspace-viewport` w kolumnie flex, pełna szerokość, `border_b`. Dwa rzędy: `search_row` (min 52 px, py 6, px 16) i `tools_row` (min 44 px, py 5, px 16, `border_t`). Miary w `client/src/shell.rs`.
- Nagłówek ustawień: `views/settings.rs` (`drag_surface`, pełna szerokość).
- Przyciski okna: `chrome::window_controls`, 32 × 32, ghost, odstęp 2, `border_l` + `pl 10`, na końcu pierwszego rzędu.
- Siatka: `GridGeometry { width, viewport, lead, trail }` (`client/src/gallery/virtual_grid.rs`), `lead = gallery_layout::lead(load_failed)` (padding 20 px + baner błędu).

## Decyzje (propozycja; do potwierdzenia)

| # | Pytanie | Propozycja | Uzasadnienie |
| --- | --- | --- | --- |
| D1 | Geometria wyspy | `top 10`, `left/right 20`, promień 14 px, 1 px `border_soft`, cień `shadow-lg` z tokenów, tło `window_chrome_bg` nieprzezroczyste. | GPUI nie ma rozmycia tła (backdrop blur), więc półprzezroczyste tło dałoby nieczytelne kafle pod tekstem. Promień 14 = okno 12 + odsunięcie wizualne. |
| D2 | Wnętrze | Dwa rzędy zostają (wyszukiwarka nie zmieści się z narzędziami przy minimum 1000 px). `search_row` min 44 px, py 4, px 12; `tools_row` min 36 px, py 4, px 12. Zamiast `border_t` przez całą szerokość: linia 1 px wcięta o 12 px. Pole wyszukiwania, segment All/Images/GIF/Video, licznik i przyciski ikon w kształcie pigułek (`rounded_full` albo nowy promień `RADII.pill`). Logo 28 px, nazwa 16 px. | „Bardziej zbite i zaokrąglone”; wysokość wyspy ok. 82 px zamiast 97 px. |
| D3 | Przyciski okna | Zostają w wyspie, na prawym końcu pierwszego rzędu, za cienką pionową kreską. 28 × 28, okrągłe, ikony 14 px, odstęp 4. Zamknij czerwone tylko pod kursorem (jak dziś). Kolejność bez zmian (Linux: _ □ ×, po prawej). | Poza wyspą zostaje tylko 10 px marginesu: za mało na klikalne przyciski. Kropki w stylu macOS po lewej odrzucone: na Linuksie użytkownik oczekuje przycisków po prawej, a projekt nie czyta ustawień układu przycisków z GNOME/KDE. |
| D4 | Przeciąganie okna | Cała wyspa poza kontrolkami jest powierzchnią przeciągania (jak dziś), dwuklik maksymalizuje. **Pas 10 px nad wyspą i marginesy boczne też przeciągają okno** (poza uchwytami zmiany rozmiaru). | Nagłówek nie wypełnia już góry okna, więc pas nad nim nie może być martwy. |
| D5 | Rogi okna | Przezroczyste tło okna (`WindowBackgroundAppearance::Transparent`), korzeń rysowany z promieniem 12 px, 1 px obrys `border_strong` i tłem `bg_1`. Cień okna rysowany przez aplikację w marginesie `window.set_client_inset(10 px)`, jak robi to Zed (`client_side_decorations`). Uchwyty zmiany rozmiaru przenoszą się do tego marginesu. | KWin i Mutter nie rzucają cienia na okno z dekoracjami klienta; bez cienia zaokrąglone okno zlewa się z tłem. Do potwierdzenia, że przypięty `rev` GPUI ma `set_client_inset`, `window_decorations()` i `Decorations::Client { tiling }` (pierwszy krok implementacji: `cargo check --locked` z wywołaniami). |
| D6 | Kiedy rogi są proste | Jedna czysta funkcja w kliencie, np. `window_chrome::WindowShape::for(state, decorations, transparent_supported)`: proste przy maksymalizacji, pełnym ekranie, kafelkowaniu (`tiling` z GPUI: każda krawędź osobno, jak w Zed), dekoracjach serwera i braku kompozytora na X11 (wtedy też bez `client_inset` i z nieprzezroczystym tłem). | Bez kompozytora przezroczyste piksele są czarne. Xvfb sesji E2E nie ma kompozytora, więc zrzuty E2E zostają prostokątne; kształt zaokrąglony sprawdzają testy okna przez wymuszony tryb. |
| D7 | Przycinanie do rogów | `overflow_hidden` w GPUI przycina do prostokąta, więc nic obrazkowego nie może dochodzić do rogu: siatka ma boczny i dolny odstęp ≥ promień, tło lightboxa (`lightbox-inert`, scena) dostaje ten sam promień co okno, pasek wideo ma swoje tło z promieniem dolnych rogów. Pełny ekran lightboxa = okno pełnoekranowe = proste rogi. | Inaczej kafle i obraz w lightboxie wystawałyby poza zaokrąglenie. Sprawdzić zrzutem każdego rogu. |
| D9 | Animacja otwierania i zamykania okna | Poza zakresem. „Zamykanie/otwieranie” to przyciski okna (D3). | Decyzja Claude 2026-12-01 (użytkownik zostawił wybór): GPUI nie animuje okien, więc animację trzeba rysować w treści, a zamknięcie opóźniać przed `remove_window`. Na przezroczystym oknie grozi to mignięciem i spowalnia zamykanie bez wyraźnego zysku. Można ją dodać osobnym planem. |
| D10 | Przezroczystość wyspy | Nieprzezroczysta (D1). | Decyzja użytkownika 2026-12-01. |
| D11 | Lightbox | Zostaje na całe okno, bez wyspy; tylko rogi według `WindowShape` (D7). | Decyzja użytkownika 2026-12-01. |
| D8 | ADR | Nowy **ADR 0070**: przezroczyste, zaokrąglone okno z cieniem w `client_inset`, reguła prostych rogów, wyspa nad siatką i „przykryty pas” w geometrii siatki. Wpis w tabeli różnic względem Tauri w `gpui-architecture.md`. | Zmienia kontrakt okna (dekoracje, uchwyty, tło) i semantykę widocznego zakresu siatki. |

## Zakres

### Klient (`media_tagger_client`, bez GUI)

- `shell.rs`: nowy moduł `island` (`TOP = 10`, `SIDE = 20`, `RADIUS = 14`, `GAP_BELOW = 10`) i nowe wartości `search_row`, `tools_row`, `identity`, `count_chip` z D2. `GALLERY_PADDING_TOP` zamienia się w odstęp pod wyspą.
- `window_chrome.rs`: `CORNER_RADIUS = 12`, `CLIENT_INSET = 10`, `WindowShape` (D6) z testami jednostkowymi; nowe miary przycisków (D3); prostokąty uchwytów liczone względem marginesu (test `grips_match_the_stylesheet_rules` zastępuje test nowej geometrii; reguły Solid przestają obowiązywać, co odnotowuje ADR).
- `gallery/virtual_grid.rs`: `GridGeometry` dostaje `cover_top` (wysokość przykrytego pasa: `island::TOP` + zmierzona wysokość wyspy). Zasady:
  - `lead` = `cover_top + GAP_BELOW + padding` (+ baner błędu), więc w pozycji 0 nic nie leży pod wyspą;
  - pierwszy widoczny indeks (kotwica przy zmianie rozmiaru, `first_visible` osi czasu, kotwica odświeżenia zapytania) liczony od dolnej krawędzi wyspy, nie od góry okna;
  - odsłanianie kafla przy nawigacji klawiaturą trzyma go poniżej wyspy;
  - strona (PageUp/PageDown) = `(viewport − cover_top) × PAGE_FRACTION`;
  - popyt na strony i miniatury nadal obejmuje rzędy pod wyspą (są widoczne przez przewijanie, wyspa je tylko zasłania).
  - Zmiana samego `cover_top` (np. pojawia się walidacja wyszukiwania, rząd narzędzi się zawija) zachowuje się jak dziś zmiana `lead`: przesuwa siatkę, nie pozycję przewinięcia.
- Testy: `virtual_grid` (kotwica, strona, odsłanianie, zmiana `cover_top`), `window_chrome` (kształt, uchwyty).

### Adapter (`media_tagger_gpui`)

- `window.rs`: `window_background: Transparent` tylko gdy kształt może być zaokrąglony; `set_client_inset` w zależności od `WindowShape` przy każdej zmianie stanu okna (maksymalizacja, kafelkowanie).
- `views/shell.rs`: korzeń z marginesem `client_inset`, cieniem, promieniem i obrysem według `WindowShape`; uchwyty w marginesie; pas przeciągania nad wyspą (D4).
- `views/gallery.rs`: `workspace-viewport` wypełnia cały widok; nagłówek staje się warstwą `absolute` (`top 10`, `left/right 20`) rysowaną po siatce, mierzoną canvasem jak viewport (`measured` → `cover_top`). Wyspa zatrzymuje wciśnięcia (`occlude`), ale **kółko nad wyspą przewija siatkę**. Pasek pozycji i oś czasu zaczynają się pod wyspą. Prostokąt zaznaczania: krawędź autoprzewijania to dolna krawędź wyspy. Pusty stan wyśrodkowany w obszarze pod wyspą.
- `views/settings.rs`: ta sama wyspa dla nagłówka ustawień; przewijana treść z górnym odstępem pod wyspą, `ui::scrollbar` zaczyna się pod nią.
- `views/chrome.rs`: nowe przyciski okna (D3), `drag_surface` dla pasa nad wyspą.
- `views/lightbox.rs`: promień rogów tła i sceny według `WindowShape` (D7).
- Wyskakujące listy z nagłówka (podpowiedzi wyszukiwania, lista tagów) — sprawdzić zakotwiczenie po przesunięciu nagłówka.

### Testy

- Okno: `tests/views/shell_window.rs`, `shell_ported.rs`, `settings_window.rs`, `tests/gallery/bulk_dock_*`, `tests/process/scenario_window.rs`: granice wyspy (20, 10), viewport od góry okna, pierwszy rząd pod wyspą w pozycji 0, pasek pozycji pod wyspą, kółko nad wyspą przewija, wciśnięcie na wyspie nie zaznacza, rogi i margines w wymuszonym trybie zaokrąglonym i proste przy maksymalizacji. Testy `*_ported` przypięte do miar Tauri zmieniają się świadomie (odwołanie do ADR 0070).
- Sesja `gpui:control` (`/verify-mediatagger`): zrzuty przy pozycji 0, po przewinięciu (kafle pod wyspą), ustawienia, lightbox, okno wąskie (1000 px, zawijanie rzędu narzędzi). Xvfb nie pokaże rogów (D6), więc rogi i cień zostają do ręcznego sprawdzenia na prawdziwym pulpicie (KDE/Wayland, GNOME, X11 z kompozytorem i bez).
- Kroki sterownika E2E i przepisy `verify-mediatagger`, jeśli używają współrzędnych nagłówka.

### Dokumentacja

- ADR 0070 + indeks w `docs/adr/README.md`.
- `docs/frontend/gpui-architecture.md`: wiersz „Window” w tabeli różnic, opis wyspy, pułapka przycinania rogów.
- `docs/subsystems/library-query-and-gallery.md`: `cover_top` i co znaczy „pierwszy widoczny”.

## Kolejność

1. Sprawdzenie API przypiętego GPUI (D5) na małej zmianie w `window.rs`; jeśli go brak — decyzja: podbicie `rev` Zeda albo zaokrąglenie bez cienia.
2. Klient: `cover_top` w siatce z testami; miary wyspy; `WindowShape`.
3. Adapter: wyspa w galerii (bez zaokrąglania okna), testy okna, sesja E2E ze zrzutami.
4. Wyspa w ustawieniach.
5. Zaokrąglone okno, cień, margines, uchwyty, lightbox; test na prawdziwym pulpicie.
6. ADR, dokumentacja, `bun run test:all`.

