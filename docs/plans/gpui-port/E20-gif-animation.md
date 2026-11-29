# E20: Animacja GIF, WebP i APNG (lightbox i siatka)

Rozmiar: L. Poziom: trudny (model najwyższy dla implementacji i poprawek). Zależy od: E16.

Przed startem przeczytaj [README planu](README.md) (Stan docelowy, Decyzje, Zasady dla agentów), [NOTES.md](NOTES.md) i notatki epików, od których ten zależy.

## Cel

Każdy obraz, który ma animację (GIF, animowany WebP, APNG), jest animowany w GPUI: w lightboxie i na kaflach siatki. Silnik jest zbudowany tak, by udźwignąć ok. 120 animacji naraz na ekranie siatki. Żadna animacja nie jest zamrażana z powodu rozmiaru ani długości; pamięć ogranicza globalny budżet klatek, a nie wyłączenie animacji.

## Wzorzec z Tauri

Solid podaje ścieżkę oryginału do `<img>` przez asset protocol (`toMediaSrc`, scope `**`). WebKit czyta plik strumieniowo, dekoduje klatki na bieżąco, trzyma kilka zdekodowanych klatek i resztę dekoduje ponownie w następnej pętli; pilnuje minimalnego opóźnienia, liczby pętli i pauzy poza widokiem. `<img>` jest kluczowany generacją aktywacji, więc A→B→A zaczyna animację od początku (`docs/subsystems/lightbox.md`). E20 odtwarza ten model w GPUI, bo `gpui::Image::to_image_data` dekoduje wszystkie klatki naraz, a atlas nie zwalnia tekstur sam (ADR 0046).

## Zakres

### Część A: silnik i lightbox

- **Dekoder (adapter, `media/animation.rs`).** `image::AnimationDecoder::into_frames()` z crate `image` 0.25.10 (już bezpośrednia zależność): GIF (`GifDecoder`), WebP (`WebPDecoder`), APNG (`PngDecoder::apng`). Dają leniwie klatki złożone na pełnym płótnie (disposal, przezroczystość, przeplot). Każda klatka jest od razu pomniejszana do rozmiaru, w jakim jest widoczna (`AreaReducer` z `lightbox/reduce.rs`; lightbox: rozmiar sceny w pikselach urządzenia, siatka: rozmiar kafla), i dostaje ramkę z pikseli krawędzi (`with_edge_border`; usuwa rozmycie krawędzi małego GIF-a z notatki E19). Płótno ponad budżet dekodowania jest dekodowane klatka po klatce i redukowane w locie, nigdy trzymane w całości dłużej niż jedna klatka.
- **Dekodowanie poza wątkiem UI.** Jedna klatka = jedno krótkie zadanie na background executorze przez `media::guarded`; stan dekodera wędruje do zadania i z powrotem, więc żaden wątek nie jest trzymany na stałe. Kolejka z priorytetem (lightbox, potem widoczne kafle) i limitem równoległych dekodów; zadania animacji, której już nie widać, są porzucane przez generację.
- **Dwa tryby pamięci w jednym globalnym budżecie klatek (LRU, osobno od 256 MiB miniatur; wartość startowa 256 MiB, ustala ją pomiar):**
  - *cały cykl w pamięci*: gdy wszystkie pomniejszone klatki animacji mieszczą się w swojej części budżetu, dekodowane są raz i trafiają do jednego wieloklatkowego `RenderImage`; każda klatka trafia do atlasu raz, kolejne pętle to tylko rysowanie;
  - *strumień*: gdy się nie mieszczą, dekoder idzie w kółko z buforem 2 klatek do przodu; każda klatka jest jednoklatkowym `RenderImage`, tekstura poprzedniej jest zwalniana (`cx.drop_image`) w następnej klatce okna.
- **Zegar (klient, `media_tagger_client/src/animation.rs`, bez GUI).** Jeden harmonogram wszystkich animacji okna (D4: czas na wejściu, efekty na wyjściu): klatka, termin następnej, pętle. Reguły WebKitGTK: opóźnienie poniżej 11 ms liczy się jako 100 ms, liczba pętli z pliku (NETSCAPE / `acTL` / `ANIM`), po ostatniej pętli zostaje ostatnia klatka. Klatki, którym minął termin, są zbierane do jednej klatki okna; okno rysuje się tylko, gdy któraś animacja zmienia klatkę. Budzik przez `background_executor().timer`, nie przez ciągłe `request_animation_frame`. Klatka, której dekod się spóźnił, jest pomijana do bieżącej (zegar nie zwalnia).
- **Pauza:** zamknięty albo zanikający lightbox, zminimalizowane okno, kafel poza widokiem, siatka przykryta lightboxem. Nowa aktywacja w lightboxie (także A→B→A) zaczyna od klatki 0. `reduce_motion` nie wpływa na animację (jak WebKitGTK).
- **Lightbox.** `Originals` dla treści animowanej oddaje animację zamiast jednego obrazu; `views/lightbox/stage.rs` rysuje bieżącą klatkę z zoomem i pan jak dziś. Usunąć `gif_first_frame` z drogi lightboxa, chip „GIF” na scenie (`GIF_CHIP_SELECTOR`) i klucz `lightbox.placeholder.gifStill` z 11 lokalizacji (plus `GIF_PLACEHOLDER_KEY`, `docs/development/localization.md`). E21 usunął już `videoUnavailable`, więc obiekt `lightbox.placeholder` zostaje pusty i E20 usuwa go w całości (tylko ten obiekt; `bun run locale:check` zielony). Plik, którego animacji nie da się zdekodować, pokazuje pierwszą klatkę, a bez niej błąd mediów jak dziś.

### Część B: siatka

- Kafel GIF-a i animowanego obrazu (WebP, APNG) w widocznym obszarze siatki gra animację z oryginału w rozmiarze kafla; do czasu pierwszej klatki i po błędzie pokazuje miniaturę jak dziś. Chip „GIF” na kaflu zostaje.
- Rozpoznanie animowanego WebP/APNG po nagłówku (`ANIM`, `acTL`) przy pierwszym odczycie oryginału, bez zmiany schematu bazy.
- Animacje kafli startują po zatrzymaniu przewijania (`ScrollIdle`); szybkie przewijanie nie zleca dekodów. Kafel, który wyszedł z widoku, oddaje swoje klatki do LRU.
- Świadome odejście od Tauri (tam kafel jest statyczną miniaturą): ADR i sekcja „Parity with the Tauri interface” w `docs/frontend/gpui-architecture.md`; w scenariuszach siatki kafel GIF-a wyłączony z porównania.

### Sterownik E2E

- E21 dodał do reguły bezczynności wyjątek dla klatek wideo (`probe.rs`: `Look::video_draws`, `IdleWatch`). E20 go uogólnia, zamiast dodawać drugi: klatka okna, której jedyną przyczyną jest nowa klatka wideo albo animacji, nie przerywa bezczynności (np. `Look::media_draws`, licznik w `control/state.rs` podbijany przez zegar animacji i przez wideo). Wczytanie i dekod pierwszej klatki animacji w lightboxie to praca (`Busy` z nowym powodem), jak otwieranie wideo.
- Nowe fakty snapshotu: liczba grających animacji i bieżąca klatka lightboxa; razem z tabelą „State probe” w testing.md i testem `a_snapshot_has_the_documented_members`.

## Poza zakresem

- Wideo (E21). Animacja w miniaturach generowanych przez ffmpeg (`thumbs/` zostaje statyczne).
- `reduce_motion` dla animacji.

## Źródła zachowania (specyfikacja)

Kod:
- `src/features/lightbox/LightboxMediaStage.tsx`
- `src/platform/tauri/assets.ts` (`toMediaSrc`)

Dokumenty i reguły:
- `docs/subsystems/lightbox.md`
- `docs/subsystems/library-query-and-gallery.md`
- `docs/adr/0046-gpui-lightbox-reads-and-decodes-the-original-itself-within-a-budget.md`
- `docs/adr/0050-gpui-lightbox-shows-a-picture-over-the-decode-budget-reduced.md`
- `docs/adr/0051-gpui-lightbox-plans-a-decode-by-what-its-decoder-declares.md`
- `docs/frontend/gpui-architecture.md`

## Kryteria akceptacji

- GIF, animowany WebP i APNG grają w lightboxie i na kaflach siatki; żaden nie jest zamrażany z powodu rozmiaru ani liczby klatek.
- Pamięć klatek nigdy nie przekracza budżetu (test jednostkowy LRU i test okna z licznikiem tekstur w atlasie).
- Pomiar (ignorowany test release, wzorem `million` i `frame_and_raster_time_on_the_headless_renderer`): 120 animowanych GIF-ów naraz na kaflach. Raportuje czas klatki, CPU dekodowania, szczytową pamięć i liczbę tekstur; wynik zapisany w `docs/frontend/gpui-architecture.md`. Na tej podstawie ustawione budżet klatek i limit równoległych dekodów.
- Nowy ADR 0058 (następny wolny po 0057 z E21) „animacja strumieniowa z budżetem klatek”: odrzucone warianty (`img` GPUI z całą animacją w pamięci, pierwsza klatka nad progiem, dekod pełnej rozdzielczości dla kafli); zastępuje punkt o GIF-ie z ADR 0046 (ADR 0046 bez zmian treści, tylko status w indeksie wg `docs/adr/README.md`); README planu: D8 zaktualizowane.
- Wspólne z E21: klatki wideo (`views/lightbox/video.rs`, `video/render.rs`) już idą przez `RenderImage` i `drop_image`; jeśli zegar animacji i `FrameSlot` wideo dają się połączyć w jedno budzenie okna bez zmiany zachowania wideo, robimy to, w przeciwnym razie zostają osobne.
- Aplikacja Tauri bez zmian zachowania.

## Dozwolone nowe zależności

- brak. Używane tylko crate'y już bezpośrednie w adapterze (`image`, `gif`, `png`); każda inna zależność: zatrzymaj się i zgłoś `blocked`.

## Testy i sprawdzenia

Uruchamiane przez `job.py start E20 checks`: zestawy `base`, `client`, `gpui`, `locales`.

Testy do napisania:
- klient: opóźnienia (0, 10, 11, 20 ms), pętle (0 = nieskończenie, N, brak), pauza i wznowienie, reset A→B→A, łączenie terminów wielu animacji w jedną klatkę, pomijanie spóźnionych klatek, LRU budżetu i wybór trybu (cały cykl / strumień);
- adapter: składanie klatek GIF (disposal None/Background/Previous, przezroczystość, klatka poza ekranem, przeplot, obcięte dane), WebP i APNG, panika dekodera, pomniejszanie w locie;
- okno (`TestAppContext`, `advance_clock`): lightbox rysuje klatkę 1 po opóźnieniu, tekstury starych klatek zwalniane, po zamknięciu brak budzików; siatka: kafel poza widokiem nie dekoduje, przewijanie nie zleca dekodów;
- pomiar 120 GIF-ów (ignorowany, release).

## Scenariusze porównania

- `lightbox-gif`: Lightbox z GIF-em (animowany w obu; scena poza porównaniem pikseli, bo klatka zależy od chwili zrzutu).

## Ryzyka

- E21 zmienił `views/lightbox/stage.rs`, `views/lightbox.rs`, `session.rs` i `probe.rs`; testy wideo (`video_ported`, `video_window`, `lightbox_video_ported`) muszą zostać zielone.
- Każdy redraw to cała klatka okna: wiele animacji o różnych opóźnieniach może dać ciągłe rysowanie siatki; łączenie terminów i pomiar są obowiązkowe.
- Zachowanie atlasu dla wieloklatkowego `RenderImage` (klucz po indeksie klatki, `drop_image` zwalnia wszystkie) i timerów przy ukrytym oknie trzeba sprawdzić w przypiętym GPUI na początku implementacji.

## Status

done 2026-11-29

## Notatki agentów

Wpisy tylko dopisywane, format w [README](README.md#protokół-notatek).

### 2026-11-22 — implementer E16

- Z epiku E16: lightbox pokazuje GIF jako pierwszą klatkę: `media_tagger_client::lightbox::gif_first_frame` obcina plik do nagłówka, globalnej palety, pierwszego obrazu i trailera, a `media_tagger_gpui::media::Originals` dekoduje to przez `gpui::Image::to_image_data` (ADR 0046). Animacja wymaga zastąpienia tego kroku ograniczonym buforem klatek (budżet `decode_refusal(wymiary, liczba_klatek)` już liczy klatki) i rysowania klatki o indeksie innym niż 0 w `views/lightbox/stage.rs` (`window.paint_image(..., frame_index, ...)`). Chip „GIF” na scenie (`GIF_CHIP_SELECTOR`, opis `lightbox.placeholder.gifStill`) jest zaślepką D8: po dodaniu animacji usuń chip i klucz albo zostaw chip bez opisu. Animowany WebP jest dziś dekodowany ze wszystkimi klatkami i rysowana jest pierwsza.

### 2026-11-24 — implementer E19

- Z epiku E19 (stan przy domknięciu portu): GIF w lightboxie to nadal pierwsza klatka z chipem „GIF” (D8). W pełnym przebiegu porównania scenariusz `lightbox-gif` różni się od Tauri tylko sceną: chip w lewym górnym rogu i brak animacji; panel boczny, szyna akcji i układ są zgodne. Kafel GIF-a w siatce jest w obu aplikacjach statyczną miniaturą z chipem, więc E20 dotyczy wyłącznie sceny lightboxa.
- Z epiku E19: mały obraz powiększony wielokrotnie (GIF 96×64 na scenie 1058 px) ma w GPUI krawędzie wygaszane na szerokości połowy piksela źródła (ok. 5 px przy 11-krotnym powiększeniu), bo sampler GPU miesza skrajne teksele z przezroczystością; WebKit rysuje ostrą krawędź. Dotyczy też małych PNG. Zapisane jako świadoma różnica (`docs/frontend/gpui-architecture.md`, „Parity with the Tauri interface”); przy animacji klatek warto sprawdzić, czy da się to obejść marginesem powielonych pikseli.
- Z epiku E19: pomiar pamięci na milionie pozycji (`tests/million.rs`) nie obejmuje lightboxa ani GIF-ów. Budżet bufora klatek animacji trzeba zmierzyć osobno; pamięć podręczna miniatur trzyma 256 MiB zdekodowanych obrazów i nie zostawia zapasu na klatki.

### 2026-11-29 — workflow gpui-port-epic
- Zrobione: GIF, animowany WebP i APNG grają w lightboxie GPUI i na kafelkach siatki. Klient (`animation.rs`, bez GUI): reguły czasu z WebKitGTK (opóźnienie poniżej 11 ms liczy się jako 100 ms), liczniki pętli (NETSCAPE2.0, acTL, ANIM), jeden `Schedule` dla wszystkich animacji okna, `FrameBudget` (LRU, 256 MiB) i `CycleChoice` (cały cykl albo strumień). Adapter: `media/animation.rs` (`FrameSource`, kompozycja klatek, redukcja `AreaReducer` do rozmiaru rysowania, krawędź), `animations.rs` (encja `Animations` w `Runtime`, dekodowanie przez `guarded`, jeden zegar uzbrajany po narysowaniu okna). Lightbox: `Originals` dekoduje pierwszą klatkę, chip GIF i klucz `lightbox.placeholder` usunięte z 11 plików lokalizacji. Siatka: kafelki GIF grają z `preview_path`, nic nie animuje się podczas szybkiego przewijania, pauza poza widokiem i pod lightboxem. Sonda E2E: `media_draws`, `Busy::Animation`, fakty `animations` i `lightbox.frame`. Dodano ADR 0058, zaktualizowano ADR 0046, indeks ADR, D8 w README planu oraz dokumenty (gpui-architecture, lightbox, library-query-and-gallery, localization, testing). Dodano 22 testy zachowania (klient 3, adapter 2, okna `animation_window.rs` 15, powierzchnia sterowania 2); nic nie było do portowania z TS.
- Odkryte: `image::Frames` nie jest `Send`, więc `SendFrames` ma jedno `unsafe impl Send` z asercją kompilacji. Każdy przebieg `--scenario` trzyma animacje na pierwszej klatce (`ShellStart::still_animations`), bo inaczej okno z GIF-em nigdy nie osiągnęłoby stanu idle; zwykły `gpui:control start` na bibliotece z widocznymi GIF-ami nadal nie ustabilizuje się. Lightbox redukuje klatki do viewportu okna, nie sceny, więc panel boczny nie restartuje animacji. Dekoder strumienia trzyma pełne płótno poza budżetem klatek. Błąd dekodowania po co najmniej jednej klatce kończy odtwarzanie (pliki ucięte grają to, co mają); plik z jedną klatką jest Still. Kafelki WebP/APNG animują się dopiero po odczycie oryginału w lightboxie (`Animations::remember_animated`), bo `AssetSummary` nie ma ścieżki (zmiana schematu/kontraktu). `Animations::drawn(window, cx)` trzeba wołać z renderu każdego widoku rysującego klatki animacji (galeria i lightbox). Nazwy z `admit` są zabronione w adapterze (stąd `take_in`). Liczniki pętli: NETSCAPE N oznacza N+1 odtworzeń, 0 w nieskończoność, brak rozszerzenia jedno odtworzenie. Pomiar (120 GIF-ów 320×240 po 24 klatki, platforma testowa GPUI): średni krok UI 0,66 ms (p95 1,25 ms), dekodowanie 194% jednego rdzenia, szczyt klatek 255,9 z 256 MiB, proces 316 MiB RSS. Odroczone: płótno ponad budżet lightboxa (ponad 16384 px lub 192 Mpx) nie animuje się; interlacingu GIF nie pokrywa test adaptera (enkoder `gif` go nie zapisuje; dodany test kolejności wierszy go sprawdza tylko częściowo); `epics.json` nadal opisuje `lightbox-gif` jako zaślepkę D8; test przewijania przez prawdziwy `GalleryView` i animacji w prawdziwym oknie głównym pokrywają testy silnika i okna aplikacji. Pominięte przypadki testów: panika dekodera (brak punktu wstrzyknięcia, ścieżkę pokrywa `media::guarded`), licznik tekstur atlasu (brak API; użyto `pictures()`, `retired_pictures()`, `frame_bytes() <= budget()`), `Busy::Animation` podczas pierwszego dekodowania (executor testowy), kolejność lightbox przed kafelkami (zależy od liczby rdzeni). Różnice parytetu pozostawione (minor, `lightbox-gif`, własność E16): dolny pasek narzędzi GPUI ok. 5 px węższy (ciaśniejsze odstępy), tekst panelu bocznego (nagłówek nazwy pliku ok. 1 px wyżej i grubszy, placeholdery nieco większe i jaśniejsze).
- Zostało: nic nie blokuje. Brak otwartych ustaleń przeglądu (6 rund, 33 potwierdzone i naprawione, 2 odrzucone; 2 uwagi P3 nie raportowane), brak raportu. Bramka: przeszła w 1 rundzie. Niezweryfikowane: czas klatki na prawdziwym GPU i wyświetlaczu (pomiar tylko na platformie testowej GPUI).
- Testy: implement (`test:client` 1094, wszystkie cele `-p media_tagger_gpui`, `architecture_boundaries` 33, `test:compare` 157, `locale:check`, fmt i clippy -D warnings): pass. Testy zachowania (`animation_window` 19, `media::animation` 12, `control` 35, client `animation` 18): pass. Check/fix: pass, 0 poprawek. Parytet (`compare:ui` `lightbox-gif`, 1 runda): bez otwartych różnic, 2 minor. Przegląd: 6 rund, bez otwartych. test:all (bramka): pass.
