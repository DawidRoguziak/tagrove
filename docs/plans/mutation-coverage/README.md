# Pokrycie mutacyjne rdzenia i klienta

Plan wieloetapowy. Stan: **wszystkie etapy zrobione: 0 (przygotowanie), R1–R7 (cały rdzeń) i K1–K13 (cały klient).** Cel: przejść całym `cargo xtask mutants` po `media_tagger_core` i `media_tagger_client` w grupach, które da się uruchomić, przejrzeć i naprawić w jednym podejściu, i dopisać testy tam, gdzie przeżyły mutanty, które znaczą brakujący test.

## Stan wyjściowy

- `cargo xtask mutants --all --list` (2026-12-06): **12 892 mutanty**, z czego core 2 973, client 9 919. Adapter GPUI jest poza zakresem (ADR 0073).
- Po etapie 0 (dublery testowe klienta w `exclude_globs`): **12 782 mutanty**, core 2 973, client 9 809.
- Dotąd mutanty szły tylko po diffie (`/review-changes --mutants`). Pełnego przebiegu żadnej skrzyni nie było.
- Koszt wg testing.md: ok. 20–25 s na mutanta rdzenia i ok. 3 s na mutanta klienta, dzielone przez `--jobs`. Przy `--jobs 4` cały core to ok. 4,5 h, cały client ok. 2 h. Stąd podział na 20 grup.
- Uwaga techniczna: w `--file` znak `*` przechodzi przez `/` (`search/*.rs` łapie też podkatalogi). Dlatego grupy z wyjątkami (K3, K6) wyliczają pliki jawnie. Liczby z tabeli sprawdzono `--list` z dokładnie tymi poleceniami. Wszystkie 20 grup daje razem 12 892 mutanty, bez powtórzeń i bez luk; po etapie 0 razem 12 782 (K1 i K7 bez dublerów testowych, sprawdzone `--list`).

## Zasady

1. **Testy, nie kod.** Etap dopisuje testy. Kod produkcyjny zmienia tylko wtedy, gdy mutant ujawnił prawdziwy błąd (poprawka plus test regresyjny), albo gdy test jest niemożliwy bez minimalnego szwu. Każdą taką zmianę opisuje commit.
2. **Najniższa warstwa, która to dowodzi** (tabela „Choosing the test level” w `docs/development/testing.md`): test jednostkowy rdzenia, moduł binarki `core`, test portu w `backend/core_tests.rs`, test modelu z `FakeBackend` i `ManualExecutor`. Testy mają sprawdzać zachowanie, a nie odtwarzać implementację tylko po to, żeby zabić mutanta.
3. **Klasyfikacja ocalałych** (`missed` i `timeout`), każdy trafia do jednej klasy:
   - **test** – brakuje testu: porównanie, gałąź, wynik. Do zabicia w tym etapie.
   - **błąd** – mutant pokazał, że kod jest źle. Poprawka plus test.
   - **równoważny** – mutacja nie zmienia zachowania (np. `<` na `<=` przy wartości, która nie może być równa).
   - **szum** – log, `Debug`, tekst komunikatu, stała rozmiaru czy limitu bez obserwowalnego progu, czysto wizualna wartość.
   - **timeout** – osobno: albo pętla, którą test powinien wykryć (klasa **test**), albo koszt testu (wtedy **szum**, z uzasadnieniem).
4. **Rejestr.** Ocaleni z klas **równoważny** i **szum** trafiają do `docs/plans/mutation-coverage/survivors.md`: etap, plik:linia, mutacja, klasa i jedno zdanie uzasadnienia. Dzięki temu kolejny przebieg nie wymaga ponownej oceny. Bez prywatnych ścieżek i danych.
5. **Bez nowej zależności.** Nie dodajemy skrzynki `mutants` (`#[mutants::skip]`). Trwałe wykluczenie to wpis `exclude_re` w `src-gpui/.config/mutants.toml`, tylko dla mutantów udowodnionych jako równoważne i tylko wtedy, gdy wracają przy każdym przebiegu. Przy tym aktualizujemy testing.md.
6. **Jeden przebieg naraz.** Runner bierze `src-gpui/target-mutants/active.lock`. Przebiegu rdzenia nie łączymy z `test:e2e:gpui` ani z innym ciężkim buildem, bo testy zależne od czasu łapią wtedy fałszywe timeouty.
7. **Modele:** Opus prowadzi etap, robi triage, bierze etapy trudne (kolumna „Wykonawca”) i końcowy przegląd. Sonnet (effort high) dopisuje testy w pozostałych. Bez Fable i bez worktree.

## Przebieg jednego etapu

1. **Przygotowanie.** Drzewo czyste, testy skrzyni zielone. `--list` z poleceniem etapu daje liczbę z tabeli; jeśli kod się zmienił, nowa liczba trafia do stanu realizacji.
2. **Przebieg mutacyjny.** Polecenie etapu z sekcji „Grupy”. Rdzeń biegnie w tle; cała grupa idzie w jednym przebiegu. Po przebiegu `summary.json`, `missed.txt`, `timeout.txt` i `caught.txt` kopiujemy do `src-gpui/target-mutants/stages/<etap>/` (ignorowane), bo następny przebieg nadpisuje `run/`.
3. **Triage (Opus).** Ocaleni pogrupowani po funkcjach, każdy dostaje klasę z zasady 3. Wynik to lista „do zabicia” z wybraną warstwą testu i zestawem testów na funkcję.
4. **Poprawki (wykonawca etapu).** Testy dla klas **test** i **błąd**. Po nich testy skrzyni (`cargo xtask test:backend` albo `test:client`), `rust:fmt` i `rust:clippy`.
5. **Ponowny przebieg.** Ta sama grupa z `--re`, zawężonym do funkcji, w których były ocalałe (dla klienta można powtórzyć całą grupę). Wszystkie mutanty z klasy **test** mają wyjść jako `caught`. Nowe ocalałe wracają do kroku 3.
6. **Review w pętli, maksymalnie 6 rund.** `/review-changes <commit przed etapem>`. Z flagą `--mutants`, gdy etap zmienił kod produkcyjny. Po każdej rundzie poprawki potwierdzonych uwag, testy skrzyni, kolejna runda. Pętla kończy się po rundzie bez potwierdzonych uwag albo po 6. rundzie; wtedy to, co zostało, trafia do stanu realizacji jako otwarte.
7. **Bramka i commit.** `rust:fmt`, `rust:clippy`, testy skrzyni, przegląd zastagowanego diffu pod kątem prywatnych treści, `privacy:check`. Commit `test(core|client): mutation coverage <etap> <nazwa>`. Aktualizacja `survivors.md` i tabeli stanu realizacji (mutanty: caught/missed/timeout/unviable przed i po, liczba nowych testów, rundy review). Po każdym zweryfikowanym etapie commit bez ponownego pytania.

## Etap 0: przygotowanie

- Gałąź `feature/mutation-coverage` (do decyzji: od `main` czy od `feature/tooling-in-rust`, która ma niezacommitowaną poprawkę `mutants/supervise.rs`: Ctrl-C przed tickiem kończy przebieg kodem 75).
  **Decyzja:** od bieżącego HEAD `feature/tooling-in-rust`, z niezacommitowanym drzewem. Poprawka `mutants/{mod.rs,supervise.rs}` poszła osobnym commitem `fix(xtask)` przed commitem etapu 0.
- `cargo xtask mutants:sandbox-check` i `mutants:install`, jeśli narzędzia nie ma.
- **Dublery testowe poza mutacją:** `backend/fake.rs` (27), `exec/manual.rs` (34), `lightbox/video/fake.rs` (49) to 110 mutantów kodu, który istnieje tylko dla testów. Propozycja: dopisać je do `exclude_globs` w `.config/mutants.toml` i do testing.md. Wtedy K1 spada do 827, a K7 do 1046.
  **Przyjęte:** wpisane do `exclude_globs` i do testing.md („Mutation testing”, „Configuration”); `--list` z poleceniami K1 i K7 daje 827 i 1046.
- Szablony `survivors.md` i tabeli stanu realizacji.
- Zielona linia bazowa: `cargo xtask test:backend` i `test:client`.

## Grupy

Kolejność: najpierw bezpieczeństwo danych (SQL, kopia zapasowa), potem reszta rdzenia, na końcu klient, od modułów z najgęstszą logiką. Czas to szacunek przy `--jobs 4` dla pierwszego przebiegu, bez poprawek i review.

| Etap | Grupa | Skrzynia | Mutanty | Przebieg | Wykonawca |
| --- | --- | --- | --- | --- | --- |
| R1 | zapisy i zapytania SQL | core | 509 | ~45 min | Opus |
| R2 | kopia zapasowa i eksport | core | 534 | ~50 min | Opus |
| R3 | serwisy zapytań, mutacji, CSV i pula | core | 458 | ~40 min | Sonnet |
| R4 | schemat, katalog tagów, start i blokady | core | 349 | ~30 min | Sonnet |
| R5 | skan, indeksowanie, nagłówki mediów | core | 308 | ~30 min | Sonnet |
| R6 | miniatury | core | 495 | ~45 min | Opus |
| R7 | przypadki użycia i drobne moduły | core | 320 | ~30 min | Sonnet |
| K1 | port i wykonawcy | client | 827 | ~10 min | Opus |
| K2 | biblioteka (zapytanie, cache stron, mutacje, tagi) | client | 741 | ~10 min | Sonnet |
| K3 | wyszukiwanie (gramatyka, dopasowanie, combobox, podpowiedzi) | client | 620 | ~10 min | Sonnet |
| K4 | lista tagów, ikony tagów, edytor tagów | client | 504 | ~5 min | Sonnet |
| K5 | galeria | client | 955 | ~10 min | Sonnet |
| K6 | lightbox – model i sesja | client | 871 | ~10 min | Opus |
| K7 | lightbox – media, dekodowanie, zoom, wideo | client | 1046 | ~15 min | Sonnet |
| K8 | dok zbiorczy | client | 850 | ~10 min | Sonnet |
| K9 | ustawienia | client | 1072 | ~15 min | Sonnet |
| K10 | pole tekstowe i warstwy | client | 550 | ~5 min | Sonnet |
| K11 | kontrolki | client | 628 | ~10 min | Sonnet |
| K12 | animacje i motyw | client | 618 | ~10 min | Sonnet |
| K13 | i18n, preferencje, skróty, powłoka, sonda E2E | client | 527 | ~5 min | Sonnet |
| | **razem** | | **12 782** | ~6,5 h | |

### R1. core: zapisy i zapytania SQL (509)

Pliki (mutanty): `db/mutations.rs` 205, `db/query_sections.rs` 131, `db/queries.rs` 119, `db/scan_membership.rs` 37, `db/query_revisions.rs` 13, `db.rs` 4.

```bash
cargo xtask mutants --crate core --all --jobs 4 \
  --file 'crates/media_tagger_core/src/db.rs' \
  --file 'crates/media_tagger_core/src/db/mutations.rs' \
  --file 'crates/media_tagger_core/src/db/queries.rs' \
  --file 'crates/media_tagger_core/src/db/query_sections.rs' \
  --file 'crates/media_tagger_core/src/db/query_revisions.rs' \
  --file 'crates/media_tagger_core/src/db/scan_membership.rs'
```

### R2. core: kopia zapasowa i eksport (534)

Pliki (mutanty): `services/backup_service.rs` 495, `services/export_target.rs` 39.

```bash
cargo xtask mutants --crate core --all --jobs 4 \
  --file 'crates/media_tagger_core/src/services/backup_service.rs' \
  --file 'crates/media_tagger_core/src/services/export_target.rs'
```

### R3. core: serwisy zapytań, mutacji, CSV i pula (458)

Pliki (mutanty): `services/asset_query_service.rs` 156, `services/asset_mutation_service.rs` 113, `services/csv_service.rs` 96, `services/db_pool.rs` 75, `services/progress.rs` 8, `services/selection_service.rs` 5, `services/video_source_service.rs` 5.

```bash
cargo xtask mutants --crate core --all --jobs 4 \
  --file 'crates/media_tagger_core/src/services/asset_mutation_service.rs' \
  --file 'crates/media_tagger_core/src/services/asset_query_service.rs' \
  --file 'crates/media_tagger_core/src/services/selection_service.rs' \
  --file 'crates/media_tagger_core/src/services/csv_service.rs' \
  --file 'crates/media_tagger_core/src/services/video_source_service.rs' \
  --file 'crates/media_tagger_core/src/services/progress.rs' \
  --file 'crates/media_tagger_core/src/services/db_pool.rs'
```

### R4. core: schemat, katalog tagów, start i blokady (349)

Pliki (mutanty): `db/schema.rs` 111, `db/tag_catalog.rs` 70, `app/locks.rs` 57, `db/thumbnails.rs` 37, `db/tag_definitions.rs` 25, `app/bootstrap.rs` 21, `db/connections.rs` 12, `db/animation_flags.rs` 11, `app/instance_lock.rs` 5.

```bash
cargo xtask mutants --crate core --all --jobs 4 \
  --file 'crates/media_tagger_core/src/db/schema.rs' \
  --file 'crates/media_tagger_core/src/db/tag_catalog.rs' \
  --file 'crates/media_tagger_core/src/db/tag_definitions.rs' \
  --file 'crates/media_tagger_core/src/db/thumbnails.rs' \
  --file 'crates/media_tagger_core/src/db/animation_flags.rs' \
  --file 'crates/media_tagger_core/src/db/connections.rs' \
  --file 'crates/media_tagger_core/src/app/**'
```

### R5. core: skan, indeksowanie, nagłówki mediów (308)

Pliki (mutanty): `media_header.rs` 137, `services/scan_service.rs` 122, `indexer.rs` 49.

```bash
cargo xtask mutants --crate core --all --jobs 4 \
  --file 'crates/media_tagger_core/src/services/scan_service.rs' \
  --file 'crates/media_tagger_core/src/indexer.rs' \
  --file 'crates/media_tagger_core/src/media_header.rs'
```

### R6. core: miniatury (495)

Pliki (mutanty): `services/thumb_service.rs` 237, `thumbs.rs` 154, `services/thumb_scheduler.rs` 104.

```bash
cargo xtask mutants --crate core --all --jobs 4 \
  --file 'crates/media_tagger_core/src/services/thumb_service.rs' \
  --file 'crates/media_tagger_core/src/services/thumb_scheduler.rs' \
  --file 'crates/media_tagger_core/src/thumbs.rs'
```

### R7. core: przypadki użycia i drobne moduły (320)

Pliki (mutanty): `usecases/tags.rs` 152, `usecases/assets.rs` 84, `utils/tags.rs` 31, `usecases/scan.rs` 14, `error.rs` 8, `models.rs` 8, `usecases/import_export.rs` 6, `utils/paths.rs` 6, `usecases/thumbs.rs` 5, `usecases/video.rs` 4, `utils/text.rs` 2.

```bash
cargo xtask mutants --crate core --all --jobs 4 \
  --file 'crates/media_tagger_core/src/usecases/**' \
  --file 'crates/media_tagger_core/src/utils/**' \
  --file 'crates/media_tagger_core/src/error.rs' \
  --file 'crates/media_tagger_core/src/models.rs'
```

### K1. client: port i wykonawcy (827)

Pliki (mutanty): `backend/core_backend.rs` 314, `runtime.rs` 193, `thumbs.rs` 81, `model.rs` 68, `exec/thread.rs` 66, `exec/watch.rs` 26, `backend.rs` 19, `backend/error.rs` 17, `progress.rs` 13, `exec.rs` 12, `startup_scan.rs` 9, `backend/id_range.rs` 9. Bez dublerów `exec/manual.rs` (34) i `backend/fake.rs` (27), wykluczonych w etapie 0.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/backend.rs' \
  --file 'crates/media_tagger_client/src/backend/**' \
  --file 'crates/media_tagger_client/src/exec.rs' \
  --file 'crates/media_tagger_client/src/exec/**' \
  --file 'crates/media_tagger_client/src/runtime.rs' \
  --file 'crates/media_tagger_client/src/runtime/**' \
  --file 'crates/media_tagger_client/src/startup_scan.rs' \
  --file 'crates/media_tagger_client/src/progress.rs' \
  --file 'crates/media_tagger_client/src/thumbs.rs' \
  --file 'crates/media_tagger_client/src/model.rs'
```

### K2. client: biblioteka (zapytanie, cache stron, mutacje, tagi) (741)

Pliki (mutanty): `library/tag_state.rs` 155, `library/query.rs` 129, `library/library_model.rs` 103, `library/page_cache.rs` 91, `library/tag_style.rs` 81, `library/mutations.rs` 70, `library/vocabulary.rs` 56, `library/details.rs` 42, `library/query_impact.rs` 7, `library/tags.rs` 6, `library/filters.rs` 1.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/library.rs' \
  --file 'crates/media_tagger_client/src/library/**'
```

### K3. client: wyszukiwanie (gramatyka, dopasowanie, combobox, podpowiedzi) (620)

Pliki (mutanty): `search/matcher.rs` 182, `search/combobox.rs` 155, `search/suggestions.rs` 52, `search/grammar.rs` 48, `search/chips.rs` 37, `search/layout.rs` 36, `search/active_token.rs` 28, `search/model.rs` 26, `search/tokens.rs` 16, `search/filters.rs` 15, `search/text.rs` 15, `search/category_index.rs` 10.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/search/active_token.rs' \
  --file 'crates/media_tagger_client/src/search/category_index.rs' \
  --file 'crates/media_tagger_client/src/search/chips.rs' \
  --file 'crates/media_tagger_client/src/search/combobox.rs' \
  --file 'crates/media_tagger_client/src/search/filters.rs' \
  --file 'crates/media_tagger_client/src/search/grammar.rs' \
  --file 'crates/media_tagger_client/src/search/layout.rs' \
  --file 'crates/media_tagger_client/src/search/matcher.rs' \
  --file 'crates/media_tagger_client/src/search/model.rs' \
  --file 'crates/media_tagger_client/src/search/suggestions.rs' \
  --file 'crates/media_tagger_client/src/search/text.rs' \
  --file 'crates/media_tagger_client/src/search/tokens.rs'
```

### K4. client: lista tagów, ikony tagów, edytor tagów (504)

Pliki (mutanty): `search/tag_list/rows.rs` 116, `tag_icons.rs` 114, `search/tag_list.rs` 110, `search/tag_list/layout.rs` 66, `tagging.rs` 44, `search/tag_list/selection.rs` 43, `search/tag_list/sections.rs` 11.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/search/tag_list.rs' \
  --file 'crates/media_tagger_client/src/search/tag_list/**' \
  --file 'crates/media_tagger_client/src/tag_icons.rs' \
  --file 'crates/media_tagger_client/src/tag_icons/**' \
  --file 'crates/media_tagger_client/src/tagging.rs'
```

### K5. client: galeria (955)

Pliki (mutanty): `gallery/timeline.rs` 180, `gallery/selection.rs` 162, `gallery/selection_geometry.rs` 142, `gallery/virtual_grid.rs` 113, `gallery/geometry.rs` 88, `gallery/selection_gesture.rs` 87, `gallery/layout.rs` 70, `gallery/picture_cache.rs` 46, `gallery/thumbnail_demand.rs` 44, `gallery/scrollbar.rs` 23.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/gallery.rs' \
  --file 'crates/media_tagger_client/src/gallery/**'
```

### K6. client: lightbox – model i sesja (871)

Pliki (mutanty): `lightbox/model.rs` 292, `lightbox/session.rs` 212, `lightbox/presentation.rs` 100, `lightbox/layout.rs` 88, `lightbox/delete_confirm.rs` 85, `lightbox/intents.rs` 47, `lightbox/info.rs` 31, `lightbox/buckets.rs` 16.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/lightbox/buckets.rs' \
  --file 'crates/media_tagger_client/src/lightbox/delete_confirm.rs' \
  --file 'crates/media_tagger_client/src/lightbox/info.rs' \
  --file 'crates/media_tagger_client/src/lightbox/intents.rs' \
  --file 'crates/media_tagger_client/src/lightbox/layout.rs' \
  --file 'crates/media_tagger_client/src/lightbox/model.rs' \
  --file 'crates/media_tagger_client/src/lightbox/presentation.rs' \
  --file 'crates/media_tagger_client/src/lightbox/session.rs'
```

### K7. client: lightbox – media, dekodowanie, zoom, wideo (1046)

Pliki (mutanty): `lightbox/media.rs` 239, `lightbox/reduce.rs` 217, `lightbox/image_controls.rs` 211, `lightbox/video/controls.rs` 148, `lightbox/video/model.rs` 97, `lightbox/pan_zoom.rs` 63, `lightbox/video/frames.rs` 46, `lightbox/video/port.rs` 25. Bez dublera `lightbox/video/fake.rs` (49), wykluczonego w etapie 0.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/lightbox/video.rs' \
  --file 'crates/media_tagger_client/src/lightbox/video/**' \
  --file 'crates/media_tagger_client/src/lightbox/media.rs' \
  --file 'crates/media_tagger_client/src/lightbox/reduce.rs' \
  --file 'crates/media_tagger_client/src/lightbox/pan_zoom.rs' \
  --file 'crates/media_tagger_client/src/lightbox/image_controls.rs'
```

### K8. client: dok zbiorczy (850)

Pliki (mutanty): `bulk/model.rs` 289, `bulk/board.rs` 213, `bulk/dock.rs` 179, `bulk/selected_summaries.rs` 83, `bulk/group_order.rs` 46, `bulk/layout.rs` 28, `bulk/tag_merge.rs` 12.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/bulk.rs' \
  --file 'crates/media_tagger_client/src/bulk/**'
```

### K9. client: ustawienia (1072)

Pliki (mutanty): `settings/tags.rs` 231, `settings/model.rs` 149, `settings/duplicates.rs` 123, `settings/tags/list.rs` 101, `settings/transfer.rs` 86, `settings/model/data.rs` 65, `settings/scan.rs` 63, `settings/tags/editor.rs` 60, `settings/layout.rs` 54, `settings/status.rs` 45, `settings/progress.rs` 38, `settings/model/tag_ops.rs` 24, `settings/about.rs` 23, `settings/navigation.rs` 10.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/settings.rs' \
  --file 'crates/media_tagger_client/src/settings/**'
```

### K10. client: pole tekstowe i warstwy (550)

Pliki (mutanty): `text/editor.rs` 187, `text/boundary.rs` 66, `overlay/presence.rs` 64, `overlay/layers.rs` 50, `text/a11y.rs` 39, `text/utf16.rs` 30, `text/blink.rs` 22, `text/scroll.rs` 21, `text/autoscroll.rs` 19, `text/history.rs` 19, `text/sanitize.rs` 14, `text/runs.rs` 7, `text/visuals.rs` 7, `text/keymap.rs` 5.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/text.rs' \
  --file 'crates/media_tagger_client/src/text/**' \
  --file 'crates/media_tagger_client/src/overlay.rs' \
  --file 'crates/media_tagger_client/src/overlay/**'
```

### K11. client: kontrolki (628)

Pliki (mutanty): `controls/scrollbar.rs` 194, `controls/color_picker.rs` 160, `controls/tag_chip.rs` 72, `controls/slider.rs` 61, `controls/segmented.rs` 37, `controls/tooltip.rs` 32, `controls/focus_visible.rs` 18, `controls/spinner.rs` 18, `controls/progress.rs` 11, `controls/switch.rs` 9, `controls/button.rs` 7, `controls.rs` 6, `controls/alert.rs` 1, `controls/chip.rs` 1, `controls/dialog.rs` 1.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/controls.rs' \
  --file 'crates/media_tagger_client/src/controls/**'
```

### K12. client: animacje i motyw (618)

Pliki (mutanty): `animation.rs` 247, `animation/compose.rs` 214, `theme.rs` 148, `animation_backfill.rs` 9.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/animation.rs' \
  --file 'crates/media_tagger_client/src/animation/**' \
  --file 'crates/media_tagger_client/src/animation_backfill.rs' \
  --file 'crates/media_tagger_client/src/theme.rs' \
  --file 'crates/media_tagger_client/src/theme/**'
```

### K13. client: i18n, preferencje, skróty, powłoka, sonda E2E (527)

Pliki (mutanty): `probe.rs` 120, `window_chrome.rs` 79, `shell.rs` 66, `i18n.rs` 63, `i18n/plural.rs` 36, `scenario.rs` 25, `icons.rs` 17, `i18n/interpolate.rs` 17, `prefs.rs` 16, `i18n/language.rs` 16, `i18n/number.rs` 16, `shortcuts.rs` 13, `i18n/backend_text.rs` 11, `i18n/date.rs` 11, `prefs/memory.rs` 11, `prefs/file_store.rs` 10.

```bash
cargo xtask mutants --crate client --all --jobs 4 \
  --file 'crates/media_tagger_client/src/i18n.rs' \
  --file 'crates/media_tagger_client/src/i18n/**' \
  --file 'crates/media_tagger_client/src/prefs.rs' \
  --file 'crates/media_tagger_client/src/prefs/**' \
  --file 'crates/media_tagger_client/src/icons.rs' \
  --file 'crates/media_tagger_client/src/shortcuts.rs' \
  --file 'crates/media_tagger_client/src/shell.rs' \
  --file 'crates/media_tagger_client/src/window_chrome.rs' \
  --file 'crates/media_tagger_client/src/probe.rs' \
  --file 'crates/media_tagger_client/src/scenario.rs' \
  --file 'crates/media_tagger_client/src/kit.rs' \
  --file 'crates/media_tagger_client/src/lib.rs'
```

## Ryzyka

- **Przebiegi rdzenia trwają długo.** R1, R2 i R6 to po ok. 45–50 minut i więcej, bo testy miniatur uruchamiają ffmpeg, a timeouty mnożą czas. Przebieg idzie w tle; jeśli grupa okaże się za duża, dzielimy ją `--shard k/n` i nie zmieniamy podziału na etapy.
- **Testy zależne od czasu** (`thumb_scheduler::`, pula połączeń, keep-alive) pod obciążeniem dają timeouty, które nie znaczą brakującego testu. Każdy timeout klasyfikujemy ręcznie.
- **Pokusa testów pod mutanta.** Test, który sprawdza dokładną wartość pośrednią tylko po to, żeby zabić `*` na `+`, usztywnia kod. Lens `review-conventions` i `review-rust`/`review-gpui` w pętli review mają to wyłapywać; w razie wątpliwości mutant idzie do klasy **szum** z uzasadnieniem.
- **Dysk.** Runner zatrzymuje przebieg poniżej 50 GiB wolnego miejsca albo przy `target-mutants` powyżej 80 GiB. Między etapami można wyczyścić `target-mutants/tmp`.
- **K13** (`probe.rs`, `scenario.rs`, `window_chrome.rs`) to głównie powierzchnia E2E i kosmetyka. Spodziewany jest duży odsetek szumu; etap może się skończyć samym rejestrem.

## Stan realizacji

| Etap | Przed: caught/missed/timeout/unviable | Po: missed (test/błąd) | Nowe testy | Rundy review | Commit |
| --- | --- | --- | --- | --- | --- |
| 0 | – (bez przebiegu; `--list`: 12 782, K1 827, K7 1046) | – | 0 | – | 63911d1 |
| R1 | 421/40/1/47 (`--list`: 509) | 0 (0/0); zostaje 9 missed (równoważny/szum, `survivors.md`) i 1 timeout (patrz niżej) | 11 testów w `db/write_query_edge_tests.rs` + 2 asercje w istniejących | 1 (bez uwag) | 90e2cc9 |
| R2 | 244/101/0/189 (`--list`: 534) | 0 (0/0); zostaje 10 missed (równoważny/szum, `survivors.md`), 0 timeout | 28 testów w `services/backup_service/edge_tests.rs` + 2 w `services/export_target.rs` | 1 (bez uwag) | `test(core): mutation coverage R2 backup and export` |
| R3 | 222/57/6/173 (`--list`: 458) | 0 (0/0); zostaje 25 missed (równoważny/szum, `survivors.md`) i 6 timeout (patrz niżej) | 14 nowych testów w `services/{asset_mutation_service,asset_query_service,csv_service,db_pool}.rs`, 1 przepisany (`LimitedReader`), nowe przypadki w 2 istniejących | 1 (bez uwag) | `test(core): mutation coverage R3 query, mutation, CSV and pool services` |
| R4 | 187/48/0/114 (`--list`: 349) | 0 (0/0); zostaje 15 missed (równoważny/szum, `survivors.md`), 0 timeout | 20 testów: 11 w nowym `db/schema_edge_tests.rs`, 3 w `app/instance_lock.rs`, 2 w `db/connections.rs`, 2 w `db/thumbnails.rs`, po 1 w `db/tag_catalog.rs` i `db/tag_definitions.rs` | 1 (bez uwag) | `test(core): mutation coverage R4 schema, tag catalog, startup and locks` |
| R5 | 191/80/0/37 (`--list`: 308) | 0 (0/0); zostaje 24 missed (równoważny/szum, `survivors.md`), 0 timeout | 24 testy: 13 w `media_header.rs`, 6 w `services/scan_service.rs`, 5 w `indexer.rs` | 2 (runda 1: 1 uwaga w planie, poprawiona; runda 2 bez uwag) | `test(core): mutation coverage R5 scan, indexing and media headers` |
| R6 | 292/77/0/126 (`--list`: 495; przebieg w dwóch częściach, patrz niżej) | 0 (0/0); zostaje 11 missed (równoważny/szum, `survivors.md`) i 2 timeout (patrz niżej) | 21 testów: 10 w `thumbs.rs`, 8 w `services/thumb_service.rs`, 3 w `services/thumb_scheduler.rs` + 1 wzmocniona asercja (`request_thumbnail_serves_existing_thumbnail_bytes`) | 2 (runda 1: 1 uwaga – mutant w `remove_owned_thumbnail_file` nie był równoważny dla gniazda w korzeniu, dopisany test; runda 2 bez uwag) | `test(core): mutation coverage R6 thumbnails` |
| R7 | 80/42/0/198 (`--list`: 320; `--jobs 2`) | 0 (0/0); zostaje 8 missed (równoważny/szum, `survivors.md`), 0 timeout | 13 testów: 4 w `usecases/assets.rs`, 4 w `usecases/tags.rs`, 2 w `usecases/scan.rs`, 2 w nowym module testów `models.rs`, 1 w nowym module testów `usecases/thumbs.rs` + 3 rozszerzone (`validation_errors_keep_their_wire_text`, `a_backfill_reads_unknown_flags_in_batches_and_ends_after_one_pass`, `the_source_file_must_be_a_file_within_the_size_limit`) | 2 (runda 1: 1 uwaga – wiersz R7 trafił do tabeli „Grupy” zamiast „Stan realizacji”, przeniesiony; runda 2 bez uwag) | `test(core): mutation coverage R7 use cases and small modules` |
| K1 | 323/65/46/393 (`--list`: 827; `--jobs 2`) | 0 (0/0); zostaje 19 missed (równoważny/szum, `survivors.md`) i 46 timeout, wykryte zawieszeniem (19 z nich w ponownym przebiegu; patrz niżej) | 13 testów: 4 w `runtime/tests.rs`, 3 w `exec/thread.rs`, 2 w `model.rs`, 2 w `thumbs.rs`, 1 w `progress.rs`, 1 w nowym module testów `exec.rs` + 1 wzmocniona asercja (`render_all_thumbnails_renders_every_image_and_reports_progress` w `backend/core_tests.rs`) | 1 (bez uwag) | `test(client): mutation coverage K1 port and executors` |
| K2 | 573/65/28/73 (`--list`: 741; `--jobs 2`; przebieg w dwóch częściach, 2 mutanty przerwane przez OOM, patrz niżej) | 0 (0/0); zostaje 12 missed (równoważny/szum, `survivors.md`) i 28 timeout, wykryte zawieszeniem (7 z nich w ponownym przebiegu; patrz niżej) | 41 testów: 16 w `tag_state/tests.rs`, 5 w nowym module testów `details.rs`, 5 w `tag_style/tests.rs`, 4 w `library_model/tests.rs`, 4 w `page_cache.rs`, 3 w `mutations.rs`, 3 w `query/tests.rs`, 1 w `vocabulary/tests.rs` | 1 (bez uwag) | `test(client): mutation coverage K2 library query, page cache, mutations and tags` |
| K3 | 453/93/3/71 (`--list`: 620; `--jobs 2`) | 0 (0/0); zostaje 21 missed (równoważny/szum, `survivors.md`) i 5 timeout, wykryte zawieszeniem (patrz niżej) | 33 testy: 14 w `combobox/tests.rs`, 11 w `matcher/tests.rs`, 5 w `suggestions/tests.rs`, po 1 w nowym module testów `active_token.rs`, w `filters.rs` i w `layout.rs` | 2 (runda 1: 1 uwaga – wiersz K3 podawał 23 missed zamiast 21, poprawiony; runda 2 bez uwag) | `test(client): mutation coverage K3 search grammar, matching, combobox and suggestions` |
| K4 | 407/56/0/41 (`--list`: 504; `--jobs 4`) | 0 (0/0); zostaje 23 missed (równoważny/szum, `survivors.md`), 0 timeout | 14 testów: 6 w `tag_icons/tests.rs`, 4 w `search/tag_list/tests.rs`, po 2 w `search/tag_list/rows.rs` i `search/tag_list/selection.rs` + 3 rozszerzone (`the_cache_is_bounded_by_bytes_and_evicts_the_least_recently_used`, `the_focused_neighbours_are_the_button_rows_beside_it_not_the_headers`, `the_list_keeps_to_the_window` w `tagging.rs`) | 2 (runda 1: 1 uwaga – znacznik zamiast liczby rund w wierszu K4, wypełniony; runda 2 bez uwag) | `test(client): mutation coverage K4 tag list, tag icons and tag editor` |
| K5 | 839/69/0/47 (`--list`: 955; `--jobs 2`) | 0 (0/0); zostaje 13 missed (równoważny/szum, `survivors.md`), 0 timeout | 30 testów: 6 w `virtual_grid.rs`, 5 w `selection/tests.rs`, 5 w `selection_geometry.rs`, 4 w `thumbnail_demand.rs`, 3 w `timeline.rs`, po 2 w `geometry.rs`, `layout.rs` i `selection_gesture.rs`, 1 w `picture_cache.rs` + 2 rozszerzone (`empty_rectangles_and_grids_select_nothing`, `the_edges_scroll_faster_the_closer_the_pointer_is`) | 3 (runda 1: 1 uwaga – znacznik zamiast liczby rund w wierszu K5, wypełniony; runda 2: 1 uwaga – mutanty `edge_scroll_speed` z linii 135 i 137 nie były równoważne dla widoku bez wysokości, dopisany przypadek; runda 3 bez uwag) | `test(client): mutation coverage K5 gallery` |
| K6 | 728/96/0/47 (`--list`: 891, w tabeli „Grupy” 871: kod urósł od planu; `--jobs 2`) | 0 (0/0); zostaje 23 missed (równoważny, `survivors.md`), 0 timeout | 38 testów: 16 w `model/tests.rs`, 8 w `session.rs`, 6 w `presentation.rs`, 3 w `intents.rs`, po 2 w `delete_confirm.rs` i `layout.rs`, 1 w `buckets.rs` + 4 rozszerzone (`a_disposed_library_ends_the_lightbox_model`, `a_missing_asset_stays_open_and_a_failed_lookup_is_retried`, `details_that_fail_show_retry_and_a_retry_reads_them_again` w `model/tests.rs`, `a_category_field_has_its_own_draft_and_refuses_other_categories` w `session.rs`) | 2 (runda 1: 1 uwaga – znacznik zamiast liczby rund w wierszu K6, wypełniony; runda 2 bez uwag) | `test(client): mutation coverage K6 lightbox model and session` |
| K7 | 883/112/0/51 (`--list`: 1046; `--jobs 2`) | 0 (0/0); zostaje 31 missed (równoważny/szum, `survivors.md`), 0 timeout | 37 testów: 10 w `image_controls.rs`, 9 w `media.rs`, 8 w `video/model/tests.rs`, 6 w `video/controls.rs`, 3 w `reduce.rs`, 1 w `video/frames.rs` | 2 (runda 1: 1 uwaga – wiersz K7 trafił do tabeli „Grupy” zamiast „Stan realizacji”, przeniesiony; runda 2 bez uwag) | `test(client): mutation coverage K7 lightbox media, decoding, zoom and video` |
| K8 | 678/117/0/55 (`--list`: 850; `--jobs 2`) | 0 (0/0); zostaje 13 missed (równoważny/szum, `survivors.md`), 0 timeout | 40 testów: 24 w `tests/client/bulk_ported.rs`, 6 w `dock.rs`, 4 w `board.rs`, 4 w `selected_summaries.rs`, 2 w `group_order.rs` + 4 rozszerzone (`the_insertion_line_lies_after_a_later_target_and_before_an_earlier_one`, `a_moved_row_is_scrolled_into_view_with_the_least_movement`, `a_press_becomes_a_drag_after_five_pixels_and_drops_on_release` w `board.rs`, `the_dock_never_outgrows_its_viewport` w `layout.rs`) | 5 (runda 1: 1 uwaga – znacznik zamiast liczby rund w wierszu K8, wypełniony; runda 2: 1 uwaga – mutant strażnika `left != right` w `derive_bulk_group_selection_state` (`group_order.rs:102`) nie był równoważny dla zapisanych kolejności 0 i −0, dopisany test, dobieg 7 mutantów funkcji: 7 caught; runda 3: 1 uwaga – mutant `<` na `<=` w `BoardLayout::reveal_row` (`board.rs:194`) nie był równoważny dla widoku niższego niż wiersz, dopisany przypadek, dobieg 13 mutantów funkcji: 12 caught, 1 missed (`:196`); runda 4: 1 uwaga – mutant `>` na `>=` z linii 196 różni się przy zaokrągleniu sumy w f32, przeklasyfikowany z równoważnego na szum z poprawionym uzasadnieniem; runda 5 bez uwag) | `test(client): mutation coverage K8 bulk dock` |
| K9 | 779/161/0/130 (`--list`: 1072; `--jobs 2`; przebieg w dwóch częściach, 2 mutanty przerwane przez OOM, patrz niżej) | 0 (0/0); zostaje 11 missed (równoważny/szum, `survivors.md`), 0 timeout | 78 testów: 53 w `settings/tags/tests.rs`, 7 w `tests/client/settings_core.rs`, 4 w `duplicates.rs`, 3 w `layout.rs`, po 2 w `about.rs`, `progress.rs` i `scan.rs`, po 1 w `navigation.rs`, `status.rs`, `transfer.rs`, `model/tag_ops.rs` i `tests/client/settings_data.rs` | 1 (bez uwag) | `test(client): mutation coverage K9 settings` |
| K10 | 382/28/0/140 (`--list`: 550; `--jobs 2`) | 0 (0/0); zostaje 4 missed (równoważny/szum, `survivors.md`), 0 timeout | 7 testów: 3 w `text/tests.rs`, po 2 w `overlay/layers.rs` i `overlay/presence.rs` | 2 (runda 1: 1 uwaga – wiersz K10 trafił do tabeli „Grupy” zamiast „Stan realizacji”, przeniesiony; runda 2 bez uwag) | `test(client): mutation coverage K10 text field and layers` |
| K11 | 555/37/0/36 (`--list`: 628; `--jobs 2`) | 0 (0/0); zostaje 4 missed (równoważny/szum, `survivors.md`), 0 timeout | 10 testów: 6 w `scrollbar.rs`, 2 w `slider.rs`, po 1 w `segmented.rs` i `spinner.rs` + 3 rozszerzone (`activity_shows_the_bar_which_rests_and_then_fades` w `scrollbar.rs`, `spinner_sizes` w `spinner.rs`, `the_size_classes_have_the_planned_heights_and_icons` w `tag_chip/tests.rs`) | 1 (bez uwag) | `test(client): mutation coverage K11 controls` |
| K12 | 478/94/0/46 (`--list`: 618; `--jobs 2`) | 0 (0/0); zostaje 13 missed (równoważny/szum, `survivors.md`), 0 timeout | 19 testów: 11 w `animation.rs`, 6 w `animation/compose.rs`, 2 w `theme.rs` | 2 (runda 1: 1 uwaga – wiersz K12 trafił do tabeli „Grupy” zamiast „Stan realizacji”, przeniesiony; runda 2 bez uwag) | `test(client): mutation coverage K12 animations and theme` |
| K13 | 456/26/0/45 (`--list`: 527; `--jobs 2`) | 0 (0/0); zostaje 3 missed (równoważny/szum, `survivors.md`), 0 timeout; 3 mutanty klasy **błąd** (`js_number`, `i18n.rs:262`) zniknęły razem z poprawioną gałęzią (patrz niżej) | 11 testów: 5 w `probe.rs`, 2 w `i18n/tests.rs`, po 1 w `i18n/backend_text.rs`, `prefs.rs`, `scenario.rs` i `shell.rs` + 3 rozszerzone (`a_locate_request_takes_the_allowlist_and_nothing_else` w `probe.rs`, `the_selection_clicks_wait_for_the_rows_of_their_tiles` w `scenario.rs`, `only_a_free_floating_window_with_its_own_frame_is_rounded` w `window_chrome.rs`) | 1 (bez uwag) | `test(client): mutation coverage K13 i18n, prefs, shell and probe` |

Zmiana narzędzi po K3 (2026-12-07, decyzja użytkownika): profil nextest `mutants` kończy zawieszony test po 10 s (`slow-timeout`, dla testów rdzenia czekających na zegar lub ffmpeg 15 s) i przy pierwszym błędzie przerywa pozostałe testy (`terminate = "immediate"`). Mutanty, które dotąd kończyły się `timeout`, bo test wisiał, wychodzą jako `caught`: sprawdzone ponownym przebiegiem 16 mutantów z K2 i K3 (dawne timeouty `InactiveLru::pop_oldest`, `KnownTags::take_current`, `Combobox::sync`, `-=` na `/=` w `align` i `highlight_runs`): 15 caught, 1 unviable, 0 timeout, w 2 min. Etapy klienta od K4 idą z `--jobs 4`. Nie pomaga to na dwa mutanty z `vocabulary.rs:366` (K2): w ponownym przebiegu test w 10 s urósł do 16 GiB i jądro znów zakończyło cały przebieg (`oom-kill` scope'u, kod 143).

Otwarte po R1:

- `mutations.rs:963` (`+=` na `*=` w `import_csv_record_batches`, nieskończona pętla) jest klasy **test** i nowy test `csv_batches_are_read_at_consecutive_offsets_until_an_empty_batch` pada na nim w kilka milisekund, ale przebieg nadal raportuje `timeout`: profil nextest `mutants` przy `fail-fast` czeka na pozostałe, zawieszone testy CSV. Opcja `terminate = "immediate"` profilu zamieniłaby takie timeouty na `caught`; to zmiana narzędzi, poza zakresem etapu.
- `scan_membership.rs:184` `list_asset_fingerprints_for_root` nie ma żadnego wywołania w workspace (martwy kod od pierwszego commita); kandydat do usunięcia osobną zmianą.

Otwarte po R2:

- `path_is_within_root` i `stored_relative_path` (`backup_service.rs`) zamieniają `\` na `/` przed `is_windows_absolute`, więc ścieżka UNC (`\\serwer\udział`) nie jest już rozpoznana jako windowsowa i porównuje się z rozróżnianiem wielkości liter. Obserwacja z triage, nie mutant; zasób, którego ścieżka różni się od korzenia UNC tylko wielkością liter, zatrzymałby przywracanie. Kandydat do osobnej zmiany z testem.

Otwarte po R3:

- 6 mutantów kończy się `timeout`, bo istniejące testy na nich wiszą: `Drop` dla `AdmittedOperation` (`db_pool.rs:133`, `:138` `-=` na `+=` i `/=`) i `MaintenancePermit` (`db_pool.rs:266`) nie zwalniają przyjęcia, więc `maintenance()` czeka bez końca; `>` na `<` w `insert_session` (`asset_query_service.rs:537`) to nieskończona pętla eksmisji; `LimitedReader::read` jako `Ok(1)` (`csv_service.rs:164`) nigdy nie dochodzi do końca danych. Są wykryte (klasa **test**, zawieszenie), ale jak w R1 profil nextest `mutants` czeka na zawieszone testy; zamiana na `caught` wymaga zmiany narzędzi (`terminate = "immediate"` albo krótszy `slow-timeout`), poza zakresem etapu.
- Istniejący test `bounded_csv_read_accepts_boundary_and_rejects_next_byte` sprawdzał pomocniczą funkcję tylko dla testów (`read_with_byte_limit`), a nie produkcyjny `LimitedReader`; test przepisano na `LimitedReader`, a funkcję usunięto.

Otwarte po R4:

- `start_workers` (`app/bootstrap.rs:85`) odmawia startu, gdy nie wystartował któryś wątek miniatur, ale żaden test tego nie sprawdza: błędu `thread::Builder::spawn` nie da się wywołać bez szwu w kodzie produkcyjnym (np. harmonogramu przekazanego do `start_workers`). Mutant jest w `survivors.md` jako szum (koszt testu); szew to kandydat do osobnej zmiany.
- `the_busy_handler_retries_until_the_timeout_and_every_new_wait_gets_a_fresh_budget` (`db/connections.rs`) trwa ok. 5 s (pełny `BUSY_TIMEOUT`), bo stałej nie da się podmienić bez zmiany kodu.

Otwarte po R5:

- Licznik `changed_failed` w `scan_roots_in_batches` (`IndexResult::failed` z wątków skanu) jest zawsze 0: `build_asset` zawodzi tylko dla ścieżki spoza UTF-8, a odkrywanie takie ścieżki pomija. Mutanty na nim są w `survivors.md` jako równoważne; gałąź to kandydat do uproszczenia osobną zmianą.
- Gdy wszystkie wyniki wątków zostaną odebrane jeszcze przed pętlą oczekiwania, skan nie wysyła żadnego zdarzenia `scanning` (od razu `cleanup`). Test postępu (`a_scan_reports_discovery_every_hundred_files_and_ends_with_all_files_scanned`) ma dlatego jedno wolne wideo (atrapa `ffprobe`), żeby był deterministyczny. Obserwacja, nie błąd.

Otwarte po R6:

- Pierwszy przebieg etapu zatrzymał się po 224 z 495 mutantów (sygnał SIGTERM z zewnątrz, kod 143, bez przyczyny w logu runnera ani cargo-mutants); pozostałe 271 poszły drugim przebiegiem z `--re` wybierającym dokładnie te mutanty. Liczby „przed” to suma obu części.
- 2 mutanty kończą się `timeout` w ponownym przebiegu, choć w pierwszym były `caught`: `>=` na `<` w `render_bulk_thumbnails_inner` (`thumb_service.rs:316`, koordynator czeka na wynik, którego nie będzie, do 180-sekundowego limitu zastoju) i `>` na `==` w `wait_next_render_result_with_stall` (`thumb_service.rs:532`, limit zastoju nigdy nie zachodzi). Testy na nich wiszą; jak w R1 i R3 profil nextest `mutants` przy `fail-fast` czeka na zawieszone testy.
- `services/thumb_scheduler.rs` i `services/thumb_service.rs` mają mieszane końce linii (CRLF i LF), jako jedyne pliki w repozytorium. `cargo fmt --check` je przepuszcza, ale `cargo fmt` zamienia całe pliki na LF; etap zachował końce linii, żeby diff obejmował tylko testy. Kandydat do osobnej zmiany.

Otwarte po R7:

- Od R7 przebiegi idą z `--jobs 2` zamiast `--jobs 4` (decyzja z 2026-12-07: presja pamięci). Pierwszy przebieg 320 mutantów trwał 22,5 min, ponowny (110 mutantów z funkcji z ocalałymi, `--re`) 15 min; czasy w tabeli „Grupy” są szacunkiem dla `--jobs 4`. Przebieg nie został przerwany.
- GIF z zerową szerokością albo wysokością ekranu logicznego przechodzi przez `into_decoder()` i zatrzymuje go dopiero sprawdzenie `width == 0 || height == 0` w `encode_tag_icon`; teraz pilnuje tego test `a_gif_with_one_zero_dimension_is_refused_as_unreadable`. Obserwacja, nie błąd.

Otwarte po K1:

- Przebiegi z `--jobs 2`: pierwszy (827 mutantów) trwał 31 min, ponowny (154 mutanty funkcji z ocalałymi, `--re`) 11 min. Przebieg nie został przerwany.
- 46 mutantów pierwszego przebiegu kończy się `timeout`, choć są wykryte: przy 41 log pokazuje już padający test, a profil nextest `mutants` przy `fail-fast` czeka na testy zawieszone przez tego samego mutanta (jak w R1, R3 i R6). Pięć wykrywa tylko zawieszenie: `delete !` w `AppRuntime::drive_models` (`runtime.rs:931`, pętla bez końca), `StartupScan::finish` jako `()` i `delete !` w nim (`startup_scan.rs:93`, `:94`, obserwatorzy czekają bez końca), `==` na `!=` w `Pool::work` (`exec/thread.rs:268`, `wait_until_quiet` czeka do końca limitu) oraz `Driver::pump` jako `1` (`model.rs:405`; nowy test pada na nim od razu, ale inne testy nadal wiszą). W ponownym przebiegu zostaje 19 takich timeoutów, wszystkie z listy pierwszego przebiegu. Zamiana na `caught` wymaga zmiany narzędzi (`terminate = "immediate"` albo krótszy `slow-timeout` profilu), poza zakresem etapu.
- Moduł `test_support` w `backend/core_backend.rs` (`TempCore`, `HeldScanLock`) jest mutowany, bo `exclude_globs` wyklucza tylko pliki `test_support.rs`, a nie moduł wewnątrz pliku produkcyjnego. Mutant `TempCore::thumbs_dir` ujawnił słabą asercję testu portu `render_all_thumbnails_renders_every_image_and_reports_progress` (`starts_with` pustej ścieżki zawsze się zgadza), wzmocnioną w etapie. Wykluczenie modułu (`exclude_re`) to kandydat do osobnej zmiany narzędzi.
- `Dispatch::send` (`model.rs:297`) nie ma wywołania w workspace poza nowym testem; publiczne API konwencji modelu. Obserwacja.

Otwarte po K2:

- Pierwszy przebieg (`--jobs 2`) zatrzymał się po 725 z 741 mutantów i 37 min z kodem 143: w scope przebiegu zadziałał OOM killer (limit 16 GiB). Pamięć zajął mutant `&&` na `||` w `KnownTags::on_page_loaded` (`vocabulary.rs:366`): przebieg słownika czyta strony bez końca, a testy `library_model` gromadzą je aż do limitu; obok szedł `delete !` z tej samej linii (jego log ma już padający test). 14 pozostałych poszło drugim przebiegiem z `--re` (2 min: 13 caught, 1 unviable; `--re` wybrał też 3 już przetestowane mutanty `delete field` z `mutations.rs`, nieliczone). Dwóch z linii 366 nie powtórzono, żeby nie wywołać kolejnego OOM; są wykryte, ale nie ma ich w liczbach „przed” (573 + 65 + 28 + 73 = 739). Ponowny przebieg (221 mutantów funkcji z ocalałymi, bez `on_page_loaded`) trwał 10 min.
- Mutant, który zawiesza test z rosnącą pamięcią, kończy cały przebieg zamiast dać `timeout`. Pomógłby limit pamięci albo czasu pojedynczego testu w profilu nextest `mutants` (`slow-timeout` z `terminate-after`); to zmiana narzędzi, poza zakresem etapu. Kolejne etapy z modelami, które czytają strony w pętli, mogą trafić na to samo.
- Z 28 timeoutów pierwszego przebiegu przy 24 log pokazuje już padający test (profil nextest `mutants` przy `fail-fast` czeka na zawieszone testy, jak w R1, R3, R6 i K1). Cztery wykrywa tylko zawieszenie: `InactiveLru::pop_oldest` jako `Some(0)`, `Some(1)` i `Some(-1)` (`tag_state.rs:195`, `prune` kręci się bez końca) oraz `!=` na `==` w `KnownTags::take_current` (`vocabulary.rs:340`, przebieg zaczyna się od nowa bez końca). W ponownym przebiegu zostaje 7 timeoutów, wszystkie z listy pierwszego (`AssetQuery::load_page` 4, `pop_oldest` 3).
- `AssetTagState::publish_details` sprawdza zasób i epokę tokenu, choć niezgodna generacja i tak to wyklucza (generacje są unikalne między zegarami i epokami). Rozróżnić to może tylko token sfałszowany przez prywatne pola, więc mutant z linii 425 jest w `survivors.md` jako równoważny. Obserwacja.

Otwarte po K3:

- Przebiegi z `--jobs 2`: pierwszy (620 mutantów) trwał 25 min, ponowny (288 mutantów funkcji z ocalałymi, `--re`) 13 min, dwa dobiegi po dopisaniu testów dla `align` i `Scratch::best_score` (95 i 27 mutantów) 5 i 2 min. Przebieg nie został przerwany.
- 3 timeouty pierwszego przebiegu są wykryte: przy `==` na `!=` w `Combobox::sync` (`combobox.rs:270`) log pokazuje już padające testy, a profil nextest `mutants` przy `fail-fast` czeka na testy zawieszone przez ten sam mutant (jak w R1, R3, R6, K1 i K2); `-=` na `/=` w `highlight_runs` (`layout.rs:149`) i `align` (`matcher.rs:402`) wykrywa tylko zawieszenie (pętla bez postępu). W ponownym przebiegu zostaje 5 timeoutów: te 3 oraz `-=` na `/=` w `floor_boundary` (`active_token.rs:38`) i `align` (`matcher.rs:403`), do których nowe testy doszły i które też wykrywa tylko zawieszenie (`+=` z tych linii wychodzą `caught`).
- Miejsca w `align`, które zmieniają tylko `start` komórki (`matcher.rs:348`, `:355`, `:359`), są w `survivors.md` jako szum: decydują wyłącznie o tym, który z równie dobrych zestawów znaków jest podświetlony. Ten sam `start` w `Scratch::best_score` (`matcher.rs:297`) zmienia już wynik dopasowania i zabija go przypadek `cats` w `cxcat` (0,27, nie 0,25).

Otwarte po K4:

- Pierwszy etap klienta z `--jobs 4` (decyzja użytkownika po K3). Pierwszy przebieg (504 mutanty, zimny build po `cargo clean`) trwał 12 min, ponowny (cała grupa, 504 mutanty) 12 min. Wcześniejsza próba z `--jobs 2` została zatrzymana na prośbę użytkownika jeszcze przy pierwszym buildzie, bez wyniku. Przebieg nie został przerwany, bez OOM i bez timeoutów.
- `TagSelections::included`, `TagSelections::excluded` i `ChipRows::width` nie mają wywołania w kodzie produkcyjnym workspace'u (widok czyta `included_count` i `excluded_count`); nowe testy sprawdzają ich udokumentowane zachowanie. Obserwacja, kandydaci do usunięcia osobną zmianą.
- Warunek `items.len() < total` w `TagList::auto_load` powtarza sprawdzenie, które `load_more` robi i tak, więc mutant z linii 402 jest w `survivors.md` jako równoważny. Obserwacja.

Otwarte po K5:

- Przebiegi z `--jobs 2` (decyzja użytkownika z 2026-12-08: presja pamięci; polecenie etapu w sekcji „Grupy” ma jeszcze `--jobs 4`): pierwszy (955 mutantów) trwał 30 min, ponowny (383 mutanty funkcji z ocalałymi, `--re`) 13 min, dobiegi po dopisaniu przypadków dla `intersected_ranges` (56 mutantów) i `edge_scroll_speed` (34 mutanty) 3 i 2 min. Przebieg nie został przerwany, bez OOM i bez timeoutów.
- Generacja `SelectionGesture` (`selection_gesture.rs`) nie ma wpływu na zachowanie: czyta ją tylko `CommitSettled`, porównując z `awaiting_commit`, a każde jej podbicie czyści też `awaiting_commit`. Dlatego cztery mutanty `+=` na `*=` są w `survivors.md` jako równoważne. Kandydat do uproszczenia osobną zmianą.
- Gałąź `Delivery::Pending if tile.requested.is_some()` w `ThumbnailDemand::status` jest zawsze prawdziwa dla kafla `Pending` (`sync` wysyła żądanie każdemu takiemu kaflowi), więc ostatnia gałąź `Pending => Idle` jest nieosiągalna. Obserwacja.
- Mutant `||` na `&&` w `intersected_ranges` (`selection_geometry.rs:77`) przeżył, bo istniejący przypadek prostokąta bez wysokości leżał na granicy wiersza; dopisany przypadek linii bez wysokości wewnątrz wiersza go zabija.

Otwarte po K6:

- Przebiegi z `--jobs 2`: pierwszy (891 mutantów; `--list` daje o 20 więcej niż tabela „Grupy”, bo kod lightboxa urósł od planu) trwał 31 min, ponowny (362 mutanty funkcji z ocalałymi, `--re`) 14,5 min. Przebieg nie został przerwany, bez OOM i bez timeoutów.
- Testy dopisały dwa podagenty Opus równolegle, każdy na swoich plikach (`model/tests.rs` oraz moduły testów `session.rs`, `presentation.rs`, `layout.rs`, `intents.rs`, `delete_confirm.rs`, `buckets.rs`); każdy mutant sprawdzono ręcznym naniesieniem i wycofaniem. Kod produkcyjny bez zmian.
- 14 z 22 ocalałych w `model.rs` to sprawdzenia w `Lightbox`, które powtarzają filtr biletu albo stan, który `Sync` tej samej tury i tak ustawia: `navigation_read`, `position_read` i `details_read` są pojedynczymi `Option`, które każde podbicie licznika zastępuje albo czyści, więc liczniki żądań (`navigation_request`, `position_request`, część `selection_request`) i część warunków epoki nigdy nie rozstrzygają. Kandydat do uproszczenia osobną zmianą. Obserwacja.
- `Lightbox::selected_index`, `Lightbox::navigation_status` i `Lightbox::selection_request` nie mają wywołania w kodzie produkcyjnym workspace'u (widok i sonda czytają bliźniacze metody `LightboxView`); nowe testy sprawdzają ich udokumentowane zachowanie. Obserwacja, kandydaci do usunięcia osobną zmianą.
- Limit `MAX_WIDTH_SM` w `shell::size` (`layout.rs`) nigdy nie decyduje o rozmiarze dialogu (poniżej `BREAKPOINT_LG` okno minus 40 px leży pod oboma limitami), więc mutant z linii 44 jest w `survivors.md` jako równoważny. Obserwacja.
- Test `a_copy_started_by_another_button_confirms_nothing` (`presentation.rs`) zabija `||` na `&&` w `GroupClipboard::finish_copy` (linia 368) tylko żądaniem z innego `GroupClipboard` o tej samej generacji; adapter kończy kopię na tym samym przycisku, więc w aplikacji ta ścieżka dziś nie zachodzi. Test sprawdza kontrakt publicznego API.

Otwarte po K7:

- Przebiegi z `--jobs 2`: pierwszy (1046 mutantów) trwał 40,5 min, ponowny (453 mutanty funkcji z ocalałymi, `--re`) 18 min. Przebieg nie został przerwany, bez OOM i bez timeoutów. Mutant `+=` na `*=` w `probe_jpeg` (`media.rs:223`, pętla bez postępu przy bajtach wypełnienia) wychodzi `caught` dzięki `slow-timeout` profilu nextest `mutants`.
- Testy dopisał podagent Sonnet; każdy mutant z listy „do zabicia” sprawdzono ręcznym naniesieniem i wycofaniem. Kod produkcyjny bez zmian.
- `MediaDimensions::is_known` (`pan_zoom.rs`) odrzuca tylko zero i NaN, jak prawdziwość liczby w JS, więc ujemny zapisany bok przechodzi do `calculate_fit_scale`, a dopasowany obraz ma wtedy jeden bok ujemny. `ImageControls::image_rect` i `update_zoom` odrzucają taki rozmiar; pilnuje tego test `a_picture_or_a_stage_without_a_positive_size_does_not_zoom`. Obserwacja.
- Pętla `DecodeBudget::reduced_size` (`reduce.rs`) rusza tylko wtedy, gdy krótszy bok przytrzymano na 1 px (przeszukanie małych budżetów nie znalazło przypadku, w którym zaokrąglenie pierwiastka zostawia iloczyn ponad budżetem przy obu bokach ≥ 2), więc `.min(w - 1)`, `.min(max_side)` i sprawdzenie zerowego boku w linii 96 nigdy nie decydują; ich mutanty są w `survivors.md` jako równoważne. Kandydat do uproszczenia osobną zmianą.
- Gałąź całkowita `format_rate` (`video/controls.rs`) daje ten sam tekst co gałąź ułamkowa, więc jej warunek nie ma obserwowalnego wpływu. Obserwacja.

Otwarte po K8:

- Przebiegi z `--jobs 2`: pierwszy (850 mutantów) trwał 32 min, ponowny (423 mutanty funkcji z ocalałymi, `--re`) 16 min, dobiegi po drugiej i trzeciej rundzie review (7 mutantów `derive_bulk_group_selection_state`, 13 mutantów `BoardLayout::reveal_row`) po ok. 1 min. Przebieg nie został przerwany, bez OOM i bez timeoutów.
- Testy dopisały dwa podagenty Sonnet równolegle, każdy na swoich plikach (moduły testów `bulk/{board,dock,layout,selected_summaries,group_order}.rs` oraz `tests/client/bulk_ported.rs`); mutantów nie nanoszono ręcznie, sprawdził je ponowny przebieg. Kod produkcyjny bez zmian.
- Akcesory `Bulk::group_key_draft`, `order`, `order_version`, `conflicting`, `applied_tags`, `partial`, `tag_save_failed`, `group_failed`, `favorite_failed` i `pending_writes` nie mają wywołania w kodzie produkcyjnym workspace'u (dok i sonda czytają pola przez `BulkView`); nowy test porównuje je z bliźniaczymi metodami `BulkView`. Obserwacja, kandydaci do usunięcia osobną zmianą.
- Gałąź `(None, Some(_))` w `derive_bulk_group_selection_state` (`group_order.rs`) rozstrzyga dopiero przy ponad 20 zasobach jednej grupy: krótsze wycinki sortowanie stabilne biblioteki standardowej układa przez wstawianie, które porównuje tylko późniejszy element z wcześniejszym. Bez tej gałęzi dłuższe sortowanie daje złą kolejność albo panikę „does not correctly implement a total order”; pilnuje tego test z 30 zasobami.
- Podagent zauważył, że jeden zapis ponad `MAX_INACTIVE_RECORDS` (512) zasobów zostawia w bibliotece niewiele z właśnie opublikowanych list tagów: `settle_mutation` odtwarza zegary wyrzuconych rekordów, które wypychają się nawzajem z LRU. To utrata pamięci podręcznej, nie błąd poprawności; nie sprawdzono tego osobnym testem, a test przypięcia rekordu (`the_single_selected_assets_tag_record_survives_the_eviction_of_others`) dzieli zapis na dwa mniejsze. Obserwacja.

Otwarte po K9:

- Pierwszy przebieg (`--jobs 2`) zatrzymał się po 76 z 1072 mutantów i 4 min z kodem 143: w scope przebiegu zadziałał OOM killer (limit 16 GiB), tak jak w K2. Pamięć zajęły dwa mutanty `resolver_rows` (`duplicates.rs:338` `+` na `*` i `:339` `==` na `!=`): pętla nigdy nie dochodzi do ostatniego wiersza grupy i dokłada wiersze bez końca, a test `a_large_group_is_several_rows_and_a_small_one_is_one` rośnie do limitu (log ma już `SLOW`). Na tym samym zatrzymała się wcześniejsza, przerwana próba K9. Pozostałe 994 mutanty poszły drugim przebiegiem z `--re` wybierającym dokładnie te mutanty (42 min); dwóch z linii 338 i 339 nie powtórzono, żeby nie wywołać kolejnego OOM. Są wykryte, ale nie ma ich w liczbach „przed” (779 + 161 + 0 + 130 = 1070). Ponowny przebieg (480 mutantów funkcji z ocalałymi, `--re`) trwał 18 min: 443 caught, 11 missed (wszystkie z rejestru), 26 unviable.
- Testy dopisały dwa podagenty Sonnet równolegle, każdy na swoich plikach (`settings/tags/tests.rs` oraz moduły testów pozostałych plików `settings/` i `tests/client/settings_{core,data}.rs`); każdy mutant z listy „do zabicia” w `tags.rs`, `tags/list.rs` i `tags/editor.rs` oraz większość pozostałych sprawdzono ręcznym naniesieniem i wycofaniem. Kod produkcyjny bez zmian.
- `--list` przed ponownym przebiegiem zatrzymał się na `cannot remove target-mutants/tmp: Permission denied`: drugi przebieg zostawił w `target-mutants/tmp` katalog tymczasowy bez prawa zapisu (`dr-x------`, w środku `ui-preferences.json`); nie ustalono, który mutant i który test go zostawił. Pomogło `chmod -R u+w` na tym katalogu. Kandydat do osobnej zmiany narzędzi (runner mógłby przywracać prawa przed czyszczeniem).
- `LIST_HEIGHT` (dziesięć wierszy listy tagów) sprawdzał dotąd tylko test okna adaptera, którego przebieg klienta nie uruchamia; nowy test klienta powtarza to sprawdzenie.

Zmiana narzędzi po K13 (2026-12-09, decyzja użytkownika, [ADR 0083](../../adr/0083-a-mutant-killed-for-memory-does-not-end-the-run.md)): scope przebiegu ma `OOMPolicy=continue`, więc OOM killer kończy sam rosnący test, a nie cały przebieg (dziennik jądra z K2 i K9 pokazał, że jądro zabijało właśnie procesy testów, a kod 143 dawał dopiero systemd, zatrzymując scope). Runner przed przebiegiem przywraca prawa zapisu katalogom w `target-mutants/tmp`, a test `a_failed_save_keeps_the_old_file_and_leaves_no_staging_file` (`prefs/file_store.rs`), który zostawiał katalog `0o500` z `ui-preferences.json`, gdy nextest kończył go w środku (`terminate = "immediate"`), przywraca prawa strażnikiem `Drop`. Dobieg pominiętych mutantów `vocabulary.rs:366` (K2) i `duplicates.rs:338–339` (K9), wszystkich 8 z tych linii, `--jobs 2`: 8 caught w 2 min, jeden test zabity przy 16 GiB, przebieg dokończony z kodem 0.

Otwarte po K10:

- Przebiegi z `--jobs 2`: pierwszy (550 mutantów) trwał 17,5 min, ponowny (76 mutantów funkcji z ocalałymi, `--re`) 4 min: 68 caught, 4 missed (wszystkie z rejestru), 4 unviable. Przebieg nie został przerwany, bez OOM i bez timeoutów. Przed `--list` w `target-mutants/tmp` nie było katalogu bez prawa zapisu.
- 24 z 28 ocalałych to akcesory bez testu klienta oraz dwa miejsca bez przypadku. `LayerStack::{is_top,ids}`, `ModalPresence::is_open` i `LineEditor::is_read_only` czyta tylko adapter, którego testów przebieg klienta nie uruchamia; `LayerId::value`, `LayerStack::{is_empty,len,is_modal}`, `ModalPresence::motion`, `Selection::is_empty` i `LineEditor::is_empty` nie mają wywołania w kodzie produkcyjnym workspace'u (obserwacja, kandydaci do usunięcia osobną zmianą). Dwa miejsca bez przypadku: zanikanie od pełnej nieprzezroczystości (`ModalPresence::opacity`) i cofnięcie wklejenia, które nie zmieniło tekstu (`LineEditor::restore` zwraca wtedy `Change::Selection`).
- Testy dopisał podagent Sonnet; każdy mutant z listy „do zabicia” sprawdzono ręcznym naniesieniem i wycofaniem. Kod produkcyjny bez zmian.
- `composition_base` i `marked` w `LineEditor` są zawsze oba ustawione albo oba puste, więc warunek `ime_unmark` mógłby sprawdzać jedno z nich. Obserwacja.

Otwarte po K11:

- Przebiegi z `--jobs 2`: pierwszy (628 mutantów) trwał 22,5 min, ponowny (169 mutantów funkcji z ocalałymi, `--re`) 6,5 min: 158 caught, 4 missed (wszystkie z rejestru), 7 unviable. Przebieg nie został przerwany, bez OOM i bez timeoutów. Przed `--list` w `target-mutants/tmp` nie było katalogu bez prawa zapisu.
- Testy dopisał podagent Sonnet; każdy mutant z listy „do zabicia” sprawdzono ręcznym naniesieniem i wycofaniem. Kod produkcyjny bez zmian.
- `BarRect::contains`, `OverlayScrollbar::scrollable`, `HighlightTrack::target` i `TagChipMetrics::icon_size` nie mają wywołania w kodzie produkcyjnym workspace'u (adapter sprawdza trafienie w pasek przez `Bounds::contains` GPUI); nowe testy sprawdzają ich udokumentowane zachowanie. Obserwacja, kandydaci do usunięcia osobną zmianą.
- Mutant `<` na `<=` w `showing.from < 1.0` (`OverlayScrollbar::deadline`, `scrollbar.rs:309`) różni się tylko wtedy, gdy nowe pokazanie zaczyna się od pełnej nieprzezroczystości, czyli przy ruchu w pierwszych kilkudziesięciu nanosekundach wygaszania, które f32 zaokrągla jeszcze do 1,0; test `a_bar_that_is_fully_shown_again_needs_a_timer_and_no_frames` trafia w to ruchem 1 ns po końcu spoczynku. Obserwacja.
- Mutanty `-` na `+` w `SliderRange::sanitize` i `SliderRange::key` różnią się tylko dla zakresu, który nie zaczyna się od zera. Tak jest w suwaku rozmiaru kafli galerii (140–340 co 8), a dotychczasowe testy klienta używały tylko zakresów od 0 albo wartości w środku zakresu; nowe testy sprawdzają ostatni krok poniżej maksimum i stronicowanie dla takiego zakresu.

Otwarte po K12:

- Przebiegi z `--jobs 2`: pierwszy (618 mutantów) trwał 21,5 min, ponowny (347 mutantów funkcji z ocalałymi, `--re`) 12 min: 327 caught, 13 missed (wszystkie z rejestru), 7 unviable. Przebieg nie został przerwany, bez OOM i bez timeoutów. Przed `--list` w `target-mutants/tmp` nie było katalogu bez prawa zapisu.
- Testy dopisał podagent Sonnet; każdy mutant z listy „do zabicia” sprawdzono naniesieniem i wycofaniem. Kod produkcyjny bez zmian.
- 31 z 81 ocalałych klasy **test** to `CompactCanvas::{clear,save,restore,reduced}` i `over` (`animation/compose.rs`): dotychczasowy test zapisu i przywrócenia malował całe płótno jednym kolorem i jednym kryciem, więc złe przesunięcie wiersza albo bitu czytało piksel tego samego koloru. Nowe testy używają płótna 5 × 4 z innym kolorem w każdym pikselu i z pikselami niezamalowanymi, a mieszanie sprawdzają dla półprzezroczystego tła.
- `Schedule::{contains,len,is_empty,is_paused}` i `Rgba::lightened` nie mają wywołania w kodzie produkcyjnym workspace'u, a `Schedule::{is_still,shown,frame_count}` czyta tylko adapter, którego testów przebieg klienta nie uruchamia; nowe testy sprawdzają ich udokumentowane zachowanie. Obserwacja, kandydaci do usunięcia osobną zmianą.
- Animacja, której dekoder nie dał żadnej klatki, po `hold_cycle` jest stale gotowa (`available == u64::MAX`), więc `next_wake` zwraca dla niej `Some(now)` przy każdym wywołaniu, choć `advance` niczego nie pokazuje. Adapter tam nie dochodzi (`end_of_play` z co najwyżej jedną klatką kończy się `settle_still` przed `hold_cycle`); test `an_animation_whose_decoder_found_no_frames_never_shows_one` pilnuje tylko, że strażnik `count > 0` w `Track::index` nie dzieli przez zero. Obserwacja.
- Warunek `self.next + 1 < self.available` w pomijaniu klatki (`Track::advance`) nie zmienia wyniku (mutant z linii 215 w `survivors.md` jako równoważny): pominięcie klatki i jej pokazanie z przejściem dalej zostawiają ten sam stan. Kandydat do uproszczenia osobną zmianą.

Otwarte po K13:

- Przebiegi z `--jobs 2`: pierwszy (527 mutantów) trwał 22 min, ponowny (137 mutantów funkcji z ocalałymi, `--re`) 6,5 min: 133 caught, 3 missed (wszystkie z rejestru), 1 unviable. Przebieg nie został przerwany, bez OOM i bez timeoutów. Przed `--list` w `target-mutants/tmp` nie było katalogu bez prawa zapisu.
- **Błąd:** `js_number` (`i18n.rs`) drukował całe liczby zmiennoprzecinkowe od 2^53 do 1e21 dokładną wartością binarną (`{:.0}`: 2^60 jako 1152921504606846976), a `String(number)` JavaScriptu, który funkcja odtwarza, daje najkrótsze cyfry dopełnione zerami (1152921504606847000). Tak samo drukuje je `Display` Rusta, który całą liczbę i tak pisze bez części ułamkowej, więc gałąź `{:.0}` była poza tym zakresem zbędna; usunięta, pilnuje tego test `json_floats_stringify_like_javascript_numbers`. Do `js_number` dochodzą tylko parametry JSON zapisane jako liczby zmiennoprzecinkowe (całkowite idą przez `as_i64`/`as_u64`), więc w praktyce żaden widoczny tekst się nie zmienił.
- Testy dopisał podagent Sonnet; każdy mutant z listy „do zabicia” sprawdzono ręcznym naniesieniem i wycofaniem. Poza `js_number` kod produkcyjny bez zmian.
- Stan „zapytanie ma sesję i czeka na odpowiedź” jest w `AssetQuery` nieosiągalny (`refresh` czyści `session_id` przed ustawieniem `start`, a sesję ustawia dopiero odpowiedź, która czyści `start`), więc sprawdzenie `query_pending()` w `selection_inputs` (`scenario.rs`) powtarza sprawdzenie sesji. Test mutanta `||` na `&&` używa odświeżenia, które zawiodło, przy wierszach wciąż w pamięci podręcznej stron. Kandydat do uproszczenia osobną zmianą.
- Ryzyko z planu („głównie szum”) się nie sprawdziło: z 26 ocalałych tylko 3 trafiły do rejestru, 20 to brakujące testy, głównie granice i powody odmowy w gramatyce sondy (`probe.rs`) oraz poziomy powiadomień nawigacji lightboxa w jej faktach.
