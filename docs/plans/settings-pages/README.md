# Podstrony ustawień

Status: zatwierdzony 2026-12-05 z decyzjami D1–D9 jak niżej; w realizacji (E1, E2, E3 zrobione; [ADR 0075](../../adr/0075-settings-show-one-page-at-a-time.md)). Samodzielny plan, nie epik portu GPUI.

Przed startem przeczytaj `CLAUDE.md`, `docs/subsystems/settings-operations.md` („The settings page”), `docs/frontend/gpui-architecture.md` („Traps of the pinned GPUI”: kolejność Tab, pomiar treści przewijanej) i `docs/development/testing.md` („GPUI window driver and session test”, tabela „State probe”).

## Cel

Strona ustawień przestaje być jedną długą stroną z siedmioma sekcjami i nawigacją, która przewija do sekcji. Każda pozycja menu to **osobna podstrona**: kliknięcie w menu rysuje tylko opcje tej kategorii, a menu zaznacza podstronę, która jest pokazana (nie tę, która akurat jest w widoku przewijania).

## Stan dziś

- Sekcje: `SettingsSection` (`media_tagger_client/src/settings/navigation.rs`): Scan, Appearance, Language, ImportExport, Duplicates, Danger, About; id `scan`, `appearance`, `language`, `import-export`, `duplicates`, `danger`, `about`.
- Widok: `SettingsView` (`media_tagger_gpui/src/views/settings.rs`) rysuje wszystkie siedem sekcji jako dzieci jednego przewijanego kontenera (`BODY_SELECTOR`). Menu (`SettingsView::nav`) leży absolutnie obok, 124 px od góry okna.
- Zaznaczenie w menu wynika z pozycji przewinięcia: `active_section`, `NavigationMark` (klik, który nic nie przewinął; okno tylko przesunięte vs. zmiana rozmiaru), `ScrollMetrics`, `scroll_target`, `ACTIVE_LINE`. Kliknięcie: `activate_section` → fokus na sekcję + `navigate` (skok przewinięcia).
- „Add first folder” otwiera stronę z podświetloną sekcją skanu i jednorazowo, animowanie, przewija ją na środek (`drive_scroll`, `settings::scroll::{ScrollAnimator, center_scroll_target}`).
- `SettingsView` jest tworzony od nowa przy każdym otwarciu ustawień (`views/shell.rs`), więc nic z widoku nie przeżywa zamknięcia strony.
- Scenariusze (`scenario.rs`, pole `section`) i `Runtime::scripted_settings_section` symulują kliknięcie w menu po ułożeniu strony; fakt sondy `settings.section` to `active_section()` (`control/facts.rs`).
- Specyfikacje E2E klikają `@settings-nav:<id>` (`e2e/gpui/specs/settings-ops.js`, `appearance.js`), przepisy `verify-mediatagger` też.

## Decyzje (propozycja; do potwierdzenia)

| # | Pytanie | Propozycja | Uzasadnienie |
| --- | --- | --- | --- |
| D1 | Podział na podstrony | 1:1 z dzisiejszym menu: siedem podstron, te same id, ikony i etykiety. Wygląd i Język zostają osobno. | Zero nowych tekstów, zero zmian nazw celów sterownika (`settings-nav:<id>`). Język to krótka strona, ale łączenie to osobna decyzja projektowa. |
| D2 | Gdzie żyje bieżąca podstrona | W `AppRuntime` (pole `settings_page: SettingsSection`), na czas działania aplikacji; **nie** w `ui-preferences.json`. Ponowne otwarcie ustawień wraca do ostatniej podstrony; start aplikacji = Skan. | Widok jest tworzony od nowa przy każdym otwarciu, więc stan musi być w runtime (zasada z gpui-architecture.md). Bez zapisu w preferencjach nie zmienia się format pliku. |
| D3 | „Add first folder” | Zawsze otwiera podstronę Skan (z podświetleniem jak dziś). **Animowane przewinięcie na środek znika** razem z `settings::scroll` (`ScrollAnimator`, `center_scroll_target`) i `drive_scroll`. | Sekcja skanu jest teraz pierwsza i jedyna na swojej podstronie, jej góra leży pod nagłówkiem; przewijanie jej „na środek” tylko zsuwałoby nagłówek karty. To był jedyny animowany scroll strony. |
| D4 | Przewinięcie przy zmianie podstrony | Każda podstrona startuje od góry (offset 0); jeden `ScrollHandle` dla treści, zerowany przy przełączeniu. | Przewidywalne; zapamiętywanie offsetu per podstrona nie daje wiele przy krótkich stronach. |
| D5 | Zaznaczenie w menu | Zaznaczona jest pokazana podstrona (`aria_selected`, ten sam wygląd co dziś). `active_section`, `NavigationMark`, `ScrollMetrics`, `scroll_target`, `ACTIVE_LINE` i obserwator rozmiaru okna dla menu znikają. | Zaznaczenie nie zależy już od pozycji, ruchu ani rozmiaru okna. |
| D6 | Fokus i klawiatura | Bez zmian w duchu: Tab = nagłówek → linki menu → kontrolki bieżącej podstrony. Aktywacja linku (mysz, Enter, Spacja) przełącza podstronę i daje fokus kontenerowi podstrony (fokusowalny, nie tab stop), więc następny Tab trafia w jej pierwszą kontrolkę; pierścień fokusu przy klawiaturze jak dziś. Jeden `page_focus` zamiast tablicy `section_focus`. Bez strzałek w menu. | Minimalna zmiana zachowania klawiatury i sterownika. |
| D7 | Operacja trwająca na innej podstronie | Link menu sekcji, której operacja trwa (`OperationSection` modelu ustawień), pokazuje mały spinner po prawej; aria-label linku dostaje dopisek „trwa operacja” (nowy klucz `settings.page.busy` w 11 lokalizacjach). Blokada akcji (`is_locked`) działa jak dziś na każdej podstronie. | Dziś status operacji widać po przewinięciu; po podziale użytkownik na innej podstronie nie widziałby, że skan trwa. |
| D8 | Stan widoku przy przełączaniu | Otwarta lista języków zamyka się przy zmianie podstrony; rozwinięta lista rootów, rozwinięte teksty prawne, adres linku, formularz resolvera zostają w polach widoku (przeżywają przełączanie, nie zamknięcie strony, jak dziś). Dialogi są rysowane niezależnie od podstrony. | Element, którego nie ma w drzewie, nie może trzymać otwartej warstwy. |
| D9 | ADR | Nowy **ADR 0075**: ustawienia jako podstrony zamiast jednej strony z nawigacją przewijającą; odrzucone: zapis podstrony w preferencjach, pamięć offsetu per podstrona, zachowanie animowanego scrolla. Wpisy w tabeli różnic względem Tauri. | Świadomie zmienia przeniesione z Tauri zachowanie (`SettingsNavigation.tsx`) i usuwa udokumentowany mechanizm. |

## Zakres

### Klient (`media_tagger_client`, bez GUI)

- `settings/navigation.rs`: zostaje `SettingsSection` (`ALL`, `id`, `label_key`, `icon`, `index`, `from_id`) i stała położenia treści pod nagłówkiem; usunięte `active_section`, `NavigationMark`, `ScrollMetrics`, `scroll_target`, `ACTIVE_LINE` z testami. Opis modułu przepisany (podstrony, nie przewijanie).
- Mapowanie `OperationSection` → `SettingsSection` (D7) z testem jednostkowym: która podstrona ma trwającą operację.
- `runtime.rs`: `settings_page` (D2): `OpenSettings` zachowuje ostatnią, „Add first folder” ustawia Skan, nowe `RuntimeInput::SettingsPage(SettingsSection)` (albo komenda ustawień) przełącza; getter dla widoku.
- `settings/scroll.rs` usunięty (D3), jeśli nic poza stroną ustawień go nie używa (sprawdzić `findReferences`).
- `scenario.rs`: pole `section` oznacza podstronę, którą scenariusz otwiera; ustawiana od razu w runtime, bez symulowanego kliknięcia.
- `probe.rs`: fakt `settings.section` = pokazana podstrona (te same wartości id); cel `settings-nav:<id>` bez zmian.
- Lokalizacje: `settings.page.busy` w 11 plikach (`bun run locale:check`).
- Testy: `runtime/tests.rs` i `tests/client/app_runtime.rs` (pamięć podstrony, first folder → Skan, scenariusz), mapowanie operacji.

### Adapter (`media_tagger_gpui`)

- `views/settings.rs`:
  - `render` buduje tylko sekcję bieżącej podstrony (match po `SettingsSection`); kontener przewijany ma jedno dziecko + overlay scrollbar.
  - `nav`: zaznaczenie = bieżąca podstrona; spinner przy podstronie z operacją (D7); `on_click` → `select_page` (runtime + zerowanie offsetu + fokus na `page_focus`, zamknięcie listy języków).
  - Usunięte: `mark`, `active_section`, `metrics`, `navigate`, `drive_scroll`, `scroll_animation`, `highlight_scroll_pending`, `scripted_page_laid_out`, obserwator granic okna dla menu.
  - Opis modułu (układ, fokus, „Scrolling by code”) przepisany.
- `runtime.rs`: `scripted_settings_section` / `take_…` / `scripted_section_clicked` uproszczone: scenariusz ustawia podstronę, a to, co ma się dziać po „kliknięciu” (Start duplikatów), rusza po pierwszej klatce podstrony.
- `control/facts.rs`: `section` z bieżącej podstrony.
- Testy okna (`tests/views/settings_window.rs`, `settings_ported.rs`, `settings_render.rs`, `settings_data_window.rs`, `settings_data_ported.rs`, `support.rs`):
  - usunąć/zastąpić: `a_navigation_click_scrolls_to_its_section_and_marks_it`, `…brings_its_section_to_the_scroll_margin`, `…the_page_ends_before_marks_the_last_section`, `…is_at_its_section_in_the_frame_of_the_click`, `the_navigation_marks_the_section_past_the_line_below_the_header`, `about_is_last_and_the_mark_follows_the_scroll_position` i siedem testów przewijania „first folder”;
  - nowe: klik rysuje tylko swoją podstronę (selektory pozostałych sekcji nieobecne); zaznaczenie = podstrona; zmiana podstrony zeruje przewinięcie; ponowne otwarcie wraca do ostatniej; „Add first folder” → Skan z podświetleniem u góry; spinner w menu przy operacji na innej podstronie i powrót do jej statusu; Tab nagłówek → menu → kontrolki bieżącej podstrony; aktywacja linku daje fokus podstronie; lista języków zamyka się przy przełączeniu; overlay scrollbar na podstronie, która się przewija;
  - testy, które dziś zakładają wszystkie sekcje naraz (np. `the_page_shows_every_section…`, `a_running_operation_disables_the_sections_actions`, render w obu motywach), przełączają podstronę przed sprawdzeniem.
- `tests/process/scenario_window.rs` (jeśli sprawdza przewinięcie scenariuszy ustawień).

### Sterownik E2E i skille

- `e2e/gpui/specs/settings-ops.js`, `appearance.js` i reszta `specs/`: przed użyciem przycisku sekcji klik w `@settings-nav:<id>` (cel z niewyrysowanej podstrony jest odrzucany przez `locate`). Krok smoke z kółkiem nad stroną ustawień przeniesiony na podstronę, która się przewija przy 1440×900 (do ustalenia przy realizacji, np. O programie z rozwiniętą licencją).
- `e2e/gpui/scenarios/settings-*.js` i `scenarios.json`: opisy „sekcja” → „podstrona”; testy zgodności scenariuszy.
- `.claude/skills/verify-mediatagger/SKILL.md`: przepisy ustawień.

### Dokumentacja

- ADR 0075 + indeks `docs/adr/README.md`.
- `docs/subsystems/settings-operations.md`: „The settings page” (Navigation, Scrolls made by code), lista testów i scenariuszy.
- `docs/frontend/gpui-architecture.md`: wiersz o animowanym scrollu (traps), przykład `NavigationMark` w pułapce obserwatora granic (pułapka zostaje, przykład znika lub inny), wiersze tabeli różnic „Settings: Tab…” i „Settings: a navigation link scrolls…”.
- `docs/development/testing.md`: tabela „State probe” (`settings.section`), opis scenariuszy.
- `CLAUDE.md` (Layout): `settings/ (… scroll …)` po usunięciu modułu.

## Etapy

Każdy etap: `bun run rust:fmt`, `bun run rust:clippy`, testy dotkniętych crate'ów, przegląd staged diff pod kątem prywatnych treści, `bun run privacy:check`, commit.

1. **E1 Klient**: `settings_page` w runtime, wejście przełączające, mapowanie operacji → podstrona, klucz `settings.page.busy`, testy klienta. Stare API nawigacji jeszcze zostaje (adapter się kompiluje). `bun run test:client`, `bun run locale:check`.
2. **E2 Adapter + sprzątanie**: widok rysuje bieżącą podstronę, menu, fokus, spinner, scenariusze w `runtime.rs`, fakt sondy; usunięcie `NavigationMark`/`active_section`/`scroll.rs`/`drive_scroll`; testy okna; ADR 0075 i dokumentacja. `bun run test:client && bun run test:gpui`.
3. **E3 E2E**: specyfikacje, scenariusze, przepisy `verify-mediatagger`, testing.md; `bun run test:e2e-tools`, potem `bun run test:e2e:gpui` (jedna sesja naraz, sprawdzić lock) i sesja `/verify-mediatagger` ze zrzutami każdej podstrony w obu motywach.
4. **E4 Bramka**: `bun run test:all`.

## Ryzyka

- Testy okna ustawień mają ponad 100 odwołań do nawigacji i sekcji: największa część pracy to ich przepisanie, nie kod widoku.
- `hooks::target` i `locate` odrzucają cele niewyrysowane: każdy krok E2E, który dziś klika przycisk innej sekcji bez nawigacji, zawiedzie; E3 musi przejść pełny `test:e2e:gpui`.
- Spinner w menu (D7) rysowany co klatkę tylko, gdy operacja trwa (jak loadery sekcji), żeby nie wymuszać klatek bez potrzeby.
