# Eksport i import metadanych z definicjami tagów (ZIP z plikami CSV)

Plan samodzielny (po zakończeniu Tagów v2). Stan: **zatwierdzony 2026-12-09, w realizacji** na `main`. Bez końcowej bramki `test:all` i bez sesji E2E na końcu (decyzja użytkownika); każdy etap sprawdzają testy jednostkowe i integracyjne dotkniętych crate’ów. Decyzje użytkownika z 2026-12-09 są w sekcji [Decyzje](#decyzje).

## Cel

Eksport z ustawień („Import i eksport”) zapisuje dziś CSV o 5 kolumnach: `file_name,tags,favorite,media_group_key,media_group_order`. Definicji tagów z Tagów v2 (kategorie, kolory, ikony, meta-tagi, tagi zdefiniowane bez mediów) nie przenosi. Plan Tagów v2 świadomie to pominął („CSV. Format się nie zmienia. Definicje tagów przenosi kopia zapasowa.”, `docs/plans/tags-v2/README.md:113`). Ten plan zmienia tamtą decyzję:

1. **Eksport** zapisuje jeden plik `.zip` z kilkoma plikami CSV: przypisania mediów (dzisiejszy format bez zmian), kategorie, tagi z ich definicjami, meta-tagi oraz ikony jako pliki PNG.
2. **Import** przyjmuje ten ZIP i odtwarza definicje. Przyjmuje też dalej stary, pojedynczy CSV, i działa on dokładnie tak jak dziś.
3. Definicje z pliku **tylko uzupełniają braki**. Istniejąca wartość w bibliotece zawsze wygrywa.

Poza zakresem: preferencje aplikacji (`ui-preferences.json`: motyw, paleta, język), media, ścieżki i kopia całej bazy (to robi kopia zapasowa).

## Stan obecny (z rozpoznania kodu)

- Rdzeń: `services/csv_service.rs` (`export_tags_csv`, `import_tags_csv`). Import najpierw parsuje i waliduje cały dokument do tymczasowej bazy SQLite na dysku, a dopiero potem otwiera jedną transakcję IMMEDIATE z jednym podbiciem rewizji. Eksport zapisuje plik tymczasowy, sprawdza go tym samym parserem i publikuje go atomową podmianą. Cel eksportu sprawdza `services/export_target.rs` (ADR 0017).
- Use case: `usecases/import_export.rs` (`export_tags_csv_service`, `import_tags_csv_service`). Bez blokad skanu i miniatur.
- Port: `Backend::export_tags_csv(path) -> CsvExportSummary { rows }` i `import_tags_csv(path) -> CsvImportSummary { rows_read, rows_applied, assets_matched, assets_updated }` (`media_tagger_client/src/backend.rs:476`).
- Klient: `settings/model/data.rs` (`export_csv`, `import_csv`, `const CSV`), `settings/transfer.rs` (`PathDialogKind::SaveFile { prefix, extension }`, `OpenFile { extension }` z **jednym** rozszerzeniem, `CSV_EXPORT_PREFIX = "tags-export"`). Import działa za barierą mutacji i kończy się `LibraryReset::Identity`.
- Adapter: `views/settings/import_export.rs` (`EXPORT_CSV_ID`, `IMPORT_CSV_ID`, klucze `settings.importExport.exportCsv|importCsv|csvDescription`), `runtime.rs:439` (filtr okna dialogowego).
- E2E: `src-gpui/xtask/src/e2e/specs/settings_ops.rs:195` `a_csv_export_imports_back`. Sprawdza nazwę operacji `export-csv`/`import-csv` i treść `exports/tags.csv`.
- Definicje tagów (`db/tag_definitions.rs`, ADR 0076): `tag_categories(name UNIQUE NOCASE, position, text_color, bg_color)`, `tag_meta(tag_id, category_id, text_color, bg_color)`, `tag_icons(tag_id, png, version)`, `tag_links(tag_id, meta_tag_id, CHECK tag_id <> meta_tag_id)`. Kolory to `INTEGER` 0xRRGGBBAA. Ikona to PNG 32×32 (`TAG_ICON_SIZE`, ADR 0081), wytwarzany przez `usecases/tags.rs::encode_tag_icon`. Cykle meta-tagów wykrywa `tag_link_would_cycle`. Zmiana linków podbija rewizję biblioteki, bo meta-tagi zmieniają wyniki wyszukiwania (ADR 0078).
- Zależności są już w rdzeniu: `csv 1.3`, `zip 9.4` (deflate), `image`. Bezpieczne otwieranie ZIP-a (limit centralnego katalogu, liczby wpisów, rozmiarów) jest w `services/backup_service.rs` (`open_bundle_archive`, `check_declared_central_directory`). **Plan nie dodaje zależności.**

## Format pliku

Nazwa domyślna: `tags-export-<znacznik czasu>.zip` (prefiks bez zmian, rozszerzenie `zip`). Wpisy w archiwum:

```text
manifest.json        wymagany
assets.csv           opcjonalny; dokładnie dzisiejszy format 5 kolumn
categories.csv       opcjonalny
tags.csv             opcjonalny
meta_tags.csv        opcjonalny
icons/<n>.png        opcjonalne; tylko te, które wskazuje tags.csv
```

**manifest.json:** `{"format":"io.github.mediatagger.tags-export","version":1,"exported_at":"<RFC 3339>"}`. Import odrzuca obcy `format` i wersję wyższą niż obsługiwana. Bez ścieżek, korzeni i platformy, bo plik ma przenosić metadane między bibliotekami.

**categories.csv:** `name,position,text_color,bg_color`. Kolor ma postać `#RRGGBBAA` albo jest pusty (brak koloru oznacza wygląd motywu). `position` służy wyłącznie do kolejności przy imporcie.

**tags.csv:** `name,category,text_color,bg_color,icon`. Jeden wiersz na każdy tag *zdefiniowany* (ma wiersz `tag_meta` albo bierze udział w linku), także na tag bez mediów. `category` to nazwa kategorii albo pusty tekst. `icon` to nazwa wpisu (`icons/17.png`) albo pusty tekst. Ikony mają nazwy numeryczne, a nie nazwy tagów, bo tagi mogą zawierać dowolny Unicode.

**meta_tags.csv:** `tag,meta_tag`, jedna para na wiersz.

Reguły wspólne: nagłówki są dopasowywane jak dziś (bez względu na wielkość liter, po przycięciu, każdy dokładnie raz, kolejność dowolna, nieznane kolumny ignorowane). Nieznane wpisy archiwum są ignorowane. Nazwy tagów przechodzą przez ten sam walidator co zapis bezpośredni (`utils/tags.rs`), a nazwy kategorii przez `normalize_category_name`. Eksport nie dodaje prefiksów chroniących przed formułami arkusza (jak dziś; opis zostaje w dokumentacji).

## Semantyka importu („uzupełnia braki”)

Kolejność w **jednej** transakcji IMMEDIATE (z ponawianiem jak dziś), po pełnym sparsowaniu i zwalidowaniu całego archiwum do bazy pomocniczej:

1. **Kategorie** (dopasowanie po nazwie, NOCASE):
   - brakująca kategoria jest tworzona na końcu listy, w kolejności `position` z pliku;
   - w istniejącej uzupełniane są tylko kolory `NULL`; jej pozycja i nazwa się nie zmieniają.
2. **Tagi:**
   - brakujący tag jest tworzony jako zdefiniowany (`define_tag_in_tx`), także bez mediów;
   - tag bez wiersza `tag_meta` dostaje go;
   - `category_id` jest ustawiane tylko wtedy, gdy jest `NULL`; kolor tylko wtedy, gdy jest `NULL`; ikona tylko wtedy, gdy tag ikony nie ma.
3. **Ikony:**
   - każdy PNG przechodzi przez `encode_tag_icon` (ten sam dekoder i normalizacja do 32 px co przy wyborze obrazu), z limitami `MAX_TAG_ICON_SOURCE_BYTES/PIXELS`;
   - plik, który nie jest obrazem, odrzuca cały dokument;
   - `version` nadaje rdzeń tak jak `set_tag_icon`.
4. **Meta-tagi:**
   - para już istniejąca nic nie zmienia;
   - nowa para jest dopisywana, a brakujący tag po obu stronach jest tworzony jako zdefiniowany;
   - samopowiązanie w pliku odrzuca dokument;
   - para, która z linkami biblioteki tworzyłaby cykl, jest **pomijana** i liczona w `links_skipped` (biblioteka wygrywa, zgodnie z regułą uzupełniania);
   - istniejące linki nigdy nie są usuwane.
5. **assets.csv:** dokładnie dzisiejsza semantyka (tagi dopisywane, ulubione i grupy z pliku nadpisują). To wyjątek od reguły uzupełniania, ale zachowuje zgodność ze starym CSV; zapisuje go [Decyzja 4](#decyzje).
6. Jedno podbicie rewizji biblioteki, jeśli cokolwiek się zmieniło. `cleanup_orphan_tags` jak dziś; tagi zdefiniowane go przeżywają (ADR 0076).

Błąd walidacji (zły nagłówek, kolor, nazwa, manifest, obraz, limit) odrzuca cały dokument bez pracy na bazie. Błąd bazy wycofuje wszystko.

**Rozpoznanie formatu:** po zawartości, a nie po rozszerzeniu. Sygnatura `PK\x03\x04` oznacza ZIP, każda inna treść to stary CSV (dzisiejsza ścieżka bez zmian).

**Limity ZIP-a** (nowe stałe, dużo niższe niż w kopii zapasowej):
- archiwum do 4 GiB;
- wpisów do 2 000 000 + 3;
- `assets.csv` po rozpakowaniu do 4 GiB, jak dziś;
- każdy z pozostałych CSV do 256 MiB;
- jedna ikona do 1 MiB;
- suma rozpakowanych bajtów ograniczona.

Odczyt następuje bezpośrednio z archiwum, bez rozpakowywania na dysk, przez wspólny bezpieczny „otwieracz” wydzielony z `backup_service`.

**Podsumowanie:** `CsvImportSummary` dostaje nowe pola (stary CSV zostawia w nich zera):
- `categories_created`, `categories_updated`;
- `tags_created`, `tags_updated`;
- `icons_set`;
- `links_added`, `links_skipped`.

`CsvExportSummary` dostaje `categories`, `tags`, `icons` i `links`; `rows` zostaje i liczy wiersze `assets.csv`.

## Eksport

- Jedna transakcja odczytu (`BEGIN DEFERRED` … `COMMIT`) obejmuje wszystkie SELECT-y, więc całość pochodzi z jednej migawki SQLite. Dziś wystarczał jeden SELECT.
- Zapis ZIP-a do unikalnego pliku tymczasowego (`create_new`). Potem flush i sync, **pełne sprawdzenie parserem importu**, atomowa podmiana i sync katalogu. To ta sama procedura co dziś, wydzielona do wspólnej funkcji.
- `export_target` bez zmian (ADR 0017).
- Kolejność wierszy: kategorie według `position`, potem ID; tagi i linki według nazwy; media według ID, jak dziś.

## Etapy

Każdy etap kończy się zielonymi testami swojej warstwy i commitem. Pracuje Sonnet (high) według tego planu, a po każdym etapie `/review-changes` z pętlą poprawek, najwyżej 6 rund.

**Etap 1. Rdzeń: format i eksport.**
- Nowy moduł `services/tag_transfer/`:
  - `format.rs`: manifest, nagłówki, kolor `#RRGGBBAA` ↔ `u32`;
  - `export.rs`;
  - wspólny bezpieczny odczyt ZIP-a wydzielony z `backup_service` bez zmiany jego zachowania.
- `csv_service` zostaje parserem i aplikatorem `assets.csv`.
- Testy jednostkowe: kolory (poprawne, złe, puste), pełne archiwum z tempfile, tag bez mediów, ikona, link, migawka.
- Strona dokumentacji `data-safety-and-portability.md` („CSV metadata transfer”: nowy podrozdział formatu) i **ADR 0084** „Metadata export is a ZIP of CSV files with tag definitions” (zastępuje decyzję „CSV format unchanged” z planu Tagów v2; odrzucone alternatywy: jeden CSV z kolumną typu rekordu oraz osobne pliki obok siebie). Do tego wpis w `docs/adr/README.md`.

**Etap 2. Rdzeń: import.**
- Parser archiwum do bazy pomocniczej, aplikator według [semantyki](#semantyka-importu-uzupełnia-braki), rozpoznanie formatu, limity.
- Use case `import_tags_csv_service` przyjmuje oba formaty (nazwa funkcji zostaje albo dostaje nazwę `import_metadata_service`; decyzja należy do etapu, bez zmiany zachowania).
- Testy:
  - jednostkowe przypadki brzegowe: zły manifest, za duży wpis, uszkodzony PNG, samopowiązanie, cykl z biblioteką (pominięty i policzony), kolor istniejący nienadpisany, kategoria NOCASE, stary CSV bez zmian;
  - `tests/core/backend_integration.rs`: eksport z biblioteki A, import do świeżej biblioteki B (tempfile), porównanie definicji, linków, ikon i przypisań; drugi import tego samego pliku nic nie zmienia (idempotencja, rewizja bez zmian).

Między commitem etapów 1–2 a etapem 4 spec E2E `a_csv_export_imports_back` jest czerwony (czyta eksport jako tekst), a klient zapisuje ZIP pod nazwą `.csv`; oba naprawiają etapy 3–4.

**Etap 3. Port i klient.**
- Pola podsumowań w modelach, `CoreBackend`, `fake_backend!`, test w `backend/core_tests.rs`.
- `PathDialogKind::OpenFile { extensions: &'static [&'static str] }` (import: `["zip", "csv"]`); eksport `SaveFile { extension: "zip" }`.
- Komunikaty wyniku w `transfer.rs`/`data.rs` z nowymi licznikami (pokazywane tylko niezerowe).
- Nowe i zmienione klucze w 11 lokalizacjach (`cargo xtask locale:check`).
- Testy klienta: `settings_data*.rs` z `FakeBackend` i `ManualExecutor`.

**Etap 4. Adapter, sterownik, E2E, dokumentacja.**
- Filtr wielu rozszerzeń w `runtime.rs`. Teksty przycisków („Eksportuj tagi (ZIP)” / „Importuj tagi (ZIP lub CSV)”, dokładne brzmienie przy implementacji) i `csvDescription`.
- Testy okna `settings_data_window.rs` i `settings_data_ported.rs`.
- Spec `settings_ops.rs`:
  - `a_csv_export_imports_back` na `exports/tags.zip` z kategorią, kolorem, ikoną i meta-tagiem; po wyczyszczeniu biblioteki i ponownym indeksie definicje wracają;
  - osobny krok: stary `.csv` nadal się importuje.
- Przepisy `verify-mediatagger`, jeśli wymieniają przyciski CSV.
- Strony `settings-operations.md` (komunikaty, reset) i `search-tags-and-media-groups.md` (wzmianka o przenoszeniu definicji).
- Spec E2E jest pisany i kompiluje się (`cargo xtask test:tools`), ale nie jest uruchamiany: użytkownik nie chce końcowego przebiegu testów.

## Ryzyka

- **Rozmiar ZIP-a z dużą liczbą ikon:** 32-pikselowy PNG ma około 1–3 KiB, więc nawet 10 000 ikon to dziesiątki MiB. Limity obejmują taki przypadek.
- **Cykl meta-tagów:** wiele par z pliku łącznie może tworzyć cykl z biblioteką. Sprawdzanie para po parze w kolejności pliku daje wynik deterministyczny, a test przypina tę kolejność.
- **Bariera mutacji:** import zmienia definicje, a strona „Tagi” może mieć otwarty modal edycji. `LibraryReset::Identity` przeładowuje stronę tagów; etap 3 sprawdza testem, że modal edycji zamyka się albo odświeża.

## Decyzje

1. **Zakres:** definicje tagów (kategorie, kolory, kategoria taga, meta-tagi, tagi zdefiniowane bez mediów) i ikony. Bez preferencji aplikacji. *(Użytkownik, 2026-12-09.)*
2. **Format:** ZIP z kilkoma plikami CSV i ikonami PNG. Odrzucone: jeden CSV z kolumną typu rekordu oraz osobny plik definicji obok CSV. *(Użytkownik, 2026-12-09.)*
3. **Konflikty:** plik tylko uzupełnia braki; istniejąca wartość w bibliotece wygrywa, a nic nie jest usuwane. *(Użytkownik, 2026-12-09.)*
4. **assets.csv w ZIP-ie zachowuje dzisiejszą semantykę** (ulubione i grupy z pliku nadpisują), żeby ZIP i stary CSV działały tak samo. *(Użytkownik, 2026-12-09.)*
5. **Jeden przycisk eksportu (ZIP) i jeden przycisk importu (ZIP lub stary CSV).** Osobny eksport samego CSV znika, bo ten sam plik jest w archiwum jako `assets.csv`. *(Użytkownik, 2026-12-09.)*
