# E21: Natywne wideo (libmpv) w oknie GPUI

Rozmiar: L. Poziom: trudny (model najwyższy dla implementacji i poprawek). Zależy od: E16.

**Uruchomiony decyzją użytkownika z 2026-11-29.** Plan poniżej jest osobnym planem tego epiku.

Przed startem przeczytaj [README planu](README.md) (Stan docelowy, Decyzje, Zasady dla agentów), [NOTES.md](NOTES.md) i notatki epików, od których ten zależy.

## Cel

Odtwarzanie wideo w lightboxie GPUI zamiast zaślepki D8, z tymi samymi kontrolkami, klawiszami, pełnym ekranem i obsługą błędów co natywny odtwarzacz Tauri.

## Zakres

### Decyzja: jak libmpv rysuje w oknie GPUI

Wybór: **render API libmpv w trybie programowym (`MPV_RENDER_API_TYPE_SW`, `"sw"`) na własnym wątku renderu; gotowa klatka BGRA trafia do GPUI jako `RenderImage` i jest rysowana jak obraz.** Implementer zapisuje tę decyzję jako **ADR 0057** (następny wolny numer po 0056; jeśli równoległy E20 zajmie 0057 wcześniej, bierze następny wolny) z odrzuconymi wariantami poniżej, dopisuje go do indeksu `docs/adr/README.md` i nie zmienia ADR 0012 ani 0028.

Porównane warianty:

1. **Render SW do bufora + obraz GPUI (wybrany).** Niezależny od platformy okna: ten sam kod na X11 i Wayland, na Xvfb z llvmpipe i na GPU. Nie wymaga żadnego API GPUI poza tym, którego port już używa (`RenderImage`, `window.paint_image`/`img`, `cx.drop_image`; `media.rs`, `thumbs.rs`). Kontrolki, menu prędkości, dymki i dialogi są zwykłymi elementami GPUI nad klatką, więc znika cały problem natywnej powierzchni nad interfejsem (granice, `nativePanelReady`, fokus poza drzewem, przechwytywanie Escape przez GTK). Koszt: skalowanie na CPU (swscale/zimg w libmpv), kopia klatki i wysłanie tekstury co klatkę, przerysowanie całego okna co klatkę (pułapka „A redraw is a frame of the whole window”). Ogranicza go render w rozmiarze wyświetlanym (nie źródłowym).
2. **Interop OpenGL (jak w Tauri).** GPUI na Linuksie rysuje przez wgpu (Vulkan); przypięte GPUI nie ma publicznego API do zaimportowania obcej tekstury (DMA-BUF, external memory) na Linuksie (element `surface` jest tylko na macOS). Wymagałby własnego kontekstu EGL, eksportu tekstury i łatki w GPUI, czyli złamania D1. libmpv nie ma publicznego render API dla Vulkana. Odrzucony.
3. **Osadzenie okna X11 (`wid`).** Działa tylko na X11 (nie na Wayland), okno potomne leży nad całą powierzchnią GPUI i zasłania nakładki (ten sam problem co GTK nad WebView w Tauri), GPUI nie ma API okien potomnych, a fokus i klawisze trafiają do obcego okna. Odrzucony.

Zasady ADR 0012 przeniesione na GPUI (niezmiennik, test w każdym punkcie):

- Wątek UI **nie wywołuje żadnej funkcji libmpv**: ani renderu, ani odczytu właściwości, ani komend. Komendy idą do wątku odtwarzania (port `PlaybackWorker` z `src-tauri/src/video/player.rs`), render do wątku renderu.
- Wątek renderu woła `mpv_render_context_render` z `MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME=0`; `video-timing-offset=0` zostaje w opcjach odtwarzacza. Wątek renderu nie wywołuje synchronicznych funkcji rdzenia libmpv (`mpv_get_property`, `mpv_command`): rdzeń może czekać na wątek renderu, więc to grozi zakleszczeniem. Callback aktualizacji libmpv (`mpv_render_context_set_update_callback`) tylko podnosi sygnał.
- Klatki do wątku UI idą przez slot „najnowsza wygrywa” (co najwyżej jedna klatka czeka) i jeden skoalescowany sygnał budzenia na wzór `WakeSignal` z `src/runtime.rs` (bez nowego kanału i bez nowej zależności). Seria klatek nigdy nie zalewa wątku UI i nie wypycha odpowiedzi skrzynki runtime ani wejścia użytkownika.
- Klatka, której wątek UI nie zdążył wziąć, jest zastępowana nowszą; libmpv sam gubi klatki, gdy render nie nadąża.

### Gdzie żyje kod

Kierunek zależności bez zmian: `media_tagger_gpui` → `media_tagger_client` → `media_tagger_core`. Klient nie dostaje libmpv (`architecture_boundaries`: `GUI_CRATES` zawiera już `libmpv2` i `libmpv2-sys`; `cargo tree -p media_tagger_client -e normal` nadal bez libmpv).

- **Rdzeń:** bez zmian. Autoryzacja źródła to istniejący `usecases::video::open_video_service`.
- **Port `Backend` (klient):** nowa metoda `resolve_video_source(asset_id) -> BackendResult<PathBuf>` (nazwa do potwierdzenia; odpowiednik części rdzeniowej `open_video`), implementacja w `backend/core_backend.rs`, linia w `fake_backend!`, test w `backend/core_tests.rs` (autoryzowane źródło, odrzucone ID z tym samym tekstem błędu). Zaktualizować komentarz modułu (`Native video ... are not part of it`).
- **Klient, nowy moduł `lightbox/video/`** (bez GUI, maszyna stanów wg konwencji modeli, ADR 0037):
  - port `VideoPlayer` (synchroniczny, nieblokujący: tylko kolejkuje): `begin_open`, `open(request, path)`, `cancel_open`, `control(session, PlayerCommand)`, `close(session)`, `set_render_size(session, width, height)`; zdarzenia (`Loading`, `Metadata{duration,width,height}`, `Snapshot(PlaybackSnapshot)`, `Fullscreen`, `Error`, `ControlError`) wracają do skrzynki modelu przez ujście jak `ProgressSink`; `PlayerCommand` i `PlaybackSnapshot` przeniesione z `player.rs` bez serde;
  - `VideoFrame` (szerokość, wysokość, bajty BGRA, numer sesji) i `FrameSlot` (najnowsza wygrywa, budzenie skoalescowane) jako zwykłe typy Rust;
  - model sesji z `createNativeVideoSession.ts`: aktywacja (asset, generacja) → efekt rozwiązania źródła przez `Backend` na `Executor` → `begin_open`/`open`; ID żądań i sesji odrzucają spóźnione odpowiedzi i zdarzenia; A→B→A otwiera A od nowa; dezaktywacja i nawigacja anulują otwieranie i zamykają sesję; kolejka sterowania w kolejności wejścia, porzucana dla wycofanej sesji; błąd fatalny → stan błędu z Retry (nowa aktywacja); błąd sterowania → zamykalny komunikat, odtwarzanie trwa; metadane → wymiary (przed nimi wymiary z podsumowania, potem 16:9); rozmiar renderu z dopasowania do sceny w pikselach urządzenia, ograniczony rozmiarem źródła;
  - reguły kontrolek bez GUI: `format_time`, `format_rate`, prędkości 0.5, 0.75, 1, 1.25, 1.5, 2; głośność 0–100 %, podniesienie głośności wyłącza wyciszenie, wyciszenie zachowuje poziom, wyłączenie wyciszenia przy 0 przywraca 100 %; przewijanie wyłączone do czasu znanej długości; snapshot nie rusza suwaka w trakcie przeciągania; geometria paska 88 px przy dole prostokąta wideo, przycięta do wysokości wideo (`native_controls_bounds`);
  - `FakePlayer` za cechą `test-support`: zapisuje wywołania, pozwala testom wstrzyknąć zdarzenia i syntetyczne klatki.
  - `lightbox/session.rs`: `toggle_fullscreen` i `sync_fullscreen` dostają gałąź wideo (dziś „przyjmij i nic nie rób”); `escape` dostaje kolejność z wideo (niżej).
- **Adapter GPUI, nowy moduł `video/`:**
  - `video/events.rs`: przeniesiony `src-tauri/src/video/mpv_events.rs` (bez zmian logiki; `VideoEventClient`, sprawdzanie null, kopiowanie danych zdarzenia przed kolejnym `wait_event`);
  - `video/player.rs`: `MpvPlayer` implementujący port `VideoPlayer`: jeden odtwarzacz na proces, `PLAYER_OPTIONS` i `SCRIPT_OPTIONS` identyczne z Tauri (ADR 0028; nie luzować), `set_option_if_known`, odczyt flag przez adapter `c_int`, `stop` jako granica przed nowym klientem zdarzeń, autoodtwarzanie od początku, zapętlenie, głośność/wyciszenie/prędkość trwają między plikami do końca procesu. Jedyna różnica opcji: `hwdec` (render SW nie ma interopu z dekoderem sprzętowym; propozycja `auto-copy-safe`, rozstrzyga test na prawdziwym libmpv, zapis w ADR 0057);
  - `video/render.rs`: wątek renderu SW: kontekst renderu tworzony **przed pierwszym `loadfile`** i zwalniany przed rdzeniem; format `bgr0`; bufor docelowy wyrównany do 64 B ze stride wielokrotnością 64 B (dwa bufory wielokrotnego użytku), potem jedna kopia do `Vec` klatki z bajtem alfa ustawionym na 0xFF; ponowny render bieżącej klatki po zmianie rozmiaru także w pauzie. Stałe `MPV_RENDER_PARAM_SW_SIZE/FORMAT/STRIDE/POINTER` z `libmpv2-sys`; jeśli powiązania ich nie mają, lokalne stałe 17, 18, 19, 20 (`mpv/render.h`) z testem na prawdziwym libmpv;
  - `video/frames.rs`: `VideoFrame` → `Arc<RenderImage>` bez kolejnej kopii (kolejność bajtów jak w `media.rs`); poprzednia klatka po narysowaniu nowej idzie do `cx.drop_image(.., Some(window))` (GPUI nigdy sam nie zwalnia tekstury); żywe są najwyżej: klatka czekająca, rysowana i wycofana do zwolnienia. Klatka rysowana 1:1 w pikselach urządzenia, więc nie potrzebuje ramki z krawędzi (ADR 0050); w trakcie zmiany rozmiaru jedna klatka może być skalowana (zapis w ADR 0057);
  - `boot.rs`: tworzy odtwarzacz raz; błąd inicjalizacji libmpv nie zatrzymuje aplikacji, tylko daje odtwarzacz `Unavailable(komunikat)`, którego każde otwarcie kończy się stanem błędu wideo. `setlocale(LC_NUMERIC, "C")` (libmpv odmawia startu z innym) jak najwcześniej w `lib.rs::run`, przed startem wątków, jak w `src-tauri/src/lib.rs`;
  - `views/lightbox/video.rs` (+ zmiana gałęzi `StageContent::Video` w `views/lightbox/stage.rs`): obraz klatki w prostokącie wideo; plakat z miniatury (dzisiejszy `VIDEO_POSTER_SELECTOR`) do pierwszej klatki; nakładka kontrolek; menu prędkości jako warstwa `ui/layers`; komunikat błędu sterowania nad wideo; stan błędu z Retry (`lightbox.mediaError.video`). Teksty: `lightbox.videoControls.*`, `lightbox.fullscreen`, `lightbox.exitFullscreen`, `common.close`; zmiana języka zmienia etykiety bez restartu odtwarzania.

### Kontrolki, klawisze i fokus (parytet z `surface.rs` i `LightboxVideoPlayer.tsx`)

- Pasek 88 px na dole prostokąta wideo, gradient od przezroczystego do `rgba(8,9,10,0.82)`, padding 8/12 px; pełnej szerokości pasek przewijania nad rzędem: play/pauza, wyciszenie, suwak głośności 0–100 %, czas `bieżący / całość` (monospace 12 px) po lewej; elastyczna przerwa; prędkość i pełny ekran po prawej. Przyciski 34×34, zaokrąglenie 6 px, hover `rgba(255,255,255,0.14)`, pierścień fokusu `#10b981` według `ui::focus_visible` (ADR 0056). Kolory i wymiary z `NATIVE_CONTROLS_CSS`. Kontrolki nie wygasają z timerem bezczynności (jak w Tauri); pływające przyciski i wyspa akcji wygasają jak dziś, a ruch wskaźnika nad wideo i kontrolkami resetuje ten timer.
- Dymki przycisków jak `set_tooltip_text` w GTK (play/pause, mute/unmute, volume z procentem, seek, playbackRate, fullscreen/exitFullscreen) przez `Button::tooltip`/`TooltipExt::text_tooltip`. To nie są atrybuty `title` Solid, więc `TOOLTIP_SITES` się nie zmienia; jeśli test listy tego wymaga, implementer opisuje to w notatkach.
- Klik lewym przyciskiem w obraz: fokus na odtwarzaczu i przełączenie pauzy. Odtwarzacz to element z fokusem i własnym kontekstem klawiszy (`shortcuts.rs`): bez modyfikatorów ←/→ przewijają o 5 s (`SeekRelative`, kumulowane po stronie libmpv), Space/Enter przełączają pauzę (powtórzenie klawisza ignorowane). Przyciski play, wycisz i pełny ekran też przyjmują ←/→; suwaki i menu zachowują własne klawisze (przyrosty głośności). Gdy fokus jest w odtwarzaczu, globalna nawigacja strzałkami nie działa; poza nim strzałki przechodzą do poprzedniego/następnego wyniku jak dziś; klawisze zoomu nic nie robią dla wideo.
- `F` i przycisk pełnego ekranu (rail i kontrolki) przełączają pełny ekran wideo z każdego miejsca lightboxa poza polem tekstowym.
- Kolejność Escape: otwarte menu prędkości → wyjście z pełnego ekranu wideo → potwierdzenie usuwania → szuflada w wąskim oknie → zamknięcie lightboxa. Klik poza otwartym menu tylko je zamyka (zjada klik, także puszczenie). Podczas trwającego usuwania Escape jest ignorowany jak dziś.
- Pełny ekran wideo: okno na pełny ekran przez istniejący `WindowFullscreen`; znika padding tła, nagłówek, `TOP_RESERVE`, rail i panel boczny (wybór panelu przetrwa powrót); kontrolki zostają na obrazie. Zamknięcie lightboxa i nawigacja z pełnoekranowego wideo przywracają okno. Zmianę pełnego ekranu zrobioną przez menedżera okien przy pokazanym wideo sesja przyjmuje w obie strony (odpowiednik `reconcile_window_fullscreen`, przez istniejące `look_again`/`watch_window`); pełny ekran wejścia sprzed otwarcia wideo nie jest przejmowany.
- `nativePanelReady` i ukrywanie sceny przy otwartej szufladzie w wąskim oknie: **nie dotyczy**. Nic natywnego nie leży nad interfejsem, więc panel otwiera się od razu, a szuflada rysuje się nad sceną. To świadoma różnica od Tauri: zapis w „Parity with the Tauri interface” w `docs/frontend/gpui-architecture.md`. Odtwarzanie przy otwartej szufladzie trwa, jak w Tauri.

### Powierzchnia sterowania E2E i bramka bezczynności

- Odtwarzane wideo rysuje klatki bez końca, więc dzisiejsza reguła bezczynności (`probe.rs`, `IdleWatch`: „żadna klatka od poprzedniego spojrzenia”) nigdy by się nie spełniła i `gpui:control` by nie odpowiadał. Klatka, której jedyną przyczyną jest nowa klatka wideo, nie przerywa bezczynności; otwieranie sesji, oczekiwanie na pierwszą klatkę i kolejka sterowania przerywają (`Busy` z nowym powodem). Jeśli E20 doda już regułę dla klatek animacji, E21 jej używa zamiast własnej.
- Nowy fakt snapshotu, np. `lightbox.video`: stan (`none|opening|playing|paused|error`), sesja, czas, długość, wyciszenie, głośność, prędkość, pełny ekran, czy pokazano pierwszą klatkę. Zmienia jednocześnie `probe.rs`, tabelę „State probe” w `docs/development/testing.md` i test `a_snapshot_has_the_documented_members`.
- Scenariusz `lightbox-video` (`e2e/compare/scenarios/lightbox-video.js`, `scenario.rs`): komentarze przestają mówić o zaślepce; strona GPUI czeka na fakt pierwszej klatki; porównanie dalej pomija piksele sceny (klatka zależy od czasu, a zrzuty MP4 z Xvfb w Tauri są niewiarygodne).

### Teksty i dokumentacja

- Usunąć klucz `lightbox.placeholder.videoUnavailable` z 11 plików `src/i18n/locales/*.json` (tylko te linie; `gifStill` należy do E20; jeśli obiekt `placeholder` zostanie pusty, usuwa go epik, który kończy drugi), `VIDEO_PLACEHOLDER_KEY` i jego testy w kliencie, wzmianki w `docs/development/localization.md`. `bun run locale:check` zielony. ADR 0046 zostaje bez zmian (zaakceptowane ADR nie są przepisywane).
- Strony do aktualizacji w tej samej zmianie: `docs/subsystems/lightbox.md` (sekcja GPUI: wideo, klawisze, pełny ekran), `docs/frontend/gpui-architecture.md` (tabela klawiatury, parytet, „What is missing”, ewentualna nowa pułapka), `docs/development/testing.md` (fakt sondy, nowe cele testów), `docs/development/setup-and-build.md` (build i testy workspace'u GPUI wymagają teraz libmpv), `docs/architecture/system-overview.md` (wideo w porcie GPUI), ADR 0057 + indeks.
- Zmiany w `CLAUDE.md` i `.claude/rules/` (np. `lightbox-video.md` z nowymi ścieżkami GPUI) tylko jako propozycja w notatkach epiku; wprowadza je orkiestrator za zgodą użytkownika (jak E19 F1).

### Testy (bez prawdziwego libmpv tam, gdzie się da)

- **Klient (`bun run test:client`), z `FakePlayer` i `FakeBackend`:** przypadki z `src/features/lightbox/video/__tests__/createNativeVideoSession.test.ts` i `LightboxVideo.test.tsx` (rezerwacja żądania przed rozwiązaniem źródła, anulowanie przy odmontowaniu i nawigacji, spóźnione zdarzenia innej sesji, zdarzenia przed potwierdzeniem otwarcia, błąd → Retry, A→B→A, kolejka sterowania i porzucenie dla wycofanej sesji, błąd sterowania, etykiety bez restartu) oraz z testów Rust `surface.rs` i `player.rs` (format czasu i prędkości, geometria paska, wycofanie i nadpisanie sesji, anulowanie po zatwierdzeniu); `session.rs`: klawisze i Escape z wideo, pełny ekran wideo i powrót wyboru panelu; `FrameSlot`: najnowsza wygrywa, jedno budzenie na serię.
- **Okno (`cargo test -p media_tagger_gpui`, `TestAppContext`, renderer bez ekranu):** nowy cel `tests/video_window.rs` (albo przypadki w `lightbox_window.rs`) z `FakePlayer` wstrzykniętym zamiast `MpvPlayer`: plakat do pierwszej klatki, potem obraz klatki; kontrolki (play, przewijanie kliknięciem w pasek, głośność, wycisz, menu prędkości z Escape i klikiem poza, pełny ekran); klawisze z fokusem na odtwarzaczu i bez niego; kolejność Escape; pełny ekran ukrywa panele i przywraca okno przy nawigacji i zamknięciu; błąd → `lightbox.mediaError.video` + Retry; błąd sterowania → komunikat z zamknięciem; odtwarzacz `Unavailable` → stan błędu, reszta lightboxa działa; 100 klatek z fałszywego odtwarzacza zostawia najwyżej 3 żywe tekstury (zwolnione przez `drop_image`); ciągłe klatki nie blokują odpowiedzi skrzynki runtime ani klawisza (obsłużone w tej samej lub następnej klatce); zmiana języka zmienia etykiety.
- **Prawdziwy libmpv:** osobny cel `tests/video_mpv.rs` jako diagnostyka `#[ignore]` (uruchamiana jawnie: `cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui --test video_mpv -- --ignored --nocapture --test-threads=1`): opcje odtwarzacza przyjęte (w tym odmowa referencji jak `real_mpv_reports_the_reference_blocking_player_options`), render SW daje niezerową klatkę z klipu wygenerowanego ffmpeg w katalogu tymczasowym, wybrana wartość `hwdec` daje klatki, dźwięk bez urządzenia gra po cichu, `stop` i ponowne otwarcie zachowują pauzę/głośność. Implementer uruchamia je raz i zapisuje wynik w notatkach.
- **Brak libmpv:** crate `media_tagger_gpui` (binarka i jego testy) linkuje teraz `libmpv.so` przez `libmpv2-sys`, tak jak adapter Tauri, więc build wymaga zainstalowanego libmpv (zapis w setup-and-build). W czasie działania błąd `Mpv::with_initializer` albo kontekstu renderu daje `Unavailable` i stan błędu wideo, nie panikę. Testy klienta i okna nie tworzą `Mpv`. Testy z prawdziwym libmpv są `#[ignore]`, więc zwykłe sprawdzenia nie zależą od działającego libmpv, ffmpeg ani dźwięku.
- **Prawdziwe okno:** porównanie `lightbox-video` przez `job.py start E21 compare --scenario lightbox-video`; zrzut GPUI pokazuje klatkę wideo (nie plakat) i pasek kontrolek.

## Poza zakresem

- Zmiany w aplikacji Tauri (`src-tauri/src/video`, `src/features/lightbox/video`, specyfikacje `e2e/specs`) i w rdzeniu; zmiana `PLAYER_OPTIONS`/`SCRIPT_OPTIONS` poza `hwdec`.
- Interop GPU (OpenGL/Vulkan/DMA-BUF) i łatki w GPUI; ewentualny późniejszy ADR po pomiarach.
- Wybór ścieżek audio i napisów w interfejsie, obraz w obrazie, wskaźnik cichego odtwarzania (nie ma ich też w Tauri).
- GIF i animowany WebP (E20): `media.rs` `Originals`, `media/reduce.rs`, `lightbox/reduce.rs`, `gif_first_frame`, `GIF_CHIP_SELECTOR`, `lightbox.placeholder.gifStill`.
- Pakowanie, identyfikator wydania, suita desktop E2E dla okna GPUI z portem `native-video-escape.e2e.js` i `video-speed.e2e.js`, sprawdzenie na prawdziwym kompozytorze Wayland i menedżerze okien X11 (E22).
- Pomiar synchronizacji A/V i tempa klatek na sprzętowym GPU.

## Źródła zachowania (specyfikacja)

Implementacja Solid/Tauri i jej testy są specyfikacją zachowania; dokumenty są kontraktem.

Kod:
- `src-tauri/src/video`
- `src/features/lightbox/video`

Testy do przeniesienia (na warstwy Rust według sekcji „Testy” wyżej):
- `src/features/lightbox/video/__tests__/createNativeVideoSession.test.ts`
- `src/features/lightbox/video/__tests__/LightboxVideo.test.tsx`
- testy jednostkowe w `src-tauri/src/video/surface.rs` i `src-tauri/src/video/player.rs` (logika sesji, formatowanie, geometria; testy GTK/GL nie dotyczą)
- `nativeVideoLayout.test.ts` nie dotyczy (mierzy DOM pod natywną powierzchnię)

Dokumenty i reguły:
- `docs/subsystems/lightbox.md`
- `docs/adr/0012-non-blocking-native-video-render.md`
- `docs/adr/0028-media-tools-open-only-the-file-they-are-given.md`
- `.claude/rules/lightbox-video.md`
- `docs/frontend/gpui-architecture.md` („Traps of the pinned GPUI”, „Keyboard and focus”, „The E2E control surface”)

## Kryteria akceptacji

- **Odtwarzanie:** wybrane wideo w lightboxie GPUI odtwarza się automatycznie od początku i zapętla; do pierwszej klatki widać plakat z miniatury; klatki rysowane są w prostokącie dopasowanym do wymiarów z metadanych (wcześniej z podsumowania, potem 16:9). Zaślepka D8 i chip „Video” na scenie znikają.
- **Kontrolki:** pasek 88 px z przewijaniem, play/pauza, wyciszeniem, głośnością 0–100 %, czasem, menu prędkości (0.5–2×) i pełnym ekranem działa myszą i klawiaturą z regułami głośności/wyciszenia i przeciągania z Tauri; dymki i etykiety w aktywnym języku.
- **Klawisze i fokus:** ←/→ ±5 s i Space/Enter pauza przy fokusie na odtwarzaczu (←/→ także na jego przyciskach); poza nim strzałki nawigują; `F` przełącza pełny ekran wideo; Escape: menu → pełny ekran → potwierdzenie → szuflada → zamknięcie.
- **Pełny ekran:** ukrywa chrom i panel, zachowuje wybór panelu, przywraca okno przy wyjściu, nawigacji i zamknięciu; zmiana z menedżera okien jest przyjmowana.
- **Sesje i błędy:** nawigacja i zamknięcie anulują otwieranie i zamykają sesję; spóźnione zdarzenia są odrzucane; A→B→A otwiera A od nowa; błąd fatalny → `lightbox.mediaError.video` z Retry; błąd sterowania → zamykalny komunikat bez przerwania odtwarzania; brak lub błąd libmpv → stan błędu wideo, bez paniki i bez wpływu na resztę aplikacji.
- **Wątek UI:** żadna funkcja libmpv nie jest wołana na wątku UI; render z `BLOCK_FOR_TARGET_TIME=0`; klatki przez slot „najnowsza wygrywa” i skoalescowane budzenie; test okna pokazuje, że ciągłe klatki nie opóźniają odpowiedzi runtime ani klawisza; ADR 0057 opisuje decyzję i niezmienniki.
- **Pamięć:** żywe najwyżej 3 klatki/tekstury wideo (test okna), tekstury wycofanych klatek zwalniane przez `drop_image`; render w rozmiarze wyświetlanym, nie większym od źródła. Wynik krótkiego pomiaru RSS przy 2 minutach odtwarzania w sesji pomiarowej (`bun run measure memory`) zapisany w notatkach i w `gpui-architecture.md`.
- **Bezczynność E2E:** `gpui:control` odpowiada przy odtwarzanym wideo; nowy fakt sondy opisany w testing.md i przypięty testem.
- **Granice:** `media_tagger_client` bez libmpv (`cargo tree -p media_tagger_client -e normal`, `architecture_boundaries`); adapter sięga po źródło wideo tylko przez port `Backend`; `bun run gpui:lock-parity` zielone; `src-tauri/Cargo.lock` bez zmian.
- **Teksty:** `lightbox.placeholder.videoUnavailable` usunięty z 11 plików, `bun run locale:check` zielone.
- **Testy:** `bun run test:client` i `cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui` zielone bez prawdziwego libmpv w testach; diagnostyka `video_mpv -- --ignored` uruchomiona raz, wynik w notatkach.
- **Parytet:** porównanie `lightbox-video` pokazuje po stronie GPUI klatkę wideo i pasek kontrolek; różnice (np. brak ukrywania sceny pod szufladą, skalowanie SW) opisane w „Parity with the Tauri interface”.
- `bun run test:all` zielone; aplikacja Tauri bez zmian zachowania.

## Dozwolone nowe zależności

Tylko w `src-gpui/crates/media_tagger_gpui/Cargo.toml` (nigdy w kliencie):

- `libmpv2 = "6.0.0"` (crates.io): ta sama wersja i suma kontrolna co w `src-tauri/Cargo.lock`; jedyną zależnością jest `libmpv2-sys`, więc lock GPUI zyskuje dokładnie te dwa pakiety. Cechy jak w `src-tauri/Cargo.toml` albo domyślne (render SW idzie przez `libmpv2-sys`); lock się od tego nie zmienia.
- `libmpv2-sys = "4.0.1"` (crates.io): ta sama wersja i suma kontrolna co w `src-tauri/Cargo.lock`; linkuje systemowy `libmpv`.
- `libc = "0.2.189"`: już w `src-gpui/Cargo.lock` (i w `src-tauri/Cargo.lock`) w tej wersji; tylko `setlocale(LC_NUMERIC, "C")` przed startem libmpv.

`bun run gpui:lock-parity` musi przejść (oba pakiety z crates.io, poza domknięciem rdzenia). Każda inna zależność, w tym kanały (`async-channel`, `flume`, `futures-channel`) i `libloading`: zatrzymaj się i zgłoś `blocked`.

## Testy i sprawdzenia

Uruchamiane przez `job.py start E21 checks`:
- `bun run rust:fmt`
- `bun run rust:clippy`
- `cargo test --manifest-path src-tauri/Cargo.toml --locked --test architecture_boundaries`
- `cargo fmt --manifest-path src-gpui/Cargo.toml --all -- --check`
- `cargo clippy --manifest-path src-gpui/Cargo.toml --all-targets --all-features --locked -- -D warnings`
- `bun run gpui:lock-parity`
- `cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui`

Implementer uruchamia dodatkowo `bun run test:client`, `bun run locale:check` i raz diagnostykę `video_mpv -- --ignored` (sekcja „Testy”).

## Scenariusze porównania

- `lightbox-video`: Lightbox z wideo (GPUI: odtwarzacz z kontrolkami; piksele sceny pomijane, bo klatka zależy od czasu).

## Ryzyka

- **Koszt CPU renderu SW i przerysowania całego okna co klatkę.** Wysoka rozdzielczość i 60 kl./s na llvmpipe mogą gubić klatki i podnieść opóźnienie wejścia. Ograniczenie: render w rozmiarze wyświetlanym, slot „najnowsza wygrywa”, budzenie co najwyżej raz na klatkę wideo. Pomiar w sesji `--release --frame-log`; jeśli koszt jest nie do przyjęcia, zgłosić w notatkach (interop GPU to osobny ADR, nie ten epik).
- **Tekstura na klatkę.** GPUI nie zwalnia tekstur sam; każda klatka to nowy wpis atlasu. Brak `drop_image` albo fragmentacja atlasu przy dużych teksturach to wyciek pamięci (na llvmpipe w RSS procesu). Test liczby żywych tekstur i pomiar RSS.
- **Bramka bezczynności E2E** nigdy się nie spełni przy ciągłych klatkach bez zmiany reguły; to samo dotyczy animacji GIF z E20. Zmiana reguły dotyka `probe.rs`, testing.md i testu przypinającego.
- **Zasady wątków render API libmpv:** synchroniczne wywołanie rdzenia z wątku renderu albo z callbacku aktualizacji grozi zakleszczeniem; kontekst renderu musi istnieć przed `loadfile` i być zwolniony przed rdzeniem.
- **Powiązania `libmpv2-sys` 4.0.1** mogą nie mieć stałych SW (wtedy lokalne stałe z testem na prawdziwym libmpv); `hwdec` przy renderze SW wymaga sprawdzenia na prawdziwym libmpv.
- **`LC_NUMERIC`:** libmpv nie startuje z inną wartością, a `setlocale` nie jest bezpieczne wątkowo, więc musi się wykonać przed startem wątków.
- **Linkowanie:** workspace GPUI (build i testy) zaczyna wymagać systemowego libmpv; maszyna bez niego nie zbuduje portu.
- **Synchronizacja A/V i tempo klatek** sprawdzone tylko na Xvfb; prawdziwy kompozytor i GPU dopiero w E22.
- **Równoległy E20** dotyka tych samych plików: `views/lightbox/stage.rs` (E21 tylko gałąź `StageContent::Video`), pliki locale (różne klucze w obiekcie `placeholder`), `lightbox.md`, `gpui-architecture.md`, `probe.rs`, numeracja ADR. E21 nie zmienia ścieżek GIF; konflikty rozwiązuje się przy łączeniu, bez nadpisywania pracy E20.

## Status

done 2026-11-29

## Notatki agentów

Wpisy tylko dopisywane, format w [README](README.md#protokół-notatek).

### 2026-11-22 — implementer E16

- Z epiku E16: wideo w lightboxie to zaślepka w `views/lightbox/stage.rs` (`StageContent::Video`): miniatura jako plakat (`Thumbnails::sync_poster`), chip „Video”, linie metadanych (`lightbox::video_placeholder_lines`) i `lightbox.placeholder.videoUnavailable`. `Originals` niczego dla wideo nie czyta. Miejsca przygotowane pod odtwarzacz: `Session::toggle_fullscreen` i klawisz `f` dla wideo są przyjmowane i nic nie robią (gałąź `kind.is_video()`), `Session::sync_fullscreen` wychodzi z pełnego ekranu obrazu po wybraniu wideo, kolumna mediów ma już rezerwę 44 px nad sceną (`layout::video::TOP_RESERVE`) i powierzchnię `#0b0b0b`, a komunikat o błędzie szczegółów stoi 88 px nad dołem sceny. Nie ma jeszcze: `nativePanelReady` (panel boczny czeka na potwierdzenie granic natywnej powierzchni), ukrywania kolumny mediów w wąskim oknie z otwartą szufladą, pełnego ekranu wideo ukrywającego panele ani klawiszy odtwarzacza. Po dodaniu odtwarzania usuń klucz `lightbox.placeholder.videoUnavailable` z 11 plików.

### 2026-11-24 — implementer E19

- Z epiku E19 (stan przy domknięciu portu): wideo w lightboxie to nadal zaślepka (plakat z miniatury, chip „Video”, czas i rozmiar, komunikat `lightbox.placeholder.videoUnavailable`). W pełnym przebiegu porównania `lightbox-video` to jedyny scenariusz z dużą różnicą obrazu (scena odtwarzacza z natywnymi kontrolkami po stronie Tauri); panel boczny i szyna akcji są zgodne. Różnica jest świadoma (D8).
- Z epiku E19: przegląd klawiatury (`docs/frontend/gpui-architecture.md`, „Keyboard and focus”) oznacza klawisze wideo jako nieobecne: przewijanie strzałkami o 5 s przy fokusie na odtwarzaczu, Space/Enter jako pauza, `F` i Escape dla natywnego pełnego ekranu, menu prędkości. `Session::key` przyjmuje dziś `f` dla wideo i nic nie robi. Plan E21 musi też rozstrzygnąć kolejność Escape z natywnym pełnym ekranem i fokus na natywnych kontrolkach (w Tauri są poza drzewem DOM).
- Z epiku E19: wideo nie było częścią pomiaru wydajności ani pamięci.

### 2026-11-29 — workflow gpui-port-epic

- Zrobione: nic. Implementator nie zwrócił żadnego wyniku, więc nie powstał podsumowany kod ani testy portu.
- Odkryte: brak danych (brak decyzji, odroczonego zakresu, pominiętych przypadków testowych i różnic w porównaniu).
- Zostało: cały epik E21. Powód blokady: implementator nic nie zwrócił. Porównanie zrzutów ekranu nie zostało uruchomione, więc kryterium zgodności (parity) nie jest oceniane. Pętla przeglądu nie ruszyła (0 rund, brak raportu otwartych ustaleń), bramka test:all nie została uruchomiona.
- Testy: kontrole (checks) nie uruchomione; test:all nie uruchomiony.

### 2026-11-29 — workflow gpui-port-epic

- Zrobione: wideo gra w lightboxie GPUI przez libmpv (ADR 0057). libmpv renderuje klatki programowo do pamięci na własnym wątku renderu, a okno rysuje je jak obrazy (`RenderImage`); co najwyżej jedna klatka czeka, nowsza zastępuje starszą. Klient (bez libmpv): port odtwarzacza, przekazywanie klatek, model sesji wideo z testami, `FakePlayer`, metoda backendu `resolve_video_source` z testem core, obsługa pełnego ekranu wideo w `Session`, dwa konteksty klawiszy (`VideoPlayer`, `VideoControl`), fakt sondy `lightbox.video`. Adapter: odtwarzacz libmpv z opcjami Tauri (różnica tylko `hwdec=auto-copy-safe`), wątek renderu, tekstury na klatkę, widok sceny z paskiem 88 px, suwakami, menu prędkości, komunikatem o błędzie sterowania i stanem błędu z Retry. Start: ustawienie locale numerycznego w `run()`; gdy libmpv nie wstanie, każde wideo pokazuje stan błędu. Reguła bezczynności E2E: klatki zmieniane tylko przez wideo nie blokują idle. Usunięto `lightbox.placeholder.videoUnavailable` z 11 plików locale. Zaktualizowano docs (ADR 0057 + indeks, lightbox.md, gpui-architecture.md, testing.md, setup-and-build.md, system-overview.md, ipc-contract.md, localization.md). Testy: 45 nowych (`lightbox_video_ported.rs` 28 w kliencie, `video_ported.rs` 17 w oknie), żaden nie ujawnił defektu, kod produkcyjny nie zmieniony.
- Odkryte:
  - Odtwarzacz powstaje w `lib.rs` (`video::start`), nie w `boot.rs`, bo nie potrzebuje core; do okna trafia przez `MainScreen::Shell(parts, start, player)` i `video::install` (global GPUI). Bez playera działa `UnavailablePlayer`.
  - `VideoModel` jest modelem widoku (`VideoPlayback` należy do `LightboxView`); `Runtime` udostępnia `backend()` i `executor()`.
  - Do pierwszej klatki render ma cel 16x16 i klatki są odrzucane. Klatki są renderowane w rozmiarze prostokąta na ekranie w pikselach urządzenia, z limitem rozmiaru źródła.
  - Idle E2E: `Look.video_draws`, `Busy::Video` (otwarcie, czekanie na pierwszą klatkę, oczekujące sterowanie).
  - Lightbox otwarty przez scenariusz pauzuje wideo na pierwszej klatce (harness czeka na stały obraz); krok GPUI w `lightbox-video` czeka na `lightbox.video.firstFrame=true`.
  - Klawisze: lewo/prawo na `VideoPlayer`/`VideoControl`; Space i Enter czytane z `on_key_down` (binding nie rozróżnia powtórzenia).
  - Pełny ekran wideo używa `Fullscreen`/`WindowFullscreen`; `Session` śledzi właściciela, `sync_fullscreen` ma argument `adopt`. Menu prędkości: warstwa nieModalna plus przesłona `deferred` priorytet 3. Glify paska to osobne zasoby `assets/video/` (`ui::assets::VIDEO_GLYPHS`), `IconName` bez zmian. Podpowiedzi paska to odpowiedniki GTK `set_tooltip_text`, więc `TOOLTIP_SITES` bez zmian; test widoków z tooltipami ma `NATIVE_TOOLTIP_VIEWS`.
  - `src-gpui/Cargo.lock` edytowany ręcznie: tylko `libmpv2` 6.0.0 i `libmpv2-sys` 4.0.1 z sumami z locka Tauri (odblokowane uruchomienie wybrało 6.0.1 i przetasowało `windows-sys`, cofnięte).
  - Test okna w GPUI: okno testowe przechodzi na pełny ekran w samym wywołaniu przełączenia, więc ponowne sprawdzenie widoku gubi odpowiedź. To artefakt testu, nie wada produktu; test używa zastępczego menedżera okien jak `lightbox_window.rs`.
  - Odroczone: strzałki góra/dół w menu prędkości (działają Tab, Escape, klik, Enter/Space); obramowanie z pikseli krawędzi dla wideo rysowanego większego niż renderowane (małe wideo ma miękkie krawędzie, zapisane w lightbox.md i gpui-architecture.md); pomiar czasu klatek i synchronizacji A/V oraz sprawdzenie na prawdziwym kompozytorze/GPU i pełnego ekranu menedżera okien (E22); opis scenariusza `lightbox-video` w `epics.json` nadal mówi „GPUI: zaślepka, D8” (do zmiany z `port_state.py`).
  - Pominięte przypadki testowe (powód): natywny Escape (brak kanału w GPUI, kolejność Escape testują testy Session i okna); ResizeObserver i granice natywnej powierzchni (brak w GPUI); serializacja przełączania pełnego ekranu (to żądanie do okna bez kanału błędu); błędy etykiet (lokalne teksty); `nativePanelReady` (nie dotyczy); szuflada nad wideo (świadoma różnica, gra trwa); `nativeVideoLayout.test.ts` (nie dotyczy); `surface.rs`/`player.rs` (OpenGL, GTK, natywny Escape) i testy `real_mpv_*` (są w ignorowanych diagnostykach `video_mpv.rs`).
  - Różnice parity zostawione jako drobne (`lightbox-video`): glif głośnika mniejszy (ok. 11-12 px zamiast 16 px); GPUI pokazuje pauzę na 0:00 (zamierzone, scenariusz pauzuje); szyna akcji o ok. 3 px węższa przez metrykę czcionki chipa; prostokąt wideo wcięty o 1-2 px z każdej strony.
  - Niepewne ustalenie przeglądu r2-rust-1 (P3, `src-gpui/crates/media_tagger_gpui/src/video/render.rs:214`): render po zmianie rozmiaru może opublikować klatkę przed pierwszą zdekodowaną, więc plakat zostałby zastąpiony czarną klatką. Wymaga sprawdzenia z prawdziwym libmpv. Raport: `docs/plans/gpui-port/reports/E21-review-open.md`.
  - Pliki zmienione poza epikiem w trakcie przebiegu (CLAUDE.md, `.claude/rules/gpui-port.md`, `.claude/workflows/gpui-port-epic.js`) nie były edytowane. Propozycje dla orkiestratora: zaktualizować `.claude/rules/lightbox-video.md` o ścieżki GPUI i ADR 0057, dopisać `tests/video_window.rs` i komendę `video_mpv` do listy komend GPUI w CLAUDE.md, zanotować, że build workspace GPUI wymaga libmpv.
- Zostało: bramka test:all nie ruszyła. Blokada: klasyfikator uprawnień odrzucił komendę startu zadania (`job.py start E21 test-all`), więc nic nie uruchomiono; ktoś musi ją zatwierdzić albo uruchomić ręcznie. Otwarte ustalenie przeglądu r2-rust-1 (needs-runtime-check, raport powyżej). Kryterium zgodności (parity) zostało ocenione w 2 rundach bez otwartych różnic, tylko drobne różnice wyżej. Poza tym zostają odroczone pozycje z „Odkryte”.
- Testy:
  - `cargo fmt --check` (GPUI): pass
  - clippy `-D warnings` (GPUI, także `--tests`): pass
  - `bun run test:client`: pass
  - `cargo test -p media_tagger_gpui` (39 celów, w tym `video_window`): pass
  - nowe testy portu (45): pass
  - `architecture_boundaries`: pass
  - `bun run gpui:lock-parity`: pass
  - `bun run locale:check`: pass
  - `bun run test:compare`: pass
  - `video_mpv` (prawdziwy libmpv 2.6.0, 4 z 4, `vaapi-copy`): pass, uruchomione przed późniejszymi zmianami po stronie widoku
  - `compare:ui lightbox-video`: pass (2 rundy parity, bez otwartych różnic)
  - pamięć (build release, pętla): 345 872 kB przy pierwszej klatce, 344 916 kB po 2 min, bez wzrostu
  - `bun run test:all`: nie uruchomiony (zablokowany przez klasyfikator uprawnień)
