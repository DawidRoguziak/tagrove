# Tagi v2: nowy wygląd modala edycji i strony „Tagi”

Plan dla gałęzi `feature/tags-v2`, po planie [Tagi v2](../tags-v2/README.md) (etapy 0–11 zrealizowane). Stan: **zrealizowany** (decyzje z 2026-12-05 w sekcji [Decyzje](#decyzje); etapy: 1 `55ea5a0`, 2 `6399beb`, 3 `e7f2050`, 4 w commicie, który zamyka plan). Wzorem są dwa projekty od użytkownika: modal „Edit tag” w dwóch kolumnach i strona „Tagi” z kafelkami kategorii i tabelą tagów. Plan zmienia wygląd; zachowanie i dane zostają, z wyjątkami wymienionymi w [Decyzjach](#decyzje).

## Stan obecny (zrzuty z sesji `gpui:control`, scenariusz `settings-tags`)

**Modal edycji** (`tag_editor_dialog`, `views/settings/tags.rs:2090`, `ModalSize::Medium`, ~520 px): jedna kolumna przewijana w pionie, około trzech ekranów.

- Kolejno: nazwa i „Rename”, podpowiedź, „Media with this tag: N” zwykłym tekstem, kategoria (przyciski), ikona (trzy chipy, pod nimi dwa przyciski, pod nimi podpowiedź), **dwa pełne próbniki kolorów** (tekst, tło), każdy z 16 próbkami w dwóch rzędach i własnym „Default (theme)”, podgląd, meta-tagi, „Belongs here”.
- Stopka: „Show in gallery”, „Delete tag”, „Close” w jednym rzędzie, od lewej. Brak przycisku × w nagłówku.

**Strona „Tagi”** (`tags_section`, `tags.rs:1160`):

- Nagłówek strony „Tags” z opisem nad kartami (inne strony ustawień mają nagłówek wewnątrz karty).
- Kategorie: wiersz na kategorię z dwiema kropkami kolorów, **stale widocznym polem nazwy** i przyciskiem „Rename”, ikonami palety, w górę, w dół, kosza. Pole „New category name” i „Add category” pod listą.
- Wszystkie tagi: pole filtra, pod nim rząd przycisków kategorii, pod nim pole i „New tag”, potem tabela (kolumny Name, Category, Media, Meta-tags; wiersz 36 px, chip w ramce wyższej niż wiersz, brak akcji w wierszu).

## Docelowy wygląd

### Modal edycji

Rozmiar `ModalSize::Large` (do 68 rem = 1088 px). Trzy pasy: nagłówek, ciało w dwóch kolumnach, stopka; pasy rozdziela linia `outline_variant`.

- **Nagłówek:** ikona ołówka, tytuł „Edit tag”, pionowa kreska, odznaka mono z ikoną obrazu „Media with this tag: N” (dziś tekst w sekcji nazwy), po prawej przycisk × (zamyka jak Escape).
- **Lewa kolumna** (sekcje rozdzielone linią):
  - *Name:* pole i „Rename” w jednym rzędzie, podpowiedź pod spodem.
  - *Category:* przyciski kategorii; wybrana wypełniona akcentem (jak filtr „All categories” na stronie).
  - *Icon:* etykieta z podpowiedzią wyrównaną do prawej; w jednym rzędzie trzy chipy podglądu, „Choose image…” i „Remove”.
  - *Meta-tags:* etykieta ze stanem po prawej („No meta-tags” albo liczba), chipy, pole z ikoną łańcucha, podpowiedź pod polem.
  - *Belongs here:* ramka z etykietą po lewej i treścią po prawej (komunikat pustki albo chipy członków, klikalne jak dziś).
- **Prawa kolumna:**
  - przełącznik segmentowy „Text colour | Background” z kropką bieżącego koloru przy każdej opcji, po prawej „Default (theme)” dla wybranego slotu;
  - **jeden** próbnik dla wybranego slotu: pole HSV, suwak odcienia, suwak przezroczystości, rząd „podgląd koloru + pole hex”, próbki jak dziś (16 w dwóch rzędach po 8);
  - linia, etykieta „LIVE PREVIEW” (wersaliki), dwie karty podglądu obok siebie: „Light background”, „Dark background”.
- **Stopka:** po lewej „Delete tag” (danger, ikona kosza); po prawej „Close” i „Show in gallery” (primary, ikona galerii).
- **Wąskie okno:** poniżej progu szerokości (do ustalenia w etapie 1, ok. 820 px treści) kolumny układają się jedna pod drugą. Ciało przewija się jako całość (jeden `ScrollArea` z paskiem, ADR 0049); nagłówek i stopka stoją.

### Strona „Tagi”

- Nagłówek strony „Tags” z opisem **zostaje** nad kartami.
- **Karta „Categories”:**
  - nagłówek karty: tytuł i opis po lewej; pole „New category…” i „+ Add category” po prawej;
  - kategorie jako kafelki jeden pod drugim na całą szerokość karty (decyzja 7): kropka koloru kategorii, nazwa, po prawej ikony: ołówek (zmiana nazwy), paleta, w górę, w dół, kosz. Bez licznika tagów (decyzja 3);
  - zmiana nazwy: ołówek zamienia nazwę w kafelku w pole tekstowe (Enter zapisuje, Escape i utrata fokusu anulują). Stałe pole i przycisk „Rename” znikają;
  - paleta otwiera próbniki kolorów kategorii jak dziś (pod kafelkiem, na całą szerokość karty).
- **Karta „All tags”:**
  - nagłówek karty: „All tags” i odznaka mono „N total” (`list_total`); po prawej pole „Name of new tag…” i „+ New tag”;
  - pasek filtra w ramce: pole z ikoną lupy po lewej, chipy kategorii po prawej („All categories”, „Uncategorized”, kategorie); wybrany chip wypełniony akcentem;
  - tabela w ramce: pasek nagłówka kolumn na tle `surface_container`, kolumny **Tag | Category | Media | Meta-tags | Actions**, wiersze ok. 46 px z linią między wierszami;
  - *Tag:* chip taga (`TagChip`, rozmiar `Row`) bez dodatkowej ramki wokół;
  - *Category:* odznaka w kolorach kategorii (tło kategorii z przezroczystością, tekst w kolorze kategorii; bez kolorów: odznaka tonu akcentu); bez kategorii: zwykły wyciszony tekst „Uncategorized”;
  - *Media, Meta-tags:* liczby mono wyrównane do prawej, z separatorem tysięcy (`I18n::format_count`);
  - *Actions:* ołówek (otwiera modal; kliknięcie wiersza nadal też otwiera) i „Show in gallery” (ikona wyjścia). Usuwanie tylko w modalu (decyzja 4).

## Braki do uzupełnienia

| Brak | Gdzie | Uwagi |
| --- | --- | --- |
| Ikony: ołówek, wyjście (external), łańcuch, obraz/galeria, plus | `assets/icons/*.svg`, `IconName` w `media_tagger_client/src/icons.rs` | Rysowane w stylu istniejących (viewBox 24, `stroke-width 1.8`, zaokrąglone końce); wpis na tablicy `kit` |
| Opcja segmentu z kropką koloru | `ui/segmented.rs` (`SegmentedOption`) | Pole `dot: Option<Option<Rgba>>` (builder `.dot(Option<Rgba>)`); `Some(None)` rysuje pustą kropkę (kolor motywu) |
| Próbnik bez własnego „Default (theme)” | `ui/color_picker.rs` | Właściciel rysuje „Default” sam (nowa metoda `choose_default` emituje to samo zdarzenie co dziś przycisk); próbki bez zmian; Tab i strzałki bez zmian |
| Nagłówek modala z ikoną, odznaką i × | `ui/modal.rs` | Funkcja `modal::header(theme, icon, title, badge, close: Option<Button>)` i `modal::close_button`; × z `aria_label` i tooltipem `common.close`, cel E2E `@button:common.close`; odznaka mono `ui/badge.rs` |
| „Show in gallery” z wiersza | `TagsCommand` w `media_tagger_client/src/settings/tags.rs` | `ShowTagInGallery(id)` działające bez otwartego modala; dziś operacja czyta tag z edytora |
| Zmiana nazwy kategorii w miejscu | stan widoku `CategoryParts` + `RenameCategory` | Pole tworzone przy wejściu w edycję, nie dla każdej kategorii stale |

## Teksty (11 języków)

Zmienione wartości (klucze zostają): `settings.tags.list.uncategorized` → „Uncategorized”, `list.columnName` → „Tag”, `editor.preview` → „Live preview”, `editor.previewLight` → „Light background”, `editor.previewDark` → „Dark background”, `categories.newPlaceholder` → „New category…”, `list.newTagPlaceholder` → „Name of new tag…”, `list.filterPlaceholder` → „Filter by name…”, `editor.metaTagsPlaceholder` → „Add a meta-tag…”, `editor.iconHint` → „PNG, JPEG, WebP or GIF; middle square”, `editor.metaTagsEmpty` → „No meta-tags”.

Nowe klucze: `settings.tags.categories.renameField` (etykieta dostępności pola), `settings.tags.list.total` („{{count}} total”), `settings.tags.list.columnActions`, `settings.tags.list.edit`, `settings.tags.list.showInGallery` (tooltipy akcji wiersza), `settings.tags.editor.colorSlot` (etykieta przełącznika), `settings.tags.editor.slotText` („Text colour”), `settings.tags.editor.slotBackground` („Background”).

Usuwane, gdy przestaną być używane: `settings.tags.categories.rename` (zostaje jako tooltip ołówka, jeśli pasuje), `editor.membersHint` (przechodzi do tooltipa ramki „Belongs here”), `list.create`. `bun run locale:check` pilnuje parytetu.

## Selektory E2E i testy, które się zmienią

- Zostają: `@control:tags-row-<name>`, `@control:tag-category-<id>`, `@field:tag-name`, `@field:lightbox-tag` w modalu, `@button:settings.tags.editor.*`, `@control:tag-text-hex` i `@control:tag-background-hex`.
- **Zmiana zachowania:** pole hex tła jest rysowane dopiero po wybraniu slotu „Background”. Spec `e2e/gpui/specs/tags-v2.js` i przepis w `.claude/skills/verify-mediatagger/SKILL.md` dostają krok `click @control:tag-color-slot-background`.
- Nowe: `@control:tag-color-slot-text|background`, `@control:tag-color-default`, `@control:tags-row-<name>-edit|gallery`, `@control:tags-category-<id>-rename-field`, `@button:common.close` w nagłówku modala.
- Zmiana nazwy kategorii: `@control:tags-category-<id>-name` przestaje być stałym polem; spec i testy okien klikają ołówek (`-rename`) przed pisaniem.
- Testy okien: `tests/views/tags_window.rs` (1606 linii) i `settings_render.rs` — kolejność Tab w modalu (lewa kolumna, przełącznik slotu, próbnik, stopka), zamykanie ×, próbnik po przełączeniu slotu zachowuje swój stan, akcje wiersza, edycja nazwy kategorii (Enter, Escape, blur), układ jednokolumnowy w wąskim oknie, rząd 46 px w wirtualnej liście.
- Testy klienta: `settings/tags/tests.rs` dla `ShowTagInGallery` bez otwartego edytora. Rdzeń i port bez zmian.

## Etapy

Każdy etap kończy się jak w planie [Tagi v2](../tags-v2/README.md#etapy): bramki (`rust:fmt`, `rust:clippy`, testy dotkniętych crate'ów, `test:gpui`, `locale:check`), pętla `/review-changes` do 0 znalezisk (najwyżej 6 rund), przegląd diffu pod kątem prywatnych danych, `privacy:check`, commit na `feature/tags-v2`. Bez worktree.

| # | Etap | Zakres | Buduje |
| --- | --- | --- | --- |
| 1 | Prymitywy | Ikony (5) i `IconName`; kropka w `SegmentedOption`; próbnik z zewnętrznym „Default”; `modal::header` z ikoną, odznaką i ×; wpisy `kit`; testy okien kontrolek | Sonnet |
| 2 | Modal edycji | `ModalSize::Large`, nagłówek, dwie kolumny z progiem na jedną, jeden widoczny próbnik z przełącznikiem slotu (dwie encje `ColorPicker` zostają, rysowana jest wybrana), podgląd obok siebie, stopka; teksty; testy okien | Sonnet |
| 3 | Strona „Tagi” | `ShowTagInGallery(id)` w modelu z testem klienta; karta kategorii (kafelki, zmiana nazwy w miejscu); karta tagów (nagłówek z licznikiem i „New tag”, pasek filtra, tabela z nagłówkiem, odznaki kategorii, liczby mono, akcje edycji i galerii), `TAG_ROW_HEIGHT` 36 → 46; teksty; testy okien | Sonnet |
| 4 | E2E i dokumentacja | Spec `tags-v2` (slot tła, ołówek kategorii, akcje wiersza), przepisy `verify-mediatagger`, `testing.md` (nowe cele), `search-tags-and-media-groups.md` (strona „Tagi”), zrzuty z `gpui:control` porównane z projektem w obu motywach | Sonnet + przegląd końcowy Opus |

Etap 2 i 3 potrzebują 1. ADR nie jest potrzebny: zmiana nie dotyka niezmienników, schematu, portu ani kontraktu.

## Ryzyka

- **Kolejność fokusu w dwóch kolumnach.** Dziś Tab idzie z góry na dół jednej kolumny; po zmianie lewa kolumna, potem prawa, potem stopka. Test okna przypina kolejność.
- **Ukryty próbnik.** Zmiana w ukrytym slocie (np. przeciągnięcie przerwane przełączeniem) musi się zatwierdzić albo anulować: przełączenie slotu woła `cancel_drag` na zostawianym próbniku.
- **Wysokość wiersza 46 px** zmienia liczbę wierszy w widoku i strony pobierania listy (`publish_tags_viewport`); testy klienta `list.rs` liczą zakresy od stałej, więc przechodzą, ale fakty sondy z zakresem widocznych wierszy w specu mogą wymagać nowych wartości.

## Decyzje

Potwierdzone 2026-12-05:

1. **Jeden próbnik z przełącznikiem „Text colour | Background”** zamiast dwóch pełnych próbników. Dwie encje zostają, więc stan i zdarzenia się nie zmieniają. *(Wynika z projektu.)*
2. **Próbki zostają jak są:** 16 w dwóch rzędach po 8 (projekt pokazuje 12 w jednym rzędzie).
3. **Bez licznika „N tags” w kafelku kategorii.** Rdzeń i port się nie zmieniają.
4. **Usuwanie taga tylko w modalu.** Wiersz tabeli ma dwie akcje: edycję i „Show in gallery”.
5. **Nagłówek strony „Tags” zostaje.**
6. **Zmiana nazwy kategorii w miejscu** (ołówek → pole) zamiast stałego pola z „Rename”. *(Wynika z projektu.)*

Decyzja użytkownika z 2026-12-06:

7. **Kafelki kategorii jeden pod drugim na całą szerokość karty**, w żadnym oknie w dwóch kolumnach (projekt pokazywał je obok siebie; logiczniej jest pod sobą). Próbniki otwartej kategorii leżą pod listą kafelków.

## Stan realizacji

- Etapy 1–3 przeszły pętlę `/review-changes` do zera znalezisk (etap 2: 4 rundy, etap 3: 2 rundy). Zmiana nazwy kategorii w miejscu (Enter, kliknięcie obok) i akcja „Show in gallery” z wiersza sprawdzone w oknie `gpui:control`.
- Odstępstwa od planu: chip w tabeli ma rozmiar `List` (26 px), bliżej projektu niż `Row`; reguła kolorów odznaki kategorii jest w kliencie (`controls::category_badge_colors`); pole zmiany nazwy kategorii ma etykietę `categories.nameLabel` (bez nowego klucza `renameField`); „LIVE PREVIEW” bez odstępów między literami (brak wsparcia w przypiętym GPUI).
- Etap 4: spec `tags-v2` przechodzi 12/12 w prawdziwym oknie (`bun run test:e2e:gpui -- --spec tags-v2`); krok zmiany nazwy przewija stronę do wiersza, bo przy pięciu kategoriach strona jest dłuższa niż okno.
