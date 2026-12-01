# Mniejsza pamięć dekoderów animacji na kafelkach

Status: zrealizowany 2026-12-01 (wariant W2/W1 zamiast W3, zob. notatki). Pierwotny plan z 2026-11-29. Samodzielny plan, nie epik portu GPUI. Uzupełnia [animation-detection](../animation-detection/README.md), który zmniejszanie pamięci dekodera zostawił poza zakresem.

Przed startem przeczytaj `CLAUDE.md` i [ADR 0058](../../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md).

## Problem

Kafelek z GIF-em, WebP albo APNG gra tylko wtedy, gdy jego dekoder mieści się w `TILE_DECODER_BUDGET` (128 MiB, `media_tagger_client/src/animation.rs`). Pozostałe kafelki pokazują miniaturę (`Opened::NoRoom`, `Animations::decline`).

To, ile zajmuje dekoder, zależy od płótna pliku, a nie od kafelka:

- `FrameSource` (`media_tagger_gpui/src/media/animation.rs`) bierze klatki z `image::AnimationDecoder::into_frames`. Każda klatka to `RgbaImage` o rozmiarze **całego płótna**, złożony przez `image` (usuwanie, przezroczystość, przeplot). Zmniejszenie do rozmiaru kafelka (`reduced`, `AreaReducer`) odbywa się dopiero potem.
- `decoder_bytes(canvas) = szer × wys × 8`: płótno, na którym `image` składa klatki, plus klatka, którą oddaje.
- GIF 1920×1080 zajmuje ok. 16,6 MB, więc w 128 MiB mieści się ich ok. 8. Kafelek ma najwyżej 340 px (`TILE_SIZE_MAX`), czyli ok. 0,46 MB po zmniejszeniu.

Zachowane klatki są już małe (`FRAME_BUDGET` liczy klatki po zmniejszeniu). Za brak miejsca odpowiada wyłącznie dekoder.

## Co wynika ze sprawdzenia drogi przez `image`

**Sprawdzone w naszym kodzie:**

- `image` 0.25.10 nie ma API do składania klatek w mniejszym rozmiarze. `AnimationDecoder` zawsze oddaje pełne płótno, a `reduced()` wręcz wymaga `rgba.len() == canvas`. Przez samo `image` pamięci dekodera nie da się zmniejszyć, można najwyżej oszczędzić kopię.
- `gif` 0.14.2 i `png` 0.18.1 są już **bezpośrednimi** zależnościami `media_tagger_gpui` (`Cargo.toml`). `gif::DecodeOptions` + `read_next_frame` jest już używane w `gif_frames_within` i daje surowe klatki: prostokąt, sposób usuwania, indeks przezroczystości, paletę lokalną. Nowe zależności nie są potrzebne.

**Do potwierdzenia w kroku 0** (wiedza o bibliotekach, której nie sprawdziłem w ich źródłach, bo leżą poza projektem w `~/.cargo/registry`):

- `gif`: klatki w trybie `ColorOutput::Indexed` mają rozmiar prostokąta klatki (1 B/px), a nie płótna. Da się je czytać wiersz po wierszu (`fill_buffer` / `read_into_buffer`).
- `png` 0.18: `next_frame` dla APNG oddaje dane w rozmiarze prostokąta z `FrameControl` (`x_offset`, `y_offset`, `dispose_op`, `blend_op`), bez składania. Składanie robi dopiero `image::codecs::png::ApngDecoder`.
- `image-webp` 0.2: składa klatki w wewnętrznym płótnie i nie ma publicznego API do surowych klatek (`ANMF`). Dla WebP zostaje więc obecna droga.

## Warianty

| # | Wariant | Pamięć dekodera GIF 1080p | GIF-ów 1080p w 128 MiB | Dokładność |
| --- | --- | --- | --- | --- |
| W0 | Dziś: `image`, pełne płótno ×2 | ~16,6 MB | ~8 | dokładnie |
| W1 | Własne składanie w pełnym rozmiarze, jedna kopia RGBA, zmniejszanie wprost z płótna | ~8,3 MB | ~16 | dokładnie |
| W2 | Jak W1, ale płótno indeksowane (1 B/px), gdy GIF ma tylko paletę globalną; inaczej W1 | ~2,1 MB | ~60 | dokładnie |
| **W3** | **Składanie od razu na płótnie w rozmiarze kafelka** | **~0,5–0,9 MB** (płótno docelowe + kopia na „restore to previous”) | **wszystkie 120 (~100 MB)** | przybliżenie na krawędziach zmian |

**Rekomendacja: W3 dla kafelków GIF i APNG.** Lightbox zostaje przy `image`, czyli W0: jest jeden, ma osobny budżet, a przy powiększeniu liczy się dokładność. WebP zostaje przy W0, dopóki `image-webp` nie da surowych klatek.

### Jak działa W3

Składanie na zmniejszonym płótnie, w pikselach z przemnożoną alfą, ten sam podział na bloki co w `AreaReducer`. Dla każdego bloku docelowego klatka daje sumę kolorów nowych, nieprzezroczystych pikseli `S` i ułamek bloku, który przykrywa, `c`. Wynik to `S + (1 − c) · stary_blok`.

- Wynik jest **dokładny**, gdy klatka przykrywa cały blok albo go nie dotyka, czyli w zdecydowanej większości bloków. Przybliżenie pojawia się tylko w blokach na granicy prostokąta klatki i na granicy jej przezroczystych pikseli. Tam „stara” część bloku jest brana jako jego średnia, a nie dokładne piksele.
- Błąd nie rośnie bez końca, bo każdy wynik jest kombinacją wypukłą pikseli z pliku. Jego wielkość mierzy test porównujący z W0 (zob. Testy).
- Usuwanie: `Background` działa jak klatka przezroczysta na prostokącie. `Previous` zapisuje bloki prostokąta przed rysowaniem i przywraca je po klatce. `Keep` nic nie robi.
- APNG `blend_op = Over` z alfą ciągłą: `S` to suma `src + (1 − α_src) · dst` liczona per blok z tym samym przybliżeniem. `Source` działa jak GIF bez przezroczystości.
- Przeplot GIF: wiersze przychodzą w innej kolejności, więc albo akumulator per wiersz docelowy, albo (prościej) bufor indeksów prostokąta klatki, który jest tymczasowy w zadaniu dekodowania i nie wchodzi do budżetu. Wybór w kroku 0.
- Kiedy W3 się opłaca: tylko gdy płótno jest większe od celu, np. `decoder_bytes(canvas) > 4 × target_bytes`. Małe GIF-y idą dalej przez `image`, bez ryzyka różnic.

## Kroki

0. **Spike (bez zmian w produkcji, ignorowany test albo scratch):**
   - potwierdzić API `gif` 0.14 i `png` 0.18 z listy „Do potwierdzenia” (rozmiar surowej klatki, czytanie wierszami, `FrameControl`), a także brak surowych klatek w `image-webp` 0.2;
   - zmierzyć szczytowy RSS i czas dekodowania jednego GIF-a 1920×1080 (kilkanaście klatek) dla W0 i prototypu W3;
   - zmierzyć błąd W3 względem W0 (maks. i średni na kanał) dla zestawu syntetycznych GIF-ów: pełne klatki, małe delty, przezroczystość, `Previous`, `Background`, przeplot, klatka poza płótnem.
   - **Bramka:** jeśli błąd jest widoczny (np. średni > 1/255 albo artefakty na zrzucie), zostajemy przy W1 albo W2 i zapisujemy to w notatkach.
1. **Rdzeń składania w kliencie** (`media_tagger_client`, bez GUI, czysta logika, testy jednostkowe): moduł np. `animation/compose.rs` z `ReducedCanvas` (bloki, `draw_rect`, `clear_rect`, `save/restore_rect`, `snapshot() -> BGRA`). Wspólne z `AreaReducer` tam, gdzie to możliwe, bez drugiej kopii logiki zmniejszania.
2. **Źródła klatek w adapterze** (`media/animation.rs`): `FrameSource` dostaje drugi wariant wewnętrzny: `Image(SendFrames)` (dziś) albo `Reduced(GifComposer | ApngComposer)` na `gif::Decoder` / `png::Reader`. Zostają te same strażniki: `gif_frames_within`, `canvas_within`, `open_regular`, `media::guarded`. Wariant `Reduced` nie potrzebuje `unsafe impl Send`. Wybór wariantu: `Fit::Cover` (kafelek) i warunek opłacalności z W3.
3. **Rachunek pamięci:** `decoder_bytes` zależy od wariantu (W3: `target × 4` plus zapas na `Previous`). `open_within` i `take_frame` (`animations.rs`) używają tej samej funkcji. `TILE_DECODER_BUDGET` zostaje, tylko z nowym komentarzem, bo jest teraz rzadko osiągany.
4. **Pomiar:** `tests/measure/animation_measure.rs` dostaje przypadek 120 kafelków z GIF-ami 1080p: ile gra, ile czeka na miejsce, szczytowy RSS, CPU dekodowania, czas kroku UI (średni i p95). Porównanie przed i po.
5. **Dokumentacja:** ADR 0067 (składanie na zmniejszonym płótnie dla kafelków; odrzucone: W1, W2, dekodowanie WebP przez własny parser, W3 w lightboxie). `docs/frontend/gpui-architecture.md` („Animated pictures”) i indeks `docs/adr/README.md`. W ADR 0058 zmienia się tylko status/odnośnik zgodnie z `docs/adr/README.md`.

## Związek z planem animation-detection

- Jego decyzja B3 (limity z dostępnej pamięci, `MEDIATAGGER_ANIMATION_MEMORY_MIB`) zakłada 120 × 16,6 MB ≈ 1,9 GiB samych dekoderów. Po W3 te same 120 kafelków zajmuje ok. 0,1 GiB, więc B3 przestaje być potrzebne do celu „120 naraz” i zostaje tylko dla `FRAME_BUDGET` (cykle trzymane w całości) oraz WebP.
- **Kolejność:** najpierw ten plan, potem pomiar, a dopiero na jego podstawie liczby B3 albo rezygnacja z B3. Wtedy odpada też pytanie o opcję limitu w ustawieniach: wystarczy zmienna do eksperymentów.

## Poza zakresem

- Animowany WebP na zmniejszonym płótnie (wymaga surowych klatek z `image-webp` albo własnego parsera `ANMF`, co oznacza nową decyzję).
- Lightbox (zostaje przy `image`).
- Opcja limitu w ustawieniach UI.
- Animacja płócien ponad `DecodeBudget::LIGHTBOX` (follow-up ADR 0058). W3 mógłby to otworzyć dla kafelków, ale to osobna decyzja, bo strażnik dziś chroni też przed złośliwymi plikami.

## Dozwolone nowe zależności

- Brak. `gif` i `png` są już bezpośrednie. Każda inna zależność: zatrzymaj się i zgłoś.

## Testy

- **klient, jednostkowe** (`ReducedCanvas`): klatka przykrywająca blok w całości daje wynik dokładny; brak zmiany daje wynik bez zmian; `Background`, `Previous`, `Keep`; prostokąt poza płótnem i częściowo poza nim; przezroczystość binarna i ciągła (`Over`); płótno 1×1 i cel 1×1; brak przepełnienia przy 65 535 px.
- **adapter, `media::animation`:** GIF i APNG przez W3 względem `image` (W0) po zmniejszeniu: identyczne na klatkach pełnych, w granicy błędu na deltach; liczba klatek, opóźnienia, liczba odtworzeń i `rewind` takie same jak dziś; obcięty plik gra do miejsca uszkodzenia, jak dziś; strażnik ramek ponad budżet działa.
- **okno:** `animation_window` i `lightbox_*` zielone. Kafelek dużego GIF-a gra przy budżecie, w którym W0 dawało `NoRoom`.
- **pomiar:** `animation_measure` (ignorowany, release), wynik w notatkach i w ADR 0067.

```bash
cargo fmt --manifest-path src-gpui/Cargo.toml --all -- --check
cargo clippy --manifest-path src-gpui/Cargo.toml --all-targets --all-features --locked -- -D warnings
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_client
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui
cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_gpui --features measure --test measure animation_measure -- --ignored --nocapture
```

Na koniec `bun run test:all` jako bramka.

## Ryzyka

- **Własne składanie GIF/APNG** może się rozjechać z `image` na nietypowych plikach (brak palety globalnej, usuwanie pierwszej klatki, zerowe opóźnienia, klatki poza płótnem). Ograniczenie: testy porównawcze z `image`, warunek opłacalności (małe pliki idą starą drogą), `Step::Failed` przechodzi w miniaturę jak dziś.
- **Widoczne przybliżenie W3** na kontrastowych krawędziach ruchomych obiektów. Ograniczenie: bramka w kroku 0, a w razie wyniku negatywnego W2 jako wariant dokładny.
- **CPU:** W3 przegląda każdy piksel prostokąta klatki, tak jak dziś `image` przy składaniu, ale bez kopii całego płótna i bez zmniejszania całej klatki. Spodziewany jest zysk, ale potwierdza go dopiero pomiar.

## Status

Zrealizowany 2026-12-01.

## Notatki z realizacji

- **Krok 0 i bramka.** `gif` 0.14 (`ColorOutput::Indexed`, `read_next_frame`: klatka w rozmiarze prostokąta, już w kolejności wierszy przy przeplocie, paleta lokalna widoczna także przy `skip_frame_decoding`) i `png` 0.18 (`next_frame` w rozmiarze `fcTL`, `frame_control` po klatce, `frame_control` równe `None` przed pierwszą klatką, gdy obraz domyślny nie należy do animacji) potwierdzone testami w projekcie. W3 zaimplementowany i porównany z W0: na syntetycznych wzorach z gęstą przezroczystością średni błąd 1,3–2,4/255, a na GIF-ie zoptymalizowanym tak, jak robią to optymalizatory (tylko zmienione piksele, reszta przezroczysta), widoczna smuga za poruszającym się obiektem i błąd do 51/255. Bramka nie przeszła, więc zgodnie z planem przyjęty został wariant dokładny.
- **Wdrożone: W2 + W1** (`CompactCanvas` w `media_tagger_client::animation`, kompozytory w `media_tagger_gpui::media::animation`). GIF bez palet lokalnych: indeks i bit „narysowany” na piksel (1,125 B/px, 2,3 MB dla 1080p). GIF z paletą lokalną i APNG: RGBA (4 B/px, 8,3 MB). Klatka redukowana tym samym `AreaReducer`. Tylko kafel (`Fit::Cover`) i tylko płótno, które przez `image` zajęłoby co najmniej 1 MiB (`COMPACT_FROM`); lightbox, małe płótna i WebP zostają przy `image`. Porównanie z `image`: każda klatka różni się najwyżej o 1/255 (zaokrąglenie mieszania APNG).
- **ADR:** numer 0065 był zajęty, więc decyzja jest w [ADR 0066](../../adr/0066-gpui-tiles-compose-large-gifs-on-a-compact-canvas.md). W3 jest tam opisany jako odrzucony.
- **Pomiar** (`animation_measure`, 120 GIF-ów 1920 × 1080, 12 klatek): przy budżetach z E20 gra 57 kafli (przez `image` około 7), a przy limitach z planu animation-detection dla 4, 8 i 16 GiB wszystkie 120. Tabela w `docs/frontend/gpui-architecture.md` („Animated pictures”).
