# Wykrywanie animacji przy skanie i limity pamięci animacji kafelków

Status: zrealizowany 2026-12-01. Pierwotny plan z 2026-11-29. Samodzielny plan, nie epik portu GPUI. Port zakończył się przełączeniem E22.

Przed startem przeczytaj `CLAUDE.md`, [ADR 0058](../../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md). Tauri, Solid i kontrakt wire już nie istnieją, więc `AssetSummary` jest modelem rdzenia czytanym tylko przez port `Backend` klienta.

## Cel

Zamknąć dwie luki zostawione przez animację GIF, WebP i APNG (E20, ADR 0058):

1. Kafel animowanego WebP i APNG gra od pierwszego wyświetlenia, a nie dopiero po otwarciu pliku w lightboxie (`Animations::remember_animated`).
2. Pamięć na animacje kafelków zależy od pamięci maszyny, a nie od sztywnych 128 MiB (`TILE_DECODER_BUDGET`) i 256 MiB (`FRAME_BUDGET`). Cel: ok. 120 animacji naraz w siatce, także dużych GIF-ów 1080p, bez zamrażania żadnej z nich. Granice limitów będą jeszcze dostrajane w przyszłości, więc wartości siedzą w jednym miejscu i da się je nadpisać.

## Decyzje

| # | Pytanie | Decyzja | Uzasadnienie |
| --- | --- | --- | --- |
| B1 | Jak kafel dostaje ścieżkę animowanego obrazu | Nowa kolumna `assets.is_animated` tylko w bazie. `preview_path` w `AssetSummary` i `AssetDetails` oznacza teraz „kafel może grać z oryginału”: `path` dla `gif`, `video` (tylko podsumowanie, jak dziś) i `image` z `is_animated = 1`. Bez nowego pola w modelu. | Jedynym konsumentem jest kafel GPUI, który potrzebuje ścieżki, a nie flagi. Stan „nieznane” (NULL) nie ma konsumenta: bez ścieżki kafel i tak nie sprawdzi nagłówka. Bez zmian w kilkudziesięciu literałach `AssetSummary` w testach i scenariuszach. Model lightboxa już bierze `preview_path` jako ścieżkę do czasu szczegółów (`lightbox/model.rs`), więc animowany obraz pokaże się wcześniej, tak jak dziś GIF. Decyzja Claude 2026-11-29 (użytkownik zostawił wybór). |
| B2 | Jak wypełnić istniejące wiersze | Nowe i zmienione pliki: indexer przy skanie. Istniejące wiersze z NULL: use case w tle `backfill_animation_flags` w rdzeniu, wywoływany partiami przez klienta po starcie (po skanie startowym, jeśli jest), po każdym skanie i po przywróceniu backupu. Bez `scan_lock`; zapis z warunkiem na odcisk pliku (CAS); bez nowej wartości `performance_schema_version`. | Skan startowy jest domyślnie wyłączony (`auto_scan_on_startup = 0`), więc backfill tylko przy skanie zostawiłby większość bibliotek z NULL na zawsze. Praca jest idempotentna i tania, gdy nie ma czego robić (indeks częściowy). Bez podbicia `performance_schema_version` walidator backupu i stare buildy nie widzą nowej wartości (`schema.rs` przyjmuje `BETWEEN 0 AND 4`). Decyzja Claude 2026-11-29 (użytkownik zostawił wybór). |
| B3 | Jak liczyć limity pamięci | Raz na starcie: `A = min(MemAvailable, memory.max − memory.current z cgroup v2, gdy jest limit)`; pula `P = clamp(A × 0,35; 384 MiB; 4 GiB)`; dekodery kafelków `128 MiB + 60 % (P − 384 MiB)`, budżet klatek `256 MiB + 40 % (P − 384 MiB)`. Nadpisanie puli zmienną `MEDIATAGGER_ANIMATION_MEMORY_MIB`. Wynik w logu startu i w sondzie E2E. Bez okresowego przeliczania. | Podłoga to dzisiejsze wartości, więc słaba maszyna zachowuje się jak po E20. Przy A ≈ 10 GiB (typowe 16 GB RAM) dekodery dostają ok. 2 GiB, a 120 dekoderów 1080p to ok. 1,9 GiB (`decoder_bytes` = 1920 × 1080 × 8 B). Wartości są startowe: ustala je pomiar, a dostrajanie to osobne zadanie na przyszłość, stąd jedno miejsce w kodzie i zmienna do eksperymentów. Liczenie dynamiczne odrzucone jako ryzyko bez zmierzonej potrzeby. Decyzja Claude 2026-11-29 (użytkownik zostawił wybór). |
| B4 | Zakres wykrywania i ADR-y | Tylko WebP i PNG. GIF zostaje zawsze kandydatem jak w E20. Dwa ADR-y: 0065 (kolumna, wykrywanie, semantyka `preview_path`, backfill) i 0066 (limity zależne od pamięci; zastępuje część „Consequences” ADR 0058 o `TILE_DECODER_BUDGET`). | Liczenie klatek GIF wymaga przejścia przez plik; dekoder GIF i tak rozpoznaje jedną klatkę. Decyzja użytkownika 2026-11-29. |

## Zakres

### Rdzeń: wykrywanie z nagłówka

- **Jeden parser.** Dziś wykrywanie siedzi w kliencie (`media_tagger_client::animation::is_animated`, `apng_control`, `webp_anim`), a rdzeń nie może importować klienta. Parsery nagłówka (bez IO na bajtach i wariant na `Read + Seek`) przenieść do nowego czystego modułu rdzenia, np. `media_tagger_core::media_header`, a klient i adapter używają go zamiast własnej kopii. Moduł dopisać do listy modułów rdzenia, które klient może importować (`PORT_SHARED_CORE_MODULES` w `tests/core/architecture_boundaries.rs`, obok `models` i `error`), z komentarzem i zapisem w ADR 0065. Druga kopia parsera jest niedozwolona.
- **PNG:** przejść nagłówki chunków od sygnatury (długość + typ, dane pomijane przez `seek`) do `acTL` albo `IDAT`; animowany tylko przy `acTL` przed `IDAT` z `num_frames > 1`. Limit przejścia (np. 64 chunki albo 1 MiB pozycji), po którym wynik to „nieanimowany”. Duży `iCCP` albo `tEXt` przed `acTL` nie może dać fałszywego „nie”.
- **WebP:** `RIFF`…`WEBP`, `VP8X` z bitem animacji albo chunk `ANIM`; odczyt najwyżej kilkudziesięciu bajtów. `VP8 ` i `VP8L` to nieanimowany.
- **Indexer** (`indexer.rs`, `build_asset`): dla `kind == "image"` z rozszerzeniem `png` albo `webp` ten sam odczyt co wymiary (jedno otwarcie pliku, jeśli się da; inaczej drugi odczyt kilku kB). `jpg`, `jpeg` i `bmp` od razu dostają `0`. `gif` i `video` mają NULL (nie dotyczy). Błąd odczytu nagłówka daje NULL i nie jest błędem skanu: to opcjonalne metadane jak wymiary, więc nie zmienia kompletności rootu ani `failed` (reguła z `.claude/rules/scanning.md`).
- **Upsert** (`db/scan_membership.rs`, `upsert_asset_with_fingerprint`): `is_animated` w `INSERT` i w `ON CONFLICT … DO UPDATE`, więc zmieniony plik dostaje nową wartość. Dotknięcie niezmienionego pliku (touch) nie zmienia kolumny.

### Rdzeń: schemat i zapytania

- `init_schema` (`db/schema.rs`): `ALTER TABLE assets ADD COLUMN is_animated INTEGER CHECK(is_animated IN (0, 1))` (nullable), dodawane idempotentnie wzorcem istniejących kolumn. Indeks częściowy dla backfillu, np. `CREATE INDEX IF NOT EXISTS idx_assets_animation_unprobed ON assets(id) WHERE kind = 'image' AND is_animated IS NULL`. Bez zmiany `user_version`, wersji manifestu backupu i `performance_schema_version`.
- Zapytania podsumowań (`db/queries.rs`, `CASE WHEN kind IN ('gif', 'video') …`) i szczegółów (`CASE WHEN kind = 'gif' …`) dostają `OR (kind = 'image' AND is_animated = 1)`. Sprawdzić wszystkie inne miejsca, które budują `preview_path` (`rg preview_path` w rdzeniu, sesje zapytań, zaznaczenie, duplikaty).
- **Rewizja biblioteki:** zmiana `is_animated` na `1` zmienia `preview_path`, czyli wynik zapytania, więc podbija rewizję w tej samej transakcji. Zapis `0` wyniku nie zmienia i rewizji nie podbija. Skan podbija jak dotąd (`ScanRevisionThrottle`).

### Rdzeń: backfill

- Use case `usecases::assets::backfill_animation_flags` (nazwa do potwierdzenia), synchroniczny, jedna partia na wywołanie:
  1. przejść przez maintenance gate i pulę połączeń jak inne prace w tle; `yield_to_user_writes()` przed transakcją;
  2. jednym `UPDATE` bez IO oznaczyć `0` partię wierszy `image` z NULL, które nie są `.png` ani `.webp` (po rozszerzeniu ścieżki, bez rozróżniania wielkości liter);
  3. odczytać do 512 wierszy `.png` i `.webp` z NULL i `id > kursor` razem z `size_bytes` i `fingerprint_mtime_ns`, poza transakcją przeczytać ich nagłówki;
  4. w jednej transakcji zapisać wyniki z warunkiem `is_animated IS NULL AND size_bytes = ? AND fingerprint_mtime_ns = ?` (plik, który skan zmienił w międzyczasie, jest pomijany) i podbić rewizję, jeśli choć jeden wiersz dostał `1`;
  5. zwrócić `{ next_cursor, probed, animated, more }`. Plik, którego nie da się przeczytać (root offline), zostaje NULL; kursor gwarantuje, że jeden przebieg kończy się po jednym przejściu, a kolejny przebieg (następny start, skan albo przywrócenie) spróbuje ponownie.
- Bez `scan_lock`: CAS po odcisku wystarcza, a skan i backfill nie blokują się nawzajem. Backup i przywracanie wykluczają backfill przez maintenance gate.

### Klient

- Port `Backend`: metoda `backfill_animation_flags(cursor) -> BackendResult<AnimationBackfill>`, implementacja w `backend/core_backend.rs`, linia w `fake_backend!`, test w `backend/core_tests.rs` (reguła z `.claude/rules/gpui-port.md`).
- Mały runner (np. w `runtime.rs` albo osobny moduł obok `startup_scan.rs`): jeden przebieg naraz; start po starcie aplikacji (po zakończeniu skanu startowego, jeśli ten ruszył), po każdym skanie i po przywróceniu backupu; jedna partia na `Dispatch::call`, następna dopiero po odpowiedzi, więc wątek wykonawcy nie jest trzymany przez cały przebieg; żądanie w trakcie przebiegu zaznacza tylko „przejdź jeszcze raz”. Praca jest liczona w `exec/watch.rs`, więc sonda E2E czeka na nią jak na inne prace backendu.
- Odświeżenie kafli przychodzi samo: podbita rewizja daje `Stale` i odświeżenie strony z nowym `preview_path`.
- **Limity pamięci (czysta logika):** w `animation.rs` typ, np. `AnimationMemory { frames, tile_decoders }`, liczony funkcją `from_available(bytes, override_mib)` według B3. Stałe `FRAME_BUDGET` i `TILE_DECODER_BUDGET` zostają podłogami pod nowymi nazwami albo z komentarzem; ułamek, sufit i podział 60/40 jako nazwane stałe w jednym miejscu.

### Adapter GPUI

- `views/gallery.rs`: kafel `image` gra z `preview_path` tak jak `gif`. `remember_animated` zostaje jako zapasowa droga dla wierszy jeszcze bez sprawdzenia (NULL), np. w trakcie pierwszego backfillu na wolnym dysku; jego wykrywanie korzysta ze wspólnego parsera.
- Odczyt pamięci w adapterze, np. `media_tagger_gpui::memory`: `MemAvailable` z `/proc/meminfo`, cgroup v2 z `/proc/self/cgroup` → `/sys/fs/cgroup/<ścieżka>/memory.max` i `memory.current` (`max` = brak limitu). Brak plików albo błąd parsowania daje podłogi. Parsowanie na tekście, testowane bez systemu plików.
- `Animations` (`animations.rs`) przyjmuje `AnimationMemory` z boot/runtime zamiast stałych (`with_budgets` już istnieje). Jedna linia do stderr na starcie z A, P i oboma limitami.
- Sonda E2E: nowy fakt, np. `animationMemory: { frames, tileDecoders }` (bajty). Zmienia razem `probe.rs`, tabelę „State probe” w `docs/development/testing.md` i test `a_snapshot_has_the_documented_members` (ADR 0053).

### Pomiar

- `tests/measure/animation_measure.rs` (ignorowany, release): drugi przypadek ze 120 kaflami dużych GIF-ów (1920 × 1080, kilkanaście klatek; kilka wygenerowanych plików powtórzonych na kaflach, jeśli wygenerowanie 120 jest za drogie), z limitami z `from_available` dla wstrzykniętego A (np. 4, 8 i 16 GiB) i z rzeczywistego odczytu. Raport: czas kroku UI (średnia, p95), CPU dekodowania, szczyt RSS, bajty dekoderów i klatek, liczba grających animacji i kafli czekających na miejsce. Wynik w `docs/frontend/gpui-architecture.md` („Animated pictures”) i w ADR 0066; na tej podstawie potwierdzone albo zmienione ułamek, sufit i podział.

### Dokumentacja i ADR

- ADR 0065 (kolumna `is_animated`, wykrywanie bez ffmpeg, semantyka `preview_path`, backfill z CAS, moduł nagłówka współdzielony z klientem). Odrzucone: pole `is_animated` w `AssetSummary`, backfill tylko przy skanie, nowa wartość `performance_schema_version` z backfillem w `init_schema` (odczyt plików blokowałby start), wykrywanie GIF.
- ADR 0066 (limity z pamięci): odrzucone liczenie dynamiczne i sztywne większe stałe. Zastępuje fragment ADR 0058 o 128 MiB i „Follow-up” o rozpoznawaniu WebP/APNG (ADR 0058 bez zmian treści, status w indeksie wg `docs/adr/README.md`).
- `docs/subsystems/database.md` (kolumna, indeks, semantyka, zgodność), `docs/subsystems/scanning-and-indexing.md` (wykrywanie, opcjonalne metadane, backfill, sekcja testów), `docs/subsystems/data-safety-and-portability.md` (backup ze starą i nową kolumną), `docs/subsystems/library-query-and-gallery.md` (`preview_path`), `docs/frontend/gpui-architecture.md` (kafle WebP/APNG, limity, pomiar), `docs/development/testing.md` (fakt sondy, nowe testy), `docs/architecture/system-overview.md` (lista modułów rdzenia dostępnych dla klienta, jeśli ją wymienia), `docs/adr/README.md`. Zmienna `MEDIATAGGER_ANIMATION_MEMORY_MIB` tam, gdzie opisane są inne `MEDIATAGGER_*`.

### Zgodność wstecz

- **Stara baza:** `init_schema` dodaje kolumnę (NULL wszędzie); backfill wypełnia ją po starcie.
- **Przywrócenie starego backupu:** bundle bez kolumny przechodzi walidację (kolumna nie jest wymagana w `validate_backup_schema`), `init_schema` w stagingu ją dodaje, runner uruchamia backfill po przywróceniu. Bundle z kolumną: wartości zostają, a walidacja sprawdza typ i zakres (0, 1, NULL).
- **Starsza wersja aplikacji na nowej bazie:** dodatkowa kolumna jest ignorowana, bo `INSERT` wymieniają kolumny z nazwy. Jej upsert zmienionego pliku nie aktualizuje `is_animated`, więc flaga może być nieaktualna. Skutek jest nieszkodliwy: fałszywe „tak” to kafel, którego dekoder zobaczy jedną klatkę (stan Still z E20), a fałszywe „nie” to kafel statyczny do odczytu w lightboxie. Zapis w ADR 0065. `performance_schema_version` się nie zmienia, więc starszy walidator przyjmuje nowe backupy.

## Poza zakresem

- Wykrywanie animacji GIF i nowe rozszerzenia (np. `.apng`): `detect_kind` bez zmian.
- Dynamiczne limity pamięci i dalsze dostrajanie liczb (zadanie na przyszłość; ten plan daje mechanizm i wartości startowe z pomiaru).
- Zmniejszenie pamięci samego dekodera (płótno w pełnym rozmiarze, dwie kopie; redukcja wiersz po wierszu) i animacja płócien ponad budżet lightboxa (follow-up ADR 0058).
- Animacja w miniaturach z ffmpeg.

## Źródła

Kod:
- `src-gpui/crates/media_tagger_core/src/indexer.rs`, `db/schema.rs`, `db/queries.rs`, `db/scan_membership.rs`, `services/scan_service.rs`, `services/backup_service.rs`, `usecases/assets.rs`, `tests/core/architecture_boundaries.rs`
- `src-gpui/crates/media_tagger_client/src/animation.rs`, `backend.rs`, `backend/core_backend.rs`, `startup_scan.rs`, `runtime.rs`
- `src-gpui/crates/media_tagger_gpui/src/animations.rs`, `views/gallery.rs`, `media.rs`, `media/animation.rs`, `tests/measure/animation_measure.rs`

Dokumenty: [ADR 0058](../../adr/0058-gpui-animated-pictures-stream-reduced-frames-within-one-frame-budget.md), [notatki E20](E20-gif-animation.md#notatki-agentów), `docs/subsystems/database.md` („Safe change checklist”), `docs/subsystems/scanning-and-indexing.md` („Safe change checklist”), `docs/subsystems/data-safety-and-portability.md`, `docs/frontend/gpui-architecture.md`.

## Kryteria akceptacji

- Po skanie świeżej biblioteki kafel animowanego WebP i APNG gra bez otwierania lightboxa; statyczny PNG/WebP i JPEG nie otwierają dekodera animacji.
- Istniejąca biblioteka (kolumna NULL) po starcie bez skanu dostaje flagi z backfillu; animowane kafle zaczynają grać po odświeżeniu zapytania, a rewizja jest podbijana tylko przy partiach, w których coś dostało `1`.
- Backfill nie nadpisuje wiersza zmienionego przez skan w trakcie (CAS), nie zapętla się na nieczytelnych plikach i nie blokuje skanu ani zapisów użytkownika.
- `init_schema` uruchomione dwa razy, stara baza bez kolumny, bundle bez kolumny i z kolumną: zielone testy; `performance_schema_version`, `user_version` i wersja manifestu bez zmian.
- Jeden parser nagłówka w rdzeniu, używany przez indexer, klienta i adapter; `architecture_boundaries` przepuszcza tylko ten nowy moduł.
- Limity: przy podłodze takie same jak po E20 (256 MiB klatek, 128 MiB dekoderów); przy wstrzykniętych 8 GiB dostępnej pamięci pomiar 120 GIF-ów 1080p nie ma żadnego kafla czekającego na miejsce dekodera, a bajty klatek i dekoderów nie przekraczają swoich limitów. Wynik pomiaru zapisany w `gpui-architecture.md` i ADR 0066.
- ADR 0065 i 0066 w indeksie; strony z sekcji „Dokumentacja i ADR” zaktualizowane w tej samej zmianie.

## Dozwolone nowe zależności

- brak. Odczyt pamięci przez `std::fs` (bez `sysinfo`, `procfs` i podobnych). Każda inna zależność: zatrzymaj się i zgłoś `blocked`.

## Testy i sprawdzenia

Sprawdzenia po zmianie (każda komenda cargo z `--locked`):

```bash
cargo fmt --manifest-path src-gpui/Cargo.toml --all -- --check
cargo clippy --manifest-path src-gpui/Cargo.toml --all-targets --all-features --locked -- -D warnings
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core      # z architecture_boundaries i backend_integration
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_client
cargo test --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui
# pomiar (ignorowany, release, uruchamiany osobno):
cargo test --manifest-path src-gpui/Cargo.toml --locked --release -p media_tagger_gpui --features measure --test measure animation_measure -- --ignored --nocapture
```

Na koniec `bun run test:all` jako bramka.

Testy do napisania (najniższa warstwa, która dowodzi):
- **rdzeń, jednostkowe:** parser: APNG z `acTL` (2 klatki), `acTL` z 1 klatką, `acTL` po `IDAT`, duży `iCCP` przed `acTL`, zwykły PNG, obcięty plik, limit przejścia; WebP: `VP8X` z bitem animacji, `ANIM`, `VP8 `, `VP8L`, obcięty RIFF; indexer: wartości 1/0/NULL dla APNG, PNG, animowanego i zwykłego WebP, JPEG, GIF, wideo i nieczytelnego nagłówka (bez wpływu na `failed` i kompletność); upsert aktualizuje flagę przy zmianie odcisku, touch jej nie rusza; `init_schema` dwukrotnie i na bazie bez kolumny; `preview_path` w podsumowaniu i szczegółach dla `image` z 1/0/NULL; backfill: oznaczanie bez IO, partia 512 z kursorem, CAS po odcisku, rewizja tylko przy `1` i w tej samej transakcji (test wycofania), nieczytelny plik zostaje NULL i przebieg się kończy; backup: przywrócenie bundla bez kolumny i z kolumną, walidacja wartości spoza 0/1;
- **`backend_integration`:** skan → stara baza z wyzerowaną kolumną → backfill → sesja zapytania `Stale` → odświeżone podsumowanie ma `preview_path`;
- **klient:** metoda portu (`core_tests.rs`, fake), runner (start po starcie i po skanie startowym, po skanie i przywróceniu, jeden przebieg naraz, „jeszcze raz” w trakcie, partie do `more = false`), `AnimationMemory::from_available` (podłoga, sufit, podział, nadpisanie, A = 0);
- **adapter:** parsowanie `/proc/meminfo` i cgroup (`max`, liczba, brak plików); okno: kafel `image` z `preview_path` gra bez lightboxa, kafel `image` bez niego nie otwiera dekodera; `Animations` z wstrzykniętymi limitami; fakt sondy;
- **pomiar:** `animation_measure` z dużymi GIF-ami (ignorowany, release), uruchomiony raz przez implementera; wynik w notatkach.

## Scenariusze

- Bez nowych scenariuszy. Opcjonalnie: seed `control` z animowanym WebP i APNG, jeśli test `e2e/gpui` ma sprawdzić kafel w prawdziwym oknie (wtedy wpis w trzech miejscach wg `.claude/rules/gpui-port.md`).

## Ryzyka

- **Pierwszy backfill na dużej bibliotece na HDD:** setki tysięcy odczytów nagłówków to minuty IO w tle. Ograniczenia: partie, `yield_to_user_writes`, jedna partia na wywołanie wykonawcy, `remember_animated` jako droga zapasowa w trakcie.
- **Fałszywe „nie” dla PNG z dużymi chunkami przed `acTL`:** dlatego przejście po nagłówkach chunków z `seek`, a nie stałe okno bajtów; test z dużym `iCCP`.
- **Ślepy zaułek przy nieczytelnych plikach:** NULL bez znacznika próby oznacza ponowną próbę przy każdym przebiegu; to koszt jednego `open` na plik i przebieg, akceptowalny. Jeśli pomiar pokaże inaczej, osobny znacznik próby to nowa decyzja.
- **cgroup v1 i nietypowe środowiska (Flatpak, kontenery):** brak odczytu daje podłogi, czyli zachowanie z E20, a nie błąd.
- **Pamięć dekoderów zostaje duża** (pełne płótno, dwie kopie): 120 GIF-ów 1080p to ok. 1,9 GiB nawet przy dobrych limitach; na maszynie z małą pamięcią część kafli dalej czeka na miejsce (miniatura, jak w E20). To świadome; redukcja dekodera jest poza zakresem.
- **Zmiana wspólnego parsera** dotyka lightboxa (`media.rs`, `media/animation.rs`): testy `animation_window`, `lightbox_*` i `media::animation` muszą zostać zielone.

## Status

Zrealizowany 2026-12-01.

## Notatki z realizacji

- **Numery ADR:** 0065 był już zajęty (profil testów), więc kolumna i wykrywanie są w [ADR 0067](../../adr/0067-animated-webp-and-png-told-by-their-header-at-indexing.md), a limity z pamięci w [ADR 0068](../../adr/0068-gpui-animation-budgets-from-the-memory-the-machine-has.md). Zwarte płótno z planu animation-decoder-memory ma ADR 0066.
- **Parser:** `media_tagger_core::media_header` (liczniki pętli, `is_animated` nagłówka, `read_is_animated` z przejściem po chunkach PNG przez `seek`, limit 64 chunków). Klient i adapter używają go przez `media_tagger_client::animation`; `PORT_SHARED_CORE_MODULES` = `models`, `error`, `media_header`.
- **Zapis przy skanie:** flaga jest w `IndexedItem::is_animated`, a nie w `NewAsset`, żeby nie zmieniać kilkudziesięciu literałów. `upsert_indexed_asset` ją zapisuje; `upsert_scanned_asset` i `upsert_asset` przekazują `None`, co zostawia flagę niezmienionego pliku.
- **Backfill:** `backfill_animation_flags_service` (partie po 512) i runner `media_tagger_client::animation_backfill` w `AppRuntime`. Start po odpowiedzi skanu startowego (po odświeżeniach), po każdym udanym skanie (`SettingsReply::Scanned`) i po przywróceniu (`BundleImported`). Przebieg, który oznaczył animację, kończy się `refresh_library`, bo sama podbita rewizja odświeża dopiero przy następnym odczycie strony. Praca liczy się w `exec/watch.rs` sama, bo idzie przez wykonawcę.
- **Zgodność wstecz, poprawka:** starsza wersja aplikacji po zmianie pliku zostawia starą flagę, a obecna nie poprawi jej, dopóki plik nie zmieni się znowu (wiersz ma już nowy odcisk). Zapisane w ADR 0067.
- **Pomiar:** `animation_measure` ma przypadki 120 × GIF 1920 × 1080 przy podłodze oraz przy 4, 8 i 16 GiB. Od 4 GiB nie czeka żaden kafel, bajty klatek i dekoderów mieszczą się w limitach. Ułamek 35 %, sufit 4 GiB i podział 60/40 zostają jako wartości startowe.
- **Nie zrobione:** seed `control` z animowanym WebP/APNG dla testu w prawdziwym oknie (plan oznaczał go jako opcjonalny).
