# Tagi v2: miniatury, kolory, meta-tagi i kategorie

Plan wieloetapowy dla gałęzi `feature/tags-v2`. Stan: **zrealizowany** (etapy 0 do 11 na gałęzi `feature/tags-v2`, zob. [Stan realizacji](#stan-realizacji)). Podjęte decyzje są w sekcji [Decyzje](#decyzje).

## Cel

1. **Strona „Tagi” w ustawieniach.** Lista wszystkich tagów z filtrem, zarządzanie kategoriami i widok edycji jednego taga.
2. **Miniatura taga.** Dowolny obraz (PNG, JPEG, WebP, GIF: pierwsza klatka) zmniejszany przez rdzeń do malutkiej, kwadratowej ikony. Jest opcjonalna; bez niej tag jest czysto tekstowy. Pokazuje się w każdym chipie taga, w rozmiarze dopasowanym do tekstu.
3. **Kolory taga.** Kolor tekstu i kolor tła z próbnika kolorów, każdy z przezroczystością (RGBA). Brak koloru oznacza wygląd motywu.
4. **Meta-tagi („rodziny”).** Tagowi A przypisuję meta-tagi B, C (np. `dawid` → `blond-włosy`). Nic nie przypisuje się mediom automatycznie, ale wyszukanie `blond-włosy` znajduje też media otagowane `dawid`.
5. **Kategorie („kubełki”).** Nazwane kubełki, np. „Osoby”. Tag należy do co najwyżej jednej kategorii. W lightboxie każda kategoria ma osobne pole z podpowiedziami wyłącznie z tej kategorii, obok ogólnego pola „Tagi”.
6. **Bez osobnego narzędzia migracji.** Projekt nie zmienia struktury istniejących tabel, tylko dodaje nowe. Zakłada je `init_schema` przy pierwszym starcie nowej wersji, a istniejące dane zostają bez zmian (szczegóły w [Migracji](#migracja)).

## Stan obecny (z rozpoznania kodu)

- Schemat: `tags(id, name UNIQUE COLLATE NOCASE)` i `asset_tags(asset_id, tag_id)`. Nie ma żadnych metadanych taga. `SCHEMA_VERSION = 3` (`src-gpui/crates/media_tagger_core/src/db.rs:88`). `init_schema` jest idempotentny i nie ma osobnego mechanizmu migracji.
- Tag bez mediów jest usuwany w wielu miejscach:
  - `cleanup_orphan_tags` w `db/mutations.rs:291`, wołane po usunięciach, przy imporcie CSV, w `scan_membership.rs:172,322` i w migracji schematu;
  - `set_asset_tags_in_tx` przy ostatnim zdjętym przypisaniu;
  - `clear_library_data`.

  Tag z metadanymi musi przetrwać wszystkie te miejsca.
- `list_tags` zwraca same nazwy (`TagListPage { items: Vec<String>, total }`). W kliencie tag to wszędzie goły `String`: `KnownTags` trzyma `Arc<Vec<String>>`, a nazwy dostają też `TagIndex`, `Combobox`, `TagList` i chipy.
- Chipy tagów są rysowane w pięciu miejscach, każde z własnymi stałymi:
  - pole wyszukiwania: wysokość 18 px, tekst `label-sm`;
  - edytor tagów w lightboxie i w docku: około 24 px, tekst `label-md`;
  - okno listy tagów: około 26 px, wiersze pakowane według zmierzonej szerokości (`ChipRows::pack`);
  - wiersze podpowiedzi.

  Wspólnego widgetu nie ma.
- Filtr `tags_and` w SQL to `GROUP BY asset_id HAVING COUNT(*) = n` (`db/queries.rs`), a `tags_not` to `NOT IN`. Sesja zapytania zależy od znaczników `query_revision:tag:<nazwa>`.
- Kopia zapasowa to cała baza w ZIP-ie. Nowe tabele przechodzą przez kopię same; walidacja kopii toleruje dodatkowe tabele i kolumny. Odrzuca natomiast obce triggery i widoki oraz `performance_schema_version` > 4.
- CSV ma dokładnie 5 kolumn. Nieznane kolumny są ignorowane przy imporcie.
- Ustawienia pokazują jedną stronę naraz (ADR 0075). Nowa strona to nowy wariant `SettingsSection`.
- Istniejące elementy do ponownego użycia:
  - wstrzykiwalne okno wyboru pliku: `PathDialogKind::OpenFile`, z odpowiedziami sterownika E2E;
  - `Slider`, `TextInput`, `Modal`;
  - kolory `Rgba` z kanałem alfa w motywie.
- Czego brakuje:
  - próbnika kolorów;
  - wspólnego popovera i listy rozwijanej (jest tylko doraźna lista języków);
  - dekodowania PNG w adapterze: `decode_picture` obsługuje tylko JPEG.

## Projekt

### Model danych (rdzeń)

Nowe tabele. Tabela `tags` zostaje bez zmian, żeby nie ruszać `ON CONFLICT(name)` w trzech miejscach zapisu ani walidacji kopii.

```sql
CREATE TABLE IF NOT EXISTS tag_categories (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,   -- nazwa wyświetlana, może mieć spacje
  position INTEGER NOT NULL,                  -- kolejność pól w lightboxie
  text_color INTEGER NULL,                    -- 0xRRGGBBAA, domyślny dla tagów kategorii
  bg_color INTEGER NULL
);
CREATE TABLE IF NOT EXISTS tag_meta (          -- wiersz = tag „zdefiniowany” (przeżywa brak mediów)
  tag_id INTEGER PRIMARY KEY REFERENCES tags(id) ON DELETE CASCADE,
  category_id INTEGER NULL REFERENCES tag_categories(id) ON DELETE SET NULL,
  text_color INTEGER NULL,
  bg_color INTEGER NULL
);
CREATE TABLE IF NOT EXISTS tag_icons (         -- osobno, żeby listowanie tagów nie czytało BLOB-ów
  tag_id INTEGER PRIMARY KEY REFERENCES tag_meta(tag_id) ON DELETE CASCADE,
  png BLOB NOT NULL,                          -- 32×32 PNG z alfą, limit rozmiaru
  version INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS tag_links (         -- tag_id ma meta-tag meta_tag_id
  tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  meta_tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  PRIMARY KEY (tag_id, meta_tag_id),
  CHECK (tag_id <> meta_tag_id)
);
CREATE INDEX IF NOT EXISTS idx_tag_links_meta ON tag_links(meta_tag_id, tag_id);
CREATE INDEX IF NOT EXISTS idx_tag_meta_category ON tag_meta(category_id);
```

- **Reguła sierot.** Jeden predykat SQL w `db/`, używany przez wszystkie miejsca, które dziś usuwają tagi. Tag bez mediów jest usuwany tylko wtedy, gdy nie ma wiersza `tag_meta` i nie występuje w `tag_links` po żadnej stronie. Utworzenie taga na stronie ustawień zakłada mu wiersz `tag_meta`, nawet pusty, więc taki tag zostaje.
- **Wersja schematu: `SCHEMA_VERSION = 4`.** Starsza binarka odmówi otwarcia nowej biblioteki, zamiast po cichu skasować zdefiniowane tagi bez mediów swoim sprzątaniem sierot. Kopie zapasowe w wersjach 1–4 się odtwarzają: `init_schema` w stagingu dokłada tabele. Kopii w wersji 4 starsza aplikacja nie przyjmie, i taki ma być skutek.
- **Walidacja kopii zapasowej.** Opcjonalna, gdy tabel brak:
  - typy kolumn;
  - limit rozmiaru ikony;
  - brak cykli w `tag_links`;
  - `category_id` wskazuje istniejącą kategorię (dodatkowo pilnuje tego `foreign_key_check`).
- **Scalanie wierszy przy kanonikalizacji** (`canonicalize_tag_rows_in_tx`). Metadane i linki usuwanego duplikatu przechodzą na zachowany tag. Konflikty rozstrzyga reguła: wygrywa zachowany tag.
- **Kolory** to `INTEGER` w postaci `0xRRGGBBAA`; `NULL` oznacza wygląd motywu. Gdy tag ma tło, a nie ma koloru tekstu, kolor tekstu jest wyliczany z kontrastu po nałożeniu tła na powierzchnię motywu. Dzięki temu chip jest czytelny w trybie jasnym i ciemnym. Kolejność rozstrzygania: kolor taga, potem kolor kategorii, potem motyw.
- **Miniatura.**
  - Rdzeń dekoduje plik crate'em `image` (już jest zależnością), z limitem pikseli i rozmiaru pliku. Wycina środkowy kwadrat, skaluje do 32×32 i zapisuje jako PNG, żeby zachować przezroczystość.
  - Ikona trafia do bazy, nie do `thumbs/`, więc przechodzi przez kopię zapasową i nie znika przy „Wyczyść miniatury”.
  - Klient dostaje w danych taga tylko `icon_version`, a bajty pobiera paczkami przez `get_tag_icons(ids)`.

### Semantyka wyszukiwania z meta-tagami

- Dla każdego tagu `T` z zapytania rdzeń wylicza w tej samej transakcji odczytu domknięcie `G(T) = {T} ∪ {A : A ma meta-tag z G(T)}`. Domknięcie jest przechodnie: `dawid → blond-włosy → jasne` sprawia, że `jasne` znajduje `dawid`.
- **Włączanie.** Każde `T` daje osobną klauzulę półzłączenia `a.id IN (SELECT asset_id FROM asset_tags WHERE tag_id IN G(T))` (to samo co `EXISTS`, ale nieskorelowane; skorelowane `EXISTS` w pomiarze nie skończyło się w minutach), połączoną z resztą przez AND. Dotychczasowe `HAVING COUNT(*) = n` przestaje być poprawne, gdy grupy się nakładają. Używany jest indeks `idx_asset_tags_tag_asset`.
- **Wykluczanie.** `-T` wyklucza media z dowolnym tagiem z `G(T)`, czyli `-blond-włosy` ukrywa też `dawid`.
- **Zależności sesji.** Sesja zależy jak dotąd od znaczników `tag:<nazwa>` tagów z filtra. Zapis tagów na medium poszerza swój wpływ o wszystkie meta-tagi nad zmienionymi tagami i podbija także ich znaczniki (ADR 0078), więc zapis na `dawid` unieważnia sesję `blond-włosy`. Każda zmiana linku, usunięcie taga i zmiana nazwy podbijają rewizję `general` w tej samej transakcji.
- **Bez zmian:** `tags:N`, które liczy tylko bezpośrednie tagi, `gN:` i zapytanie bez filtra.
- **Cykle.** Zapis linku odmawia, gdy powstałby cykl. Walidacja kopii pilnuje tego samego.
- Klient (`query_impact.rs`) nie zna domknięcia. Rdzeń zwraca w `TagQueryImpact` zmienione tagi poszerzone o meta-tagi nad nimi, więc dotychczasowa reguła (odświeżaj, gdy filtr nazywa zmieniony tag) działa bez flagi `has_links` po stronie klienta, a zwykłe tagi zostają przy tańszej regule.

### Kategorie

- Kategoria to atrybut taga (`tag_meta.category_id`), a nie przypisania. Nazwy tagów zostają globalnie unikalne, więc gramatyka wyszukiwania, CSV i `asset_tags` się nie zmieniają.
- **Lightbox.** Pod polem „Tagi” jest pole każdej kategorii, w kolejności `position`. Każde pole pokazuje chipy tagów swojej kategorii i podpowiada tylko je. Ogólne pole „Tagi” podpowiada tylko tagi bez kategorii. Wpisanie w nim dokładnej nazwy taga z kategorii i tak go przypisuje, a chip trafia do kubełka tej kategorii.
  - Nowa nazwa wpisana w pole kategorii tworzy tag w tej kategorii, atomowo z zapisem: `set_asset_tags` z `new_tags_category`.
  - Nazwa istniejącego taga z innej kategorii jest odrzucana z komunikatem.
  - Zapis dalej wysyła pełną listę tagów medium. Lightbox składa ją z kubełków, więc kolejka zapisów i reguła „publikuj kanoniczny wynik” zostają.
- **Dock zbiorczy.** Jedno pole tagów z przełącznikiem kategorii (segmentowy, gdy jest do 4 kategorii, lista, gdy więcej). Zapis pozostaje „tylko dodaje”.
- **Wyszukiwanie.** Gramatyka się nie zmienia. Chipy dostają kolor i ikonę. Ewentualny operator `kategoria:` jest poza zakresem.
- **Okno listy tagów.** Sekcje według kategorii; „Bez kategorii” na początku.
- **CSV.** Format się nie zmienia. Definicje tagów (kategorie, kolory, ikony, linki) przenosi kopia zapasowa.

### Strona „Tagi” w ustawieniach

- Nowy wariant `SettingsSection::Tags` (id `tags`), czyli nowy link `settings-nav:tags` w nawigacji.
- **Karta „Kategorie”.** Lista kategorii z kolejnością (w górę i w dół), nazwą, domyślnymi kolorami, dodawaniem i usuwaniem. Usunięcie kategorii robi z jej tagów tagi bez kategorii.
- **Karta „Tagi”.**
  - Filtr tekstowy i filtr kategorii.
  - Lista wirtualizowana (biblioteka może mieć dziesiątki tysięcy tagów), z rozmiarem wiersza jak lista folderów (36 px).
  - Każdy wiersz: miniatura, podgląd chipa, nazwa, kategoria, liczba mediów i liczba meta-tagów.
  - Przycisk „Nowy tag”.
- **Widok edycji taga** (modal średni):
  - nazwa (zmiana nazwy, a gdy nazwa już istnieje, scalenie po potwierdzeniu);
  - kategoria (lista);
  - miniatura: „Wybierz obraz…” przez `PathDialogKind::OpenFile` i „Usuń”, z podglądem w trzech rozmiarach chipa;
  - kolor tekstu i kolor tła, każdy z próbnikiem i przezroczystością;
  - **podgląd chipa na żywo, w jasnym i ciemnym tle**;
  - meta-tagi (edytor z chipami i podpowiedziami);
  - „Należą tu” (tagi, które mają ten tag jako meta-tag, tylko do odczytu, z przejściem do edycji);
  - „Pokaż w galerii” (ustawia wyszukiwanie i zamyka ustawienia);
  - „Usuń tag” (zdejmuje go ze wszystkich mediów, z potwierdzeniem pokazującym liczbę mediów).
- **Dwie klasy operacji.**
  - *Zmiany metadanych* (kolory, ikona, kategoria, linki) to zwykłe zapisy przez port. Odświeżają `KnownTags`, a linki dodatkowo zapytanie.
  - *Zmiany nazw i mediów* (zmiana nazwy, scalenie, usunięcie) to operacje runnera ustawień w barierze konserwacji biblioteki, jak import CSV. Kończą się `LibraryReset::Identity`, więc edytory, cache detali i lista tagów wczytują się na nowo. Wyszukiwanie zawierające starą nazwę jest czyszczone z komunikatem.
- **Próbnik kolorów** to nowa kontrolka:
  - stan i logika HSV, alfa i hex w `media_tagger_client::controls`;
  - widok w `media_tagger_gpui::ui`;
  - pole HSV, suwak odcienia, suwak alfy (istniejący `Slider`), pole hex `#RRGGBBAA`, kilkanaście gotowych próbek i „Domyślny (motyw)”;
  - wpis na tablicy `kit`.

  Ryzyko: jeśli przypięty GPUI nie ma gradientów tła, pole HSV staje się siatką próbek, a odcień, nasycenie i jasność ustawia się suwakami. Sprawdzić na początku etapu.

  Rozstrzygnięte w etapie 6: przypięty GPUI ma `linear_gradient` (dwa punkty kolorów; używa go już pasek wideo w lightboxie), więc pole HSV jest czystym odcieniem pod dwoma gradientami (biały do przezroczystego, przezroczysty do czarnego), a suwak odcienia składa się z sześciu gradientów dwupunktowych. Rozwiązanie awaryjne nie było potrzebne.

### Chip taga: jeden widok wszędzie

- `TagInfo { id, name, category_id, text_color, bg_color, icon_version, has_links }` w `media_tagger_core::models` (klient może importować tylko `models`).
- `KnownTags` trzyma `Arc<Vec<TagInfo>>`, mapę nazwa → indeks i pochodny `Arc<Vec<String>>`, dzięki czemu `TagIndex`, `Combobox` i `TagList` zmieniają się minimalnie. Indeks podpowiedzi powstaje osobno dla każdej kategorii, jako cache po `Arc`.
- Wspólny element `TagChip`:
  - klasy rozmiaru: `Search` (wysokość 18, ikona 14), `Editor` (24, ikona 16), `List` (26, ikona 18) i `Row` (36) dla ustawień;
  - opcjonalny przycisk ×;
  - stany include i exclude w oknie listy tagów jako ramka na kolorze taga;
  - chip wykluczenia w wyszukiwaniu zachowuje czerwony styl błędu, a do tego ma ikonę.
- Ikona jest okrągła, z `object_fit: Cover`. Ikony ładuje i trzyma encja `TagIcons` w adapterze: dekodowanie PNG poza wątkiem UI (`guarded`), cache LRU ograniczony bajtami i zwalnianie tekstur przez `drop_image`.
- `ChipRows::pack` i `chip_text_width` uwzględniają szerokość ikony.
- Wiersze podpowiedzi mają ikonę i kropkę koloru.

### Meta-tagi w lightboxie

Lightbox nie pokazuje meta-tagów pochodnych (decyzja 3): meta-tagi działają tylko w wyszukiwaniu i na stronie „Tagi”.

## Migracja

- Twoja decyzja: osobne narzędzie tylko wtedy, gdy zmienia się struktura istniejących tabel. Ten projekt jej nie zmienia: `tags`, `asset_tags` i `assets` zostają takie same, a dochodzą cztery nowe tabele i dwa indeksy.
- Nowe tabele zakłada `init_schema` przy pierwszym starcie nowej wersji, w ten sam idempotentny sposób co dotąd (ADR 0059). Istniejące tagi zostają tagami bez kategorii, bez kolorów i ikon.
- Mapowania nie ma, a etap z narzędziem migracji wypada.
- Gdyby w trakcie realizacji okazało się, że trzeba zmienić istniejącą tabelę, plan wraca do tego punktu. Wtedy powstaje narzędzie, które uruchamiasz sam: `--dry-run`, kopia bazy, odmowa przy działającej aplikacji.
- Przed pierwszym uruchomieniem wersji 4 na prawdziwej bibliotece zrób kopię zapasową z ustawień (Import i eksport → kopia). Wersja 4 nie ma powrotu do starszej binarki.

## Etapy

Każdy etap kończy się tak:

1. Bramki: `bun run rust:fmt`, `bun run rust:clippy`, testy dotkniętych crate'ów, `bun run locale:check` przy nowych tekstach, a przy zmianach widoków również `bun run test:gpui`.
2. Pętla `/review-changes`. Każde znalezisko jest poprawiane i przegląd idzie od nowa, aż wyjdzie 0 znalezisk, maksymalnie przez 6 rund. Nienaprawione znaleziska po 6. rundzie trafiają do raportu etapu.
3. Przejrzenie diffu pod kątem danych prywatnych, `bun run privacy:check`, a potem commit na `feature/tags-v2`.

Bez worktree (`CLAUDE.md` projektu tego zabrania). Etapy idą po kolei na tej gałęzi.

Modele: **Opus** planuje etap, bierze etapy trudne i szerokie oraz robi przegląd końcowy. **Sonnet (high)** buduje etapy dobrze odgraniczone. Fable nie jest używany.

| # | Etap | Zakres | Buduje | ADR |
| --- | --- | --- | --- | --- |
| 0 | Poprawka z backlogu | Błąd 2 z `rozwoj-apki.md`: zdjęcie taga, po którym filtruję, nie przebudowuje wyników. Ten sam kod (`query_impact.rs`), który zmienia etap 3. | Sonnet | – |
| 1 | Schemat definicji tagów | Tabele, `SCHEMA_VERSION 4`, aktualizacja `init_schema` i test idempotencji od schematu v1–v3, reguła sierot we wszystkich miejscach, scalanie przy kanonikalizacji, czyszczenie biblioteki, walidacja kopii v1–v4, test „biblioteka z Tauri otwiera się” | Opus | [0076](../../adr/0076-tag-definitions-schema-version-4-and-the-orphan-rule.md) definicje tagów, wersja 4, reguła sierot |
| 2 | Przypadki użycia i port | `TagInfo` w `list_tags`; `list_tag_definitions` (z liczbami mediów, filtrami i stronami); `create_tag`, `update_tag_style`, `set_tag_category`, `set_tag_icon(path)`/`clear_tag_icon`, `get_tag_icons`, `set_tag_meta_tags` (z kontrolą cykli); CRUD i kolejność kategorii; `rename_tag` (ze scaleniem), `delete_tag`; `set_asset_tags(…, new_tags_category)`. Każda metoda ma `fake_backend!` i test w `core_tests.rs`. | Opus | [0077](../../adr/0077-tag-definitions-on-the-backend-port.md) definicje tagów na porcie |
| 3 | Semantyka meta-tagów | Domknięcie w zapytaniu, klauzule `EXISTS` na każdy tag, wykluczanie, zależności sesji, reguła `query_impact` dla tagów z linkami, pomiar na 1M mediów i 10k linków | Opus | 0078 semantyka wyszukiwania |
| 4 | Słownik po stronie klienta | `KnownTags` z `TagInfo`, indeksy podpowiedzi według kategorii, `TagIcons` (pobieranie po wersji), testy na `FakeBackend`/`ManualExecutor` | Sonnet | – |
| 5 | Wspólny `TagChip` | Jeden widok chipa w pięciu miejscach, dekodowanie PNG, cache ikon, pakowanie wierszy z ikoną, testy okien i renderu | Sonnet | [0079](../../adr/0079-tag-icons-are-exactly-64-px.md) ikony dokładnie 64 px (rozmiar zmieniony na 32 px: [0081](../../adr/0081-tag-icons-are-32-px.md)) |
| 6 | Próbnik kolorów | Kontrolka (model, widok, `kit`), czytelność kontrastu, testy klawiatury i focusu | Sonnet | – |
| 7 | Strona „Tagi”: lista i edycja metadanych | `SettingsSection::Tags`, karta kategorii, lista tagów, modal edycji (kolory, ikona, kategoria, meta-tagi, podglądy), klucze w 11 językach | Opus (model) + Sonnet (widoki) | 0080 strona tagów (opcjonalnie dopisek do 0075) |
| 8 | Strona „Tagi”: zmiana nazwy, scalenie, usunięcie | Operacje runnera w barierze konserwacji, potwierdzenia, reset tożsamości, czyszczenie wyszukiwania ze starą nazwą | Opus | – |
| 9 | Kubełki w lightboxie i docku | Wiele edytorów w panelu bocznym, przełącznik kategorii w docku, selektory E2E z sufiksem kategorii, fakty sondy | Opus | – |
| 10 | Okno listy tagów według kategorii | Sekcje, ikony i kolory w oknie listy tagów | Sonnet | – |
| 11 | E2E i dokumentacja | Scenariusz `settings-tags`, spec `tags-v2` (ikona przez `dialog`, kolory, kategoria, meta-tag w wyszukiwaniu, odczyt `media.db`), poprawka SQL w `library-edits.js`, przepisy `verify-mediatagger`, `database.md`, `search-tags-and-media-groups.md`, `settings-operations.md`, `data-safety-and-portability.md`, `testing.md` | Sonnet | – |

Kolejność ma znaczenie: od 1 do 3 to rdzeń, od 4 do 6 fundamenty interfejsu, a od 7 do 10 funkcje. Etapy 5 i 6 nie zależą od siebie. Etapy 4 do 10 dokładają własne testy okien i klucze 11 języków. Etap 11 zbiera E2E, bo sesje okna idą po jednej.

## Ryzyka

- **Wydajność domknięcia** przy dużych rodzinach i milionie mediów. Pomiar jest w etapie 3; jeśli wyjdzie źle, rozważam materializację domknięcia w tabeli przebudowywanej przy zmianie linków. To byłoby osobne ADR.
- **Gradienty w przypiętym GPUI** do pola HSV. Rozstrzygnięte w etapie 6: są, rozwiązanie awaryjne niepotrzebne.
- **Wiele edytorów w lightboxie.** Focus, Tab, warstwa listy podpowiedzi i stałe selektory E2E (`lightbox-tag`) muszą dostać identyfikator kategorii.
- **Zmiana nazwy i usunięcie przy dużych bibliotekach.** Zapis trzyma blokadę zapisu SQLite podobnie jak zapis zbiorczy (2–3 s na milion przypisań). Dlatego idzie przez runner z postępem, a nie jako zapis z edytora.
- **Wersja 4 jest bez powrotu.** Po pierwszym starcie nowej wersji starsza binarka nie otworzy biblioteki. Przed pierwszym uruchomieniem na prawdziwej bibliotece trzeba zrobić kopię zapasową z ustawień.

## Decyzje

1. **Kategoria to atrybut taga.** Tag należy do jednej kategorii albo do żadnej, a nazwy są globalnie unikalne. Odrzucona alternatywa: ta sama nazwa w różnych kategoriach, bo zmienia gramatykę, CSV i unikalność. *(Potwierdzone.)*
2. **Ogólne pole „Tagi” podpowiada tylko tagi bez kategorii.** Dokładna nazwa taga z kategorii wpisana w to pole i tak trafia do swojego kubełka. *(Potwierdzone.)*
3. **Meta-tagi są przechodnie i wykluczanie też jest rozszerzane.** Lightbox nie pokazuje pochodnych meta-tagów. *(Potwierdzone.)*
4. **Migracja.** Struktura istniejących tabel się nie zmienia, więc nie ma osobnego narzędzia ani mapowania danych. *(Potwierdzone.)*
5. **`SCHEMA_VERSION = 4`, bez powrotu.** Bez podbicia wersji starsza binarka otworzyłaby bibliotekę i swoim sprzątaniem sierot skasowała zdefiniowane tagi bez mediów razem z ich metadanymi. *(Rekomendacja; do zgłoszenia sprzeciwu przed etapem 1.)*
6. **Etap 0**, czyli poprawka błędu 2 z backlogu, jest w planie. *(Rekomendacja; można go wyrzucić.)*

## Stan realizacji

Etapy 0 do 11 są zrealizowane na gałęzi `feature/tags-v2`; każdy etap to jeden commit (etap 0: `5a35036`, 1: `06744fd`, 2: `d620d49`, 3: `f7c9a06`, 4: `c26a5ba`, 5: `c8e0f4f`, 6: `90aeb46`, 7: `7a9b106`, 8: `9418004`, 9: `824a24a`, 10: `39c9e44`; etap 11 jest w commicie, który zamyka plan). Etap 11 dodał scenariusz `settings-tags` (seed `tags`), spec `tags-v2` w warstwie `core`, cele `control:<id>` okna sterującego i przepisy `verify-mediatagger`, a w dokumentacji uzupełnił `database.md`, `search-tags-and-media-groups.md`, `settings-operations.md`, `data-safety-and-portability.md` i `testing.md`. W prawdziwym oknie wyszło jedno odstępstwo od założeń: lista kategorii w docku jest rysowana jako `deferred`, więc Tab z przycisku pomijał jej opcje; teraz otwarcie listy przenosi fokus na wybraną opcję.
