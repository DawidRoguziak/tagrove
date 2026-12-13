# Wdrożenie Design System v3.1 (Precision Studio) w aplikacji GPUI

Plan wieloetapowy dla gałęzi `feature/design-v3` (od commitu `705746d`). Stan: **zrealizowany** (etapy 1a–8 ukończone; specyfikacja promowana z `docs/design-v3/` do [`docs/design/`](../../design/README.md) w Etapie 8).

> **Zasada nadrzędna:** Zero git worktree. Wszystkie etapy realizujemy bezpośrednio na gałęzi `feature/design-v3`.

Plan został przygotowany na podstawie pełnego rozpoznania aktualnego kodu (`media_tagger_client`, `media_tagger_gpui`, `xtask`, `scripts/`, `packaging/`, `locales/`) i specyfikacji `docs/design-v3/`, tak aby każda kolejna sesja mogła realizować wskazany etap bez ponownego audytu.

---

## 1. Cel i zakres

Przeniesienie całej aplikacji GPUI Tagrove z **Design v2** (Material-3 roles, `Plus Jakarta Sans` + `Sora`, pływająca wyspa nagłówka, 3 karty ustawień, 2-kolumnowy modal `1088px` Tag Editor, natywne tooltipy `500ms`) na **Design System v3.1 — Precision Studio**:

1. **System wizualny i tokeny:** 8 neutralnych, zweryfikowanych pod kątem WCAG AA/AAA motywów (`4 palety × Light/Dark`) z jednego kanonicznego pliku `tokens.yaml`, precyzyjna drabina promieni (`4 / 6 / 8 / 12 / 9999 px`), fonty **`Inter` + `JetBrains Mono`** (7 plików `.ttf`, bez `Sora`) oraz **`MotionPreference`** (`System | Reduce | Full`).
2. **Prymitywy UI i ruch:** ujednolicone przyciski (`6px`, warianty `DangerSubtle` i `DangerSolid`, typowane rozmiary), płynne przełączniki (`Switch` `110ms`, `SegmentedControl` `110ms`), wypełniony `Slider`, ujednolicone `TagChip` (`20/24/27/32px`), współdzielony `Disclosure` (`150ms`/`110ms` + `Busy::UiTransition`), scentralizowane priorytety warstw `deferred` oraz **Uniwersalna Architektura Tooltipów** (3 poziomy, warmup `450ms → 100ms`, `200ms` `focus-visible`).
3. **Ekrany:**
   - **Galeria:** pełnoszerokościowy 2-rzędowy pasek dokowany (`44px + 36px = 80px`, brak `GridGeometry::cover`), oddzielony `Settings` od `─ □ ×`, kafelki `1:1` (`8px` promień, `8px` odstęp, płyty grup `+4px`, ciche akcje hover + czas wideo), pasek składni w popoverze wyszukiwania, modal `Tag list` (`500px`), kompaktowy `Bulk Dock` (`0-sel` pigułka → `640px`).
   - **Lightbox:** ciemnia `stage-*`, czysta scena bez bocznych strzałek, skonsolidowany dolny Action Rail (`[ ♥ ⊞ ] | [ ‹ 3 / 30 › ] | [ ⛶ 🗑 ]`) z zachowaniem ADR 0069, usunięcie duplikatu Fullscreen w wideo, **zakotwiczony popover usuwania `280px`** nad `🗑` (z wpisywaniem `"Yes"`, bez blokowania sidebara), sidebar `328px` ze zwijaną sekcją Media Group i współdzielonym `Information`.
   - **Ustawienia i Tag Editor:** pełnowysokościowy Split-Pane (`232px` lewa szyna w 3 grupach + `740px` kanwa), 2-kolumnowa siatka 11 języków, przełącznik ruchu w Appearance, zasada maks. 1 Primary CTA na stronę, radykalnie uproszczony jednokolumnowy **Tag Editor `460px`** (jeden żywy chip w nagłówku, Basic + zwijane `Advanced`, zero paneli podglądu Light/Dark i 3-chipowego paska ikon).

### Poza zakresem

- **`media_tagger_core`, schemat SQLite i port `Backend`:** brak zmian (wszystkie potrzebne pola, w tym `AssetSummary::{is_favorite, duration_ms}`, kolejka `LibraryModel::SetFavorite` i `LightboxModel::selected_index()`, już istnieją).
- **Nowe zależności w `src-gpui/Cargo.lock`:** brak nowych crate'ów (`Cargo.lock` nie zmienia się; zawsze `--locked`).
- **Strażniki profili, app-data, prywatności i sandboksa mutantów:** nienaruszone (`build.rs`, `identity.rs`, `profile.rs`, `xtask/src/{release,build_e2e,display,session_files,gpui_control,mutants}`).
- **Nowe logo palet:** istniejące 4 pliki `docs/design/logo-{indigo,primer,obsidian,teal-coral}.svg` zostają bez zmian.

---

## 2. Źródła specyfikacji v3.1

> *Uwaga (Etap 8):* Katalog stagingowy `docs/design-v3/` został promowany do kanonicznego `docs/design/` (a relikty v2 `docs/design/mockups/` oraz pusty `docs/design-v3/` zostały usunięte). Poniższe linki wskazują aktualne położenie w `docs/design/`.

| Dokument | Zakres |
| --- | --- |
| [`docs/design/README.md`](../../design/README.md) | Filozofia Precision Studio i tabela różnic v2 → v3.1 |
| [`docs/design/tokens.yaml`](../../design/tokens.yaml) | Kanoniczne tokeny: 8 motywów (`#RRGGBBAA`), cienie `sm/md/lg`, typografia, spacing, metryki, promienie, warstwy, ruch |
| [`docs/design/components.md`](../../design/components.md) | Specyfikacje komponentów: przyciski, pola, `TagChip`, `Disclosure`, `ColorPicker`, `Segmented`, `Switch`, `Slider`, karty, popovery, modale, toasty |
| [`docs/design/tooltips.md`](../../design/tooltips.md) | Uniwersalna architektura tooltipów (3 tiery, automat warmup, reguły pisania, pełna macierz pokrycia, kontrakt GPUI) |
| [`docs/design/layouts.md`](../../design/layouts.md) | Architektura ekranów: Galeria, Bulk Dock, Tag List, Lightbox, Settings Split-Pane (8 zakładek), Tag Editor `460px`, breakpointy |
| [`docs/design/motion.md`](../../design/motion.md) | Budżet ruchu, czasy, opóźnienia, krzywe, choreografia per komponent, kontrakt `reduce_motion` i `Busy::UiTransition` |
| [`docs/design/gpui-handoff.md`](../../design/gpui-handoff.md) | Mapowanie ról kolorów, kontrakt fontów, opcje tooltipów, pułapki przypiętego GPUI |
| [`docs/design/prototypes/`](../../design/prototypes/index.html) | Interaktywne prototypy HTML (`index`, `gallery`, `lightbox`, `settings`) jako wizualny wzorzec referencyjny |

---

## 3. Stan obecny (z rozpoznania kodu na `705746d`)

| Obszar | Aktualne pliki i fakty w kodzie | Kluczowe luki względem v3.1 |
| --- | --- | --- |
| **Tokeny i role kolorów** | `media_tagger_client/src/theme.rs` + `theme/tokens.rs` + `theme/design_yaml_tests.rs`. 40 ról M3 (`surface_container_*`, `primary`, `error`), `RADII` (`6/12/16/24/9999`), 11 slotów `Shadows`, `MOTION` (`120/220/150ms`), brak `Rgba::rgba(u32)` (`#RRGGBBAA`). Parser YAML czyta bloki Markdown z 4 plików `docs/design/design-system-*.md`. ~30 plików z odwołaniami `roles.*`. | Przejście na role Precision Studio, `#RRGGBBAA`, cienie `sm/md/lg`, `RADII` (`4/6/8/12/9999`), pełną tabelę `MOTION`, `TYPOGRAPHY` bez `display`, parser `tokens.yaml` i testy kontrastu AA/AAA. **Uwaga:** `xtask/src/mutants/{mod.rs:104,sandbox.rs:411}` wiąże `docs/design` (nie `docs/design-v3`) do sandboksa `bwrap`! |
| **Preferencje i ruch** | `media_tagger_client/src/prefs.rs` (`theme`, `palette`, `language`), `prefs/file_store.rs` (`ui-preferences.json`), `runtime.rs`. `cx.reduce_motion()` sprawdzane tylko w `ui/modal.rs:88,138` i `views/lightbox.rs:947,1581`. | Brak `MotionPreference` w `prefs`/`runtime`/UI. `SegmentedControl`, `ProgressBar`, `Switch`, `Disclosure`, `TooltipHost` nie respektują jeszcze jednego `effective_reduce_motion(cx)`. |
| **Fonty i pakiety** | `assets/fonts/`: 9 `.ttf` (`PlusJakartaSans`, `Sora`, `JetBrainsMono` + 6 statycznych instancji), 3 OFL, `instances.json`. `scripts/gpui-font-instances.py`, `scripts/test_gpui_font_instances.py`, `ui/fonts.rs`, `tests/process/fonts.rs`, `tests/views/shell_window.rs:524`, `ui/assets.rs:312`, `packaging/linux/{notices.py,SOURCE-NOTICE.txt}`, `packaging/tests/test_packaging.py:373`. | Powrót do `Inter` + `JetBrains Mono` (7 `.ttf`, 5 instancji, 2 OFL). **`Inter.ttf` i `Inter-OFL.txt` są w historii gita w `b887cfc~1`** (tuż przed ADR 0071). |
| **Ikony i logo** | `media_tagger_client/src/icons.rs`: 36 ikon (`IconName::ALL`), 7 glifów wideo w `assets/video/`. Strażniki: `icons.rs:237` i `ui/assets.rs:215–285` (`SOLID_ICONS` 22 + `DESIGN_V2_ICONS` 14). Logo: `ui/logo.rs:82` wymaga identyczności bajtowej `assets/logo/*.svg` z `docs/design/logo-*.svg`. | `views/search.rs:1002` używa `IconName::Reset` zamiast istniejącego `IconName::Close`. Brak osobnych glifów `reset-zoom`, `sparkles` (UUID — dziś `Reset` w `lightbox/sidebar.rs:258` i `bulk_dock.rs:1362`), `chevron-left`, `chevron-right`, `check`. |
| **Prymitywy UI** | `controls/{button,segmented,switch,slider,tag_chip,dialog,alert,progress,scrollbar,color_picker}.rs` i `ui/*.rs`. Przyciski domyślnie `RADII.full` bez typowanego `ButtonSize` i stanu `.active()`; `SegmentedControl` `220ms` bez `reduce_motion`; `Switch` przeskakuje (`justify_end`); `TagChip` (`18/24/26/36px`, mieszane pill/box); `Modal` `RADII.xl (24px)`, tylko opacity fade; `ColorPicker` SV `128px`; brak `Disclosure` (tylko prywatny `disclosure_marker` w `views/settings.rs:875`). | Przebudowa wszystkich kontrolek na metryki i animacje v3.1 + nowy współdzielony `Disclosure` + scentralizowane priorytety `deferred` w `ui/layers.rs` (dziś rozrzucone `0..3`). |
| **Tooltipy** | `controls/tooltip.rs` (`TOOLTIP_SHOW_DELAY = 500ms`, `TOOLTIP_SITES` 29 pozycji), `ui/tooltip.rs` (natywne `.tooltip()`, `TitleKeeper`, `TooltipPresses`, `intercept_keystrokes`, strażnik `the_views_with_tooltips_are_the_ones_the_inventory_names` w `L469`), `tests/views/tooltips.rs` (27 testów). | 3-poziomowy `TooltipContent` (etykieta + wskazówka + `.kbd`), automat `TooltipWarmup` (`450/100/600/200ms`), `TooltipHost` kotwiczony do `Bounds<Pixels>` z flip/clamp i aktualizacją inwentarza tooltipów. |
| **Chrom, Galeria i Search** | `shell.rs` (`island::*`, `ESTIMATED_HEIGHT = 91`), `views/gallery.rs` (pływająca wyspa nad viewportem + `drag_strip` + pomiar wysokości canvasem), `views/chrome.rs` (Settings w jednej pigułce z `─ □ ×`). **`GridGeometry::cover`** sprzężone z 8 miejscami (`virtual_grid.rs`, `gallery.rs`, `selection.rs`, `position.rs`, `gallery_grid.rs`, `gallery_selection.rs`, `gallery_position.rs`). Kafelki `16px` promień, `16px` gap, brak akcji hover i wskaźnika ulubionych; `NoResults` bez CTA. | Dokowany pasek `44+36=80px` w przepływie flex (usunięcie `cover` i `island::*`), zachowanie `WindowShape::ROUNDED` + `client_inset`, rozdzielenie `Settings \| ─ □ ×`, kafelki `1:1` (`8px` promień, `8px` gap, `+4px` płyta grup, hover checkbox/serce + czas wideo z `AssetSummary`), pasek składni w popoverze wyszukiwania, Clear = `Close`, CTA `Clear filters` w `NoResults`. |
| **Bulk Dock i Tag List** | `bulk/layout.rs`, `views/bulk_dock.rs` (`100px` pigułka → `760px` dok, przerośnięte przyciski `50px`, brak animacji rozwinięcia), `views/bulk_dock/board.rs` (`ModalSize::XLarge`). `views/tag_list.rs` (`ModalSize::Medium` `520px`). | Pigułka `0-sel` (`36px`) płynnie rozwijana (`150ms`) w `640px` dok, normalizacja przycisków do `30–32px`, `Sparkles` dla UUID, `Tag List` `500px` z chipami `27px`. |
| **Lightbox** | `lightbox/{layout,presentation,session,delete_confirm,video/controls}.rs`, `views/lightbox{,/stage,/sidebar,/video}.rs`. Brak przycisków `<`/`>` w UI (tylko klawiatura); `LightboxModel::selected_index()` już istnieje. W wideo są **dwa przyciski Fullscreen** jednocześnie (`stage.rs:696` i `video.rs:1084`). `DeleteConfirm` jest kartą na dole sidebara i **wymusza otwarcie sidebara** (`locks_sidebar()`). Sidebar `360px`, Media Group zawsze rozwinięte. | Ciemnia `stage-*`, konsolidacja `[ ‹ 3 / 30 › ]` (z tooltipem metadanych) na dolnym Action Rail (ADR 0069 zachowany), brak Fullscreen na railu w trybie wideo, zakotwiczony `280px` Delete Popover nad `🗑` (usunięcie `locks_sidebar()`), sidebar `328px` z `Disclosure` dla Media Group i Information. |
| **Ustawienia i Tag Editor** | `views/settings.rs` (3 pływające karty: nagłówek `84px`, szyna `240px`, kanwa `840px`), `settings/navigation.rs` (kolejność `Scan, Appearance, Language, ImportExport, Duplicates, Tags, Danger, About`). `Scan` `Remove` ma `ButtonVariant::Danger`. `Language` to combobox (`@language-field`). `Tags` ma 3 Primary CTA jednocześnie. `Tag Editor` (`views/settings/tags.rs:2646`) to `ModalSize::Large` (`1088px`) 2 kolumny z kartami Light/Dark i 3-rozmiarowym paskiem ikon. | Split-Pane `232px` (3 grupy: General/Library/System) + `740px` kanwa, `DangerSubtle` `Remove`, przełącznik `Motion` w Appearance, 2-kolumnowa siatka 11 języków, 1 Primary CTA w `Tags`, **Tag Editor `460px`** (1 żywy chip w nagłówku, Basic + zwijane `Advanced`, popover `Delete tag`, zero paneli Light/Dark i 3-chipowego paska). |
| **Probe, E2E i Locale** | `probe.rs`: 13 wariantów `Busy` (jest `ModalFade` i `Animation` [dekoder GIF/WebP/APNG]; brak `UiTransition`). 11 speców E2E w `src-gpui/xtask/src/e2e/specs/`. 11 plików locale (`583` klucze każdy, pilnowane przez `cargo xtask locale:check`). | Nowy `Busy::UiTransition`, aktualizacja kluczy w 11 językach, aktualizacja celów/kroków w `appearance.rs`, `library_edits.rs`, `tags_v2.rs`, testach okien i `verify-mediatagger/SKILL.md`. |

---

## 4. Decyzje architektoniczne (D1–D13)

Oznaczenia: *(Rekomendacja)* — przyjęta w planie; można ją zmienić przed rozpoczęciem etapu, którego dotyczy.

1. **D1. Promocja `tokens.yaml` do `docs/design/tokens.yaml` już w Etapie 1a.** *(Rekomendacja)*
   - `design_yaml_tests.rs` czyta `docs/design/tokens.yaml` przez `include_str!`, a 4 pliki v2 `docs/design/design-system-*.md` znikają w tym samym commicie (żadnego dryfu między dwoma kanonicznymi zestawami tokenów).
   - Dzięki temu `REPO_INPUTS = ["docs/design"]` w sandboksie mutantów (`src-gpui/xtask/src/mutants/mod.rs:104`) i `ui/logo.rs` (`docs/design/logo-*.svg`) działają bez dotykania `bwrap_args` ani `GOLDEN_RUN`.
   - Pozostałe pliki `docs/design-v3/` (`README`, `components`, `tooltips`, `layouts`, `motion`, `gpui-handoff`, `prototypes/`) promujemy do `docs/design/` (i usuwamy v2 `mockups/` oraz katalog `docs/design-v3/`) w Etapie 8.
2. **D2. Jedno cięcie `ColorRoles` w Etapie 1a, bez warstwy zgodności M3.** *(Rekomendacja)*
   - W całym workspace'ie jest ok. 30 plików czytających `tokens.roles.*`. W Etapie 1a zamieniamy pola `ColorRoles` na role v3.1 i aktualizujemy wszystkie wywołania w jednym czystym przejściu (według tabeli mapowania z `docs/design-v3/gpui-handoff.md §2`), żeby w kodzie nigdy nie istniały dwa równoległe słowniki kolorów.
3. **D3. Przywrócenie `Inter` z historii gita (`b887cfc~1`).** *(Rekomendacja)*
   - `Inter.ttf` i `Inter-OFL.txt` bierzemy z `git show b887cfc~1:...`, a statyczne instancje `Inter-{500,600,700}.ttf` i `JetBrainsMono-{500,600}.ttf` generujemy przez `cargo xtask gpui:fonts` (zweryfikować oś `opsz`, którą `gpui-font-instances.py:119` przypina do wartości domyślnej 14). `fonts::DISPLAY` usuwamy (wszystkie nagłówki używają `fonts::SANS`).
4. **D4. `MotionPreference { System, Reduce, Full }` w `ui-preferences.json` (klucz `"motion"`).** *(Rekomendacja)*
   - Domyślnie `System`; brak lub nieznana wartość w pliku oznacza `System` (addytywne, zero migracji).
   - Adapter udostępnia globalny `ui::motion::effective_reduce_motion(cx)` (łączący preferencję z `cx.reduce_motion()`), używany przez każdy animowany komponent (`Modal`, `SegmentedControl`, `Switch`, `Disclosure`, `ProgressBar`, `Lightbox`, `TooltipHost`). Przy aktywnej redukcji ruchu wszystkie czasy nie-spinnerowe spadają do `0ms`.
5. **D5. Dwa nowe ADR-y (0085 i 0086) zgodnie z kryteriami `docs/adr/README.md`.** *(Wymóg)*
   - **ADR 0085** (Etap 1a): *Design System v3.1: Precision Studio colour roles, Inter typography and MotionPreference* — zastępuje [ADR 0071](../../adr/0071-design-v2-visual-system.md); aktualizuje linię statusu ADR 0071 i ADR 0047.
   - **ADR 0086** (Etap 3, uzupełniony w Etapie 4–5): *Edge-to-edge docked two-tier gallery header, full-height settings split-pane, and anchored lightbox delete popover* — zastępuje część „floating header” i `GridGeometry::cover` z [ADR 0070](../../adr/0070-gpui-floating-header-and-rounded-window.md) (zachowując `WindowShape::ROUNDED` i `client_inset`) oraz odnotowuje zmiany układu względem ADR 0075/0080.
6. **D6. Tooltipy: Opcja A (`TooltipHost` w `ui::layers`) jako cel Etapu 2b.** *(Rekomendacja)*
   - Czysty model `TooltipContent` + automat `TooltipWarmup` (`450ms → 100ms`, `600ms` cooldown, `200ms` `focus-visible`) w `media_tagger_client::controls::tooltip`.
   - Jedna nakładka `TooltipHost` bez hitboxa na warstwie `layers::priority::TOOLTIP`, kotwiczona do `Bounds<Pixels>` (auto-flip/clamp `8px`), zachowująca `TitleKeeper`, `TooltipPresses`, `intercept_keystrokes`, `owns_pointer(true)` i haki ADR 0053 (`TOOLTIP_SELECTOR`, `tooltip_may_show`, `tooltip_drawn`, `tooltip_cancelled`).
   - *Plan awaryjny:* jeśli w przypiętym GPUI przechwytywanie `Bounds<Pixels>` w `prepaint` okaże się zbyt kruche dla zagnieżdżonych scrollerów, Etap 2b może przejściowo zastosować Opcję B (rozbudowa widoku `ui/tooltip.rs::Tooltip` o 3 tiery i `450ms`), bez zmiany API widoków, i dopiąć kotwiczenie w osobnym kroku.
7. **D7. Scentralizowane priorytety `deferred().with_priority(...)` w `ui::layers::priority`.** *(Rekomendacja)*
   - Zamiast rozrzuconych literałów `0/1/2/3`, jedna tabela stałych mapowana z `tokens.yaml` (`layers`): `SCROLLBAR = 0`, `FLOATING_DOCK = 1`, `POPOVER = 2`, `LIGHTBOX = 3`, `LIGHTBOX_POPOVER = 4`, `MODAL = 5`, `MODAL_POPOVER = 6`, `TOAST = 7`, `TOOLTIP = 8`. Gwarantuje poprawną kolejność np. Delete Popover nad Lightboxem i Tooltip nad Modalem.
8. **D8. Nowy wariant `Busy::UiTransition` (`"ui-transition"`) w `probe.rs`.** *(Wymóg)*
   - Wołany przez `hooks::busy_for(Busy::UiTransition, duration)` wyłącznie przy strukturalnych przejściach UI (Disclosure, Popover, Bulk Dock, Lightbox Inspector, zmiana strony Settings).
   - `Busy::ModalFade` zostaje dla `ModalState`.
   - **`Busy::Animation` nigdy nie jest używane dla przejść UI** (należy wyłącznie do dekodowania GIF/WebP/APNG).
   - Hover (`80ms`), press (`60ms`), auto-fade bezczynności Lightboxa (`180ms`) i tooltipy **nie** wołają `busy_for` (tooltipy używają `Busy::TooltipDelay`).
9. **D9. Brak zewnętrznych paczek ikon — nowe SVG rysowane w stylu projektu.** *(Rekomendacja, zgodna z ADR 0071)*
   - Nowe ikony (`viewBox="0 0 24 24"`, `stroke-width="1.8"`, okrągłe końce): `reset-zoom.svg`, `sparkles.svg`, `chevron-left.svg`, `chevron-right.svg`, `check.svg`.
   - `views/search.rs:1002` przełącza Clear z `IconName::Reset` na istniejące `IconName::Close`.
   - Lista w `ui/assets.rs` dostaje `DESIGN_V3_ICONS` (strażnik liczby ikon w `icons.rs` i `ui/assets.rs` zaktualizowany w tym samym commicie).
10. **D10. Zachowanie zaokrąglonego okna `WindowShape::ROUNDED` bez pływającej wyspy.** *(Rekomendacja)*
    - Mimo usunięcia pływającej wyspy nagłówka (ADR 0070), bezramkowe okno na kompozytorze Linuksa zachowuje `WindowShape::ROUNDED` (`12px` promień + `10px` `client_inset`).
    - Ponieważ `overflow_hidden` w GPUI obcina do prostokąta, górny pasek Galerii (`Row 1`) oraz górne rogi Split-Pane Ustawień (`bg-sidebar` po lewej i `bg-canvas` po prawej) dostają jawne `rounded_tl`/`rounded_tr(px(shape.radius))` przy aktywnym zaokrągleniu.
11. **D11. Szybkie akcje hover na kafelkach galerii bez zmian w rdzeniu.** *(Rekomendacja)*
    - Kafelek galerii rysuje znacznik ulubionych (`AssetSummary::is_favorite`) oraz czas trwania na odznace `VIDEO` (`AssetSummary::duration_ms`).
    - Na hover (`80ms`, zero skali/przesunięcia) pojawiają się: lewy górny checkbox (poza trybem selekcji włącza tryb selekcji i zaznacza kafelek; w trybie selekcji przełącza zaznaczenie) oraz prawy górny przycisk ulubionych (wysyła `RuntimeInput::ToggleAssetFavorite(id)` → `LibraryModel::SetFavorite`, z `stop_propagation()`, bez otwierania Lightboxa). Kliknięcie reszty kafelka poza trybem selekcji nadal natychmiast otwiera Lightbox.
12. **D12. Lightbox: brak duplikatu Fullscreen w wideo, zachowanie ADR 0069 i zakotwiczony Delete Popover.** *(Rekomendacja)*
    - W trybie wideo przycisk Fullscreen na dolnym Action Rail jest ukryty; jedyny przycisk Fullscreen zostaje na zintegrowanym pasku wideo (`VIDEO_FULLSCREEN_ID`, cel E2E `@button:lightbox.fullscreen`/`.exitFullscreen` bez zmian).
    - Pasek wideo (`88px`) leży u dołu ramki wideo **nad** dolnym Action Rail (scena rezerwuje `72px` dolnego odstępu, żeby nie było nakładania; pasek wideo nigdy nie znika przy bezczynności).
    - Kliknięcie `<` lub `>` w dolnym Action Rail nie przejmuje fokusu — fokus zostaje na `dialog_focus` (ADR 0069), więc klawisze `←`/`→` działają nieprzerwanie.
    - `DeleteConfirm` przenosi się do zakotwiczonego popovera `280px` nad `🗑`, `DeleteConfirm::locks_sidebar()` zostaje usunięte, a otwarcie popovera rejestruje warstwę w `ui::layers` i fokusuje pole `"Yes"` jedną klatkę później.
13. **D13. Jedna główna akcja Primary CTA na ekran/modal i nowa kolejność sekcji Ustawień.** *(Rekomendacja)*
    - Kolejność w szynie `232px` Ustawień (3 grupy): **General** (`Scan`, `Appearance`, `Language`), **Library** (`Tags`, `Duplicates`, `ImportExport`), **System** (`Danger`, `About`).
    - W `Settings → Scan`: wierszowy `Remove` to `ButtonVariant::DangerSubtle` (czerwony dopiero na hover).
    - W `Settings → Tags`: `+ Add category` to `Secondary`, aktywny filtr kategorii to `Ghost Active` (`accent-subtle` + `accent-border` + `accent-text`), jedyny `Primary` to `+ New tag`.

---

## 5. Rozbieżności znalezione przy rozpoznaniu (nie przeoczyć)

1. **Położenie paska wideo względem Action Rail w Lightboxie:** `docs/design-v3/gpui-handoff.md:89` pisze *„positioned cleanly below the action rail”*, natomiast `docs/design-v3/layouts.md:154` oraz prototyp `docs/design-v3/prototypes/lightbox.html:120–137` umieszczają nakładkę wideo u dołu ramki wideo **nad** dolnym Action Rail (z rezerwacją `72px` odstępu od dołu sceny). **Wiążące są `layouts.md` i `lightbox.html`** (poprawić to jedno zdanie w `gpui-handoff.md` w Etapie 8).
2. **Sandbox mutantów wiąże `docs/design`, nie `docs/design-v3`:** `src-gpui/xtask/src/mutants/mod.rs:104` (`REPO_INPUTS`) i `sandbox.rs:411` (`GOLDEN_RUN`). Rozwiązane przez **D1** (promocja `tokens.yaml` do `docs/design/tokens.yaml` już w Etapie 1a).
3. **Rozjazd selektorów E2E przy uproszczeniu Tag Editor, Language Grid i Media Group Disclosure:**
   - `specs/appearance.rs:50` klika combobox `@language-field` → w Etapie 5/7 przechodzi na siatkę 11 języków.
   - `specs/library_edits.rs` wpisuje w `@field:lightbox-group-key`/`order` bez rozwijania sekcji → po wprowadzeniu zwijanego Media Group (Etap 4) nieprzypisany element wymaga kliknięcia wyzwalacza Disclosure przed wpisem (albo spec rozwija Disclosure przed edycją).
   - `specs/tags_v2.rs` klika `@control:tag-color-slot-background` bezpośrednio po otwarciu edytora → po wprowadzeniu `Basic → Advanced` (Etap 6) spec musi najpierw kliknąć wyzwalacz `Advanced`.
   - `tests/views/tags_window.rs:657,1068,1264` pinuje stare selektory `EDITOR_PREVIEW_LIGHT_SELECTOR`, `EDITOR_PREVIEW_DARK_SELECTOR` i `icon_preview_selector("search"|"editor"|"list")` → do zastąpienia w Etapie 6.
4. **Silne sprzężenie `GridGeometry::cover` w testach galerii:** `tests/gallery/gallery_grid.rs`, `gallery_selection.rs`, `gallery_position.rs`, `views/shell_window.rs`, `views/shell_ported.rs` i `views/search_window.rs` mają zakodowane stałe v2 (`101px` cover, `y: 66..92`, `island::TOP`). Wszystkie aktualizujemy synchronicznie w Etapie 3.
5. **Strażnik inwentarza tooltipów (`ui/tooltip.rs:469`):** `the_views_with_tooltips_are_the_ones_the_inventory_names` skanuje `src/views/**/*.rs` pod kątem `.tooltip(` i `.text_tooltip(` i wymaga pełnej zgodności z `TOOLTIP_SITES ∪ NATIVE_TOOLTIP_VIEWS ∪ ADDED_TOOLTIP_VIEWS`. Każde przeniesienie przycisku z tooltipem (np. `Settings` do `views/chrome.rs` lub `views/shell.rs`) lub dodanie nowego tooltipa musi w tym samym commicie zaktualizować inwentarz.
6. **Strażnik scrollbarów (`ui/scrollbar.rs`):** test jednostkowy liczy scrollery i `OverlayScrollbar` w każdym pliku pod `views/`. Dodając przewijanie np. do tablicy `kit` (Etap 7) lub modala `Tag Editor` (Etap 6), zawsze parować z `OverlayScrollbar`/`ScrollArea`.

---

## 6. Harmonogram etapów

Każdy etap kończy się:
1. Zielonymi bramkami etapu (`cargo xtask rust:fmt`, `cargo xtask rust:clippy`, testy dotkniętych warstw, `locale:check` gdy zmieniano teksty).
2. Przeglądem kodu (`/code-review` lub `/review-changes`) i zamknięciem znalezisk przed commitem.
3. Przeglądem `git diff --cached` pod kątem danych prywatnych + `cargo xtask privacy:check`, commitem na gałęzi `feature/design-v3` i dopisaniem hasha do sekcji [Stan realizacji](#10-stan-realizacji).

| # | Etap | Zakres skrótowy | Zależności | Główne bramki |
| --- | --- | --- | --- | --- |
| **1a** | Tokeny v3.1, `MotionPreference`, `Busy::UiTransition`, ADR 0085 | `docs/design/tokens.yaml`, `ColorRoles`, `RADII`, `MOTION`, `TYPOGRAPHY`, `Shadows`, `design_yaml_tests`, `MotionPreference`, `Busy::UiTransition`, migracja `roles.*` | — | `test:client`, `test:gpui` |
| **1b** | Fonty `Inter` + `JetBrains Mono`, licencje i nowe ikony SVG | `Inter.ttf` z `b887cfc~1`, 5 statycznych instancji (`gpui:fonts`), `ui/fonts.rs`, `packaging/`, 5 nowych ikon SVG (`IconName`, `ui/assets.rs`) | 1a | `gpui:fonts:check`, `test:tools`, `test:packaging`, `test:gpui` |
| **2a** | Prymitywy UI, animacje kontrolek, Z-warstwy i `Disclosure` | `Button`, `Segmented`, `Switch`, `Slider`, `TagChip`, `TextInput`, `Modal`, `Alert`, `Badge`, `Progress`, `Scrollbar`, `ColorPicker`, nowy `Disclosure`, `layers::priority` | 1a, 1b | `test:client`, `test:gpui` (`controls`, `overlays`, `tag_chip_window`, `color_picker`, `scrollbars`) |
| **2b** | Uniwersalna Architektura Tooltipów | `TooltipContent`, `TooltipWarmup`, `TooltipHost` w `ui::layers`, 3 tiery, flip/clamp, `focus-visible`, aktualizacja strażnika `TOOLTIP_SITES`, teksty w 11 locale | 2a | `locale:check`, `test:client`, `test:gpui` (`tooltips`) |
| **3** | Chrom okna, Galeria `1:1`, Search, Tag List i Bulk Dock + ADR 0086 | Dokowany 2-rzędowy pasek `80px`, usunięcie `cover`/`island::*`, rozdzielenie `Settings \| ─ □ ×`, kafelki `1:1` + hover akcje, Search Clear `×` + pasek składni, `Tag List` `500px`, `Bulk Dock` `0-sel → 640px` | 2a, 2b | `locale:check`, `test:client`, `test:gpui` (`gallery`, `shell*`, `search*`) |
| **4** | Lightbox: Darkroom, Action Rail `[‹ 3/30 ›]`, Wideo, Delete Popover i `328px` Inspector | Tokeny `stage-*`, konsolidacja raila + ADR 0069, usunięcie duplikatu Fullscreen w wideo, zakotwiczony Delete Popover `280px`, sidebar `328px` + Media Group `Disclosure` | 2a, 2b | `locale:check`, `test:client`, `test:gpui` (`lightbox`) |
| **5** | Ustawienia Split-Pane (7 stron poza `Tags`) | Szyna `232px` (3 grupy) + kanwa `740px`, `Scan` (`DangerSubtle` Remove), `Appearance` (+ Motion), `Language` (siatka 2-kolumnowa 11 języków), `Duplicates`, `Import/Export`, `Danger`, `About` (`Disclosure`) | 2a, 2b, 3 | `locale:check`, `test:client`, `test:gpui` (`settings*`) |
| **6** | Strona `Tags` i uproszczony Tag Editor `460px` | 1 Primary CTA w `Tags`, Tag Editor `460px` (1 żywy chip w nagłówku, Basic + zwijane `Advanced`, 16 próbek Basic, `Ctrl+V` well, popover `Delete tag`, usunięcie paneli Light/Dark i 3-chipowego paska) | 2a, 2b, 5 | `locale:check`, `test:client`, `test:gpui` (`tags_window`, `settings_render`) |
| **7** | Tablica `kit`, specy E2E i inspekcja wizualna `gpui:control` | Rozszerzenie `views/kit.rs` (8 motywów + nowe prymitywy), aktualizacja `xtask/src/e2e/specs/*`, pełny przebieg `test:e2e:gpui` + przegląd zrzutów `gpui:control` | 3, 4, 5, 6 | `test:rust`, `test:tools`, `test:e2e:gpui`, zrzuty `gpui:control` |
| **8** | Promocja `docs/design/`, dokumentacja, skille i finalna bramka | Przeniesienie reszty `docs/design-v3/` do `docs/design/`, usunięcie v2 `mockups/` i `docs/design-v3/`, aktualizacja `docs/**`, `verify-mediatagger`, `CLAUDE.md`/`GEMINI.md`, finalny `quality` + `test:all` | 7 | `quality`, `test:rust`, `test:e2e:gpui`, `privacy:check`, `git diff --check` |

> **Równoległość:** Po zakończeniu **Etapu 2b**, etapy **3** (Galeria/Chrom) i **4** (Lightbox) są od siebie niezależne w kodzie widoków; **Etap 5** (Settings) korzysta z trybu przycisków okna wprowadzonego w **Etapie 3**; **Etap 6** (Tags + Tag Editor) buduje na ramie Split-Pane z **Etapu 5**.

---

## 7. Szczegółowa specyfikacja etapów

### Etap 1a: Tokeny v3.1, `MotionPreference`, `Busy::UiTransition` i ADR 0085

**Cel:** Ustanowić `docs/design/tokens.yaml` jedynym źródłem prawdy dla kolorów, cieni, promieni, typografii i ruchu, uruchomić preferencję ruchu oraz wyeliminować stare role M3.

**Zakres prac:**
1. **Promocja tokenów (D1):**
   - Skopiować `docs/design-v3/tokens.yaml` → `docs/design/tokens.yaml`; usunąć 4 stare pliki v2 `docs/design/design-system-{indigo,primer,obsidian,teal-coral}.md`.
2. **Klient — `media_tagger_client/src/theme.rs` i `theme/tokens.rs`:**
   - Dodać `Rgba::rgba(u32)` dla 8-cyfrowego `#RRGGBBAA` (obok `Rgba::hex(u32)`).
   - Zastąpić `ColorRoles` rolami v3.1 (wszystkie 8 motywów z `tokens.yaml`: `bg_{canvas,sidebar,input,surface,elevated,hover,active}`, `border_{subtle,default,strong}`, `text_{primary,secondary,muted}`, `accent{,_hover,_text,_subtle,_border}`, `on_accent`, `favorite{,_subtle,_border}`, `success{,_subtle}`, `warning{,_subtle}`, `danger{,_solid,_solid_hover,_subtle,_border}`, `on_danger`, `scrim`, `tooltip_{bg,border,text}`, `inset_shine`, `stage_{bg,control_bg,control_hover,control_border,control_text,video_scrim,video_text}`).
   - Zastąpić `Shadows` strukturą `{ sm, md, lg }` (każdy jako `&'static [Shadow]`, zgodny 1:1 z `tokens.yaml`); usunąć v2 `island_fill()`/`island_shadow()`/`favorite_ink()` (lub tymczasowo przepiąć w widokach do Etapu 3, gdy zniknie wyspa).
   - Zaktualizować `RADII` (`xs: 4, sm: 6, md: 8, lg: 12, full: 9999`), `MOTION` (`durations`, `delays`, `easings`, `distances`), `TYPOGRAPHY` (`page_title` 20/26 … `mono_sm` 11/15; rodzina `ui` = `Inter` przygotowana lub przełączona w Etapie 1b — uwaga: do Etapu 1b `ui/fonts.rs` wciąż rejestruje `Plus Jakarta Sans` i `Sora`, więc pole `families.ui` w `TYPOGRAPHY` zsynchronizować z `ui/fonts.rs` w Etapie 1b, żeby testy fontów pozostały zielone między 1a i 1b!).
   - Przepisać `theme/design_yaml_tests.rs` na parser `docs/design/tokens.yaml` (obsługa komentarzy `#`, `#RRGGBBAA`, list cieni `- { x: ..., color: ... }`, `radii`, `motion`, `spacing`, `layout`, `control-heights`, `tag-chip-heights`).
   - Rozszerzyć test kontrastu w `theme.rs:869` o reguły v3.1 (AAA `≥ 7.0:1` dla `text_primary` na `bg_canvas`/`bg_surface`; AA `≥ 4.5:1` dla `text_secondary`/`text_muted`, `on_accent` na `accent`/`accent_hover`, `on_danger` na `danger_solid`/`danger_solid_hover` oraz kompozytowanych pigułek `accent_text`/`favorite`/`danger` na `*-subtle` nad `bg_surface`).
3. **Mechaniczna migracja `roles.*` (D2):**
   - Przepiąć ~30 plików w `media_tagger_client` i `media_tagger_gpui` (w tym `ui/theme.rs::background` i `app_root`) ze starych nazw M3 na nowe pola `ColorRoles`. Nie zmieniać jeszcze układów ekranów (te wchodzą w Etapach 2–6).
4. **`MotionPreference` (D4) i `Busy::UiTransition` (D8):**
   - `media_tagger_client/src/prefs.rs`: `MotionPreference { #[default] System, Reduce, Full }`, serializacja klucza `"motion"` (`"system" | "reduce" | "full"`), testy wstecznej zgodności (brak klucza i nieznany string → `System`).
   - `media_tagger_client/src/runtime.rs`: pole w `RuntimeConfig` i `AppRuntime`, `RuntimeInput::SetMotionPreference`, zapis przez `RuntimeEffect::SavePrefs`.
   - `media_tagger_client/src/probe.rs`: wariant `Busy::UiTransition` (`"ui-transition"`) + opcjonalnie `motion` w `ModelFacts` (z testami JSON).
   - `media_tagger_gpui/src/ui/motion.rs` (lub w `ui/theme.rs`): global `ActiveMotion(MotionPreference)` aktualizowany w `Runtime::new` i `Runtime::publish` oraz funkcja `effective_reduce_motion(cx: &App) -> bool`. Przepiąć `ui/modal.rs:88,138` i `views/lightbox.rs:947,1581` z gołego `cx.reduce_motion()` na `effective_reduce_motion(cx)`.
5. **Dokumentacja:**
   - Utworzyć `docs/adr/0085-design-v3-precision-studio-tokens-inter-and-motion.md`, dodać wpis w `docs/adr/README.md`, dopisać `Superseded by 0085` w statusie `docs/adr/0071-design-v2-visual-system.md`.

**Wpływ na testy:** `theme.rs`, `theme/design_yaml_tests.rs`, `prefs.rs`, `probe.rs`, `tests/views/kit.rs` (kolory pixel-check), `tests/views/settings_render.rs` (kolory palet).

**Bramki:**
- `cargo xtask rust:fmt && cargo xtask rust:clippy`
- `cargo xtask test:client && cargo xtask test:gpui`

---

### Etap 1b: Fonty (`Inter` + `JetBrains Mono`), licencje pakietów i nowe ikony SVG

**Cel:** Zastąpić `Plus Jakarta Sans` + `Sora` fontem `Inter` (9 → 7 `.ttf`, 6 → 5 statycznych instancji, 3 → 2 OFL) i dodać brakujące odrębne ikony SVG v3.1.

**Zakres prac:**
1. **Fonty (D3):**
   - Wydobyć `Inter.ttf` i `Inter-OFL.txt` z `b887cfc~1` do `src-gpui/crates/media_tagger_gpui/assets/fonts/`.
   - Usunąć `PlusJakartaSans*.ttf`, `PlusJakartaSans-OFL.txt`, `Sora*.ttf`, `Sora-OFL.txt`.
   - Zaktualizować `scripts/gpui-font-instances.py` (`INSTANCES` → 5 pozycji: `Inter-{500,600,700}`, `JetBrainsMono-{500,600}`; `LICENSES` → 2 pozycje: `Inter-OFL.txt`, `JetBrainsMono-OFL.txt`) oraz `scripts/test_gpui_font_instances.py`.
   - Uruchomić `cargo xtask gpui:fonts` → wygenerować instancje i nowe `assets/fonts/instances.json`.
   - Zaktualizować `TYPOGRAPHY` w `media_tagger_client/src/theme/tokens.rs` (`sans = Inter`, usunąć `display`), `design_yaml_tests.rs`, `media_tagger_gpui/src/ui/fonts.rs` (`SANS = "Inter"`, usunąć `DISPLAY` i wszystkie wywołania `fonts::DISPLAY` zastąpić `fonts::SANS`), `ui/assets.rs:312` (`fonts/Inter.ttf`), `assets/fonts/README.md`.
   - Zaktualizować metryki szerokości glifów w `tests/process/fonts.rs` i `tests/views/shell_window.rs:524–575`.
   - Zaktualizować licencje i pakiety: `packaging/linux/notices.py`, `packaging/linux/SOURCE-NOTICE.txt`, `packaging/tests/test_packaging.py:373–392` (2 pliki OFL, `len(instances) == 5`).
   - Dopisać notkę w statusie `docs/adr/0047-gpui-static-font-instances-for-font-weights.md` (powrót do `Inter` przez ADR 0085).
2. **Nowe ikony SVG (D9):**
   - Narysować 5 ikon SVG (`24×24`, `stroke-width="1.8"`, zaokrąglone końce) w `src-gpui/crates/media_tagger_gpui/assets/icons/`:
     - `reset-zoom.svg` (ramka / `1:1` dla Lightbox Reset Zoom),
     - `sparkles.svg` (dla Generate UUID w Lightbox, Bulk Dock, Duplicates),
     - `chevron-left.svg` i `chevron-right.svg` (dla nawigacji Lightbox i `Disclosure`),
     - `check.svg` (dla znacznika wyboru w menu i siatce Language).
   - Dodać warianty do `IconName` i `IconName::ALL` w `media_tagger_client/src/icons.rs` (36 → 41 ikon); dodać `DESIGN_V3_ICONS` w `media_tagger_gpui/src/ui/assets.rs:215–316` i zaktualizować strażniki liczników (`41` ikon, `123` wariantów).

**Bramki:**
- `cargo xtask gpui:fonts:check`
- `cargo xtask test:tools && cargo xtask test:packaging`
- `cargo xtask test:client && cargo xtask test:gpui` (`fonts`, `shell_window`, `ui::assets` unit tests).

---

### Etap 2a: Prymitywy UI, animacje kontrolek, Z-warstwy i `Disclosure`

**Cel:** Doprowadzić wszystkie współdzielone kontrolki w `media_tagger_client/src/controls/` i `media_tagger_gpui/src/ui/` do geometrii, stanów i czasu animacji Precision Studio oraz wprowadzić `Disclosure` i tabelę priorytetów nakładek.

**Zakres prac:**
1. **Warstwy Z (`ui/layers.rs`, D7):** dodać `pub mod priority` ze stałymi priorytetów `deferred().with_priority(...)` i przepiąć istniejące call site'y (`position.rs`, `modal.rs`, `lightbox.rs`, `search.rs`, `settings.rs`, `tag_editor.rs`, `bulk_dock.rs`, `video.rs`, `board.rs`).
2. **Przyciski (`controls/button.rs`, `ui/button.rs`):**
   - Domyślny promień: `RADII.sm` (`6px`), koniec domyślnych pigułek `RADII.full` (`xs`: `4px`).
   - Dodać `ButtonSize { Xs, Sm, #[default] Md, Lg }` (`24 / 28 / 32 / 36 px`, paddingi `8 / 10 / 12 / 16 px`, ikony `12 / 14 / 15 / 16 px`, gap `4 / 5 / 6 / 8 px`).
   - Dodać warianty `DangerSubtle` (przezroczyste w spoczynku, `text_muted` → hover `danger_subtle` + `danger`) oraz `DangerSolid` (`danger_solid` + `inset_shine` + `on_danger`), a także `GhostActive` (`accent_subtle` + `accent_border` + `accent_text`, lub wariant `favorite`).
   - Dodać stan naciśnięcia (`ButtonState::pressed`, GPUI `.active(...)` `bg_active` / `accent_hover` / `danger_solid_hover`), nieaktywność `opacity: 0.45`, przyciski ikonowe `28×28` (`sm`) i `32×32` (`md`) z `RADII.sm (6px)`.
3. **Segmented Control (`controls/segmented.rs`, `ui/segmented.rs`):**
   - Powłoka `28px`, `padding: 2px`, `RADII.md (8px)`, `bg_input`, `1px border_subtle`; segment `22px`, `RADII.sm (6px)`; aktywny wskaźnik `bg_elevated` + `1px border_default` + `shadows.sm` + `text_primary (600)`.
   - Przestroić `Highlight::Sliding` (`ui/segmented.rs:335`) z `220ms` na `MOTION.durations.snappy (110ms)` z `ease_out` i natychmiastowym skokiem (`0ms`), gdy `effective_reduce_motion(cx)` jest `true`.
4. **Switch (`controls/switch.rs`, `ui/switch.rs`):**
   - `34×18px`, `RADII.full`, kciuk `14×14px` `#FFFFFF` + `shadows.sm`, tory `bg_active` (`border_default` → `border_strong` hover) / `accent` (`accent_hover`).
   - Płynny poślizg kciuka `1px → 17px` w `110ms ease-out` (`with_animation`, `0ms` przy reduced motion) bez przeskoku `justify_end()`.
5. **Slider (`controls/slider.rs`, `ui/slider.rs`):**
   - Tor `4px` `bg_active` + wypełnienie `accent`, kciuk `12px` (`14px` hover/drag) z `2px solid accent` i `shadows.sm`, `opacity: 0.45` dla disabled.
6. **TagChip (`controls/tag_chip.rs`, `ui/tag_chip.rs`):**
   - Metryki v3.1: `Search` (`20px`, `r=4`, `icon=12`), `Editor` (`24px`, `r=5`, `icon=14`), `List` (`27px`, `r=6`, `icon=16`), `Row` (`32px`, `r=6`, `icon=18`).
   - Domyślny chip: `bg_elevated` + `1px border_default` + `text_primary`; negacja (`-tag`): `danger_subtle` + `1px danger_border` + `danger`; własny kolor RGBA zachowuje subtelny `1px` obrys (`rgba(255,255,255,0.16)` Dark / `rgba(0,0,0,0.12)` Light).
7. **TextInput (`text/visuals.rs`, `ui/text_input.rs`):**
   - `RADII.sm (6px)`, wysokości `32px` (`md`) / `30px` (`sm`), tło `bg_input` (w Light przy fokusie podnosi się na `bg_elevated`), `1px border_default` → `border_strong` hover → `accent` focus + focus ring; nowy stan `is_invalid` (`danger` border + `danger_subtle` ring).
8. **Modal (`controls/dialog.rs`, `overlay/presence.rs`, `ui/modal.rs`):**
   - `RADII.lg (12px)`, tło `bg_surface`, `1px border_default`, `shadows.lg` (zdejmowany przy `opacity < 1.0` przez `shadows_beneath`), nagłówek `14px 18px` z `section_title` (`15/20 600`) i `×` `28×28`, stopka `12px 18px` na `bg_sidebar`.
   - Czasy `ModalMotion`: `DEFAULT = 150ms out / 110ms in` (+ przesunięcie `6px → 0` przy wejściu); `LIGHTBOX = 90ms out / 70ms in`.
9. **Pozostałe kontrolki:**
   - `Alert` (`controls/alert.rs`, `ui/alert.rs`): `bg_elevated`, `1px border_default`, `3px` lewy pasek semantyczny (`accent`/`success`/`warning`/`danger`), `RADII.md (8px)`.
   - `Badge` (`controls/badge.rs` + `ui/badge.rs`): przenieść wizualia do klienta; `22px`, `RADII.xs (4px)`, `mono_sm`, opcjonalna `6px` kropka semantyczna.
   - `ProgressBar` (`controls/progress.rs`, `ui/progress.rs`): tor `4px` `RADII.full` `bg_active`, wypełnienie `accent`/`success`/`danger_solid`, pauza animacji nieokreślonej przy `effective_reduce_motion(cx)`.
   - `OverlayScrollbar` (`controls/scrollbar.rs`, `ui/scrollbar.rs`): pas trafienia `8px`, kciuk `4px` → `6px` na hover, `RADII.xs (4px)`.
   - `ColorPicker` (`controls/color_picker.rs`, `ui/color_picker.rs`): `FIELD_HEIGHT = 112.0`, `TRACK_HEIGHT = 10.0`, `SWATCH_SIZE = 22.0`, `SWATCH_GAP = 5.0` (+ tryb samych próbek `QuickSwatches` do użycia w Basic Tag Editor w Etapie 6).
10. **Nowy prymityw `Disclosure` (`controls/disclosure.rs` + `ui/disclosure.rs`):**
    - Wyzwalacz `34px`, `RADII.sm (6px)`, `bg_sidebar` (lub wariant przezroczysty dla Lightbox Info), `1px border_subtle`, `IconName::ChevronRight` (`14px`) obracany `0° → 90°` (`Transformation::rotate`, `110ms ease-out`), tytuł `label_sm`, prawy opcjonalny `summary` (`mono_sm`, `accent_text` lub `text_muted`).
    - Zawartość animowana warunkowo `opacity 0 → 1` + `translateY(-4px → 0)` w `150ms ease-out` / `110ms ease-in` (`0ms` przy reduced motion) + wywołanie `hooks::busy_for(Busy::UiTransition, duration)` przy przełączeniu.
    - Nowy prymityw `EmptyState` (`ui/empty_state.rs`) dla spójnych pustych stanów (`44×44` kafel ikony, `section_title`, 1-liniowy opis, maks. 1 CTA).

**Wpływ na testy:** `controls/*.rs`, `overlay/presence.rs`, `tests/views/{controls,overlays,tag_chip_window,color_picker,scrollbars,text_input}.rs` + nowe testy jednostkowe i okienne dla `Disclosure` i `QuickSwatches`.

**Bramki:** `cargo xtask rust:fmt && cargo xtask rust:clippy && cargo xtask test:client && cargo xtask test:gpui`.

---

### Etap 2b: Uniwersalna Architektura Tooltipów

**Cel:** Wdrożyć system „silent-until-needed” z [`docs/design/tooltips.md`](../../design/tooltips.md): 3 poziomy treści, warmup `450ms → 100ms`, obsługę `focus-visible` (`200ms`) i kotwiczenie do krawędzi elementu bez regresji w pułapkach GPUI i hakach E2E.

**Zakres prac:**
1. **Klient (`media_tagger_client/src/controls/tooltip.rs`):**
   - `TooltipContent { label: SharedString, hint: Option<SharedString>, shortcut: Option<SharedString>, mono_overflow: bool }` + konstruktory dla Tier 1, Tier 2 i Tier 3.
   - `TooltipPlacement { Top, Bottom, Left, Right }` + czysta funkcja obliczania geometrii `place_tooltip(trigger_rect, tooltip_size, viewport, preferred, gap = 6.0, margin = 8.0)` z auto-flip i clampem (testowana jednostkowo dla wszystkich 4 krawędzi i narożników).
   - Czysty automat `TooltipWarmup` (stany `Idle`, `WaitingCold(450ms)`, `Open`, `Cooldown(600ms)`, `WaitingWarm(100ms)`, `WaitingFocus(200ms)`), testowany deterministycznie w kliencie bez zegara ściennego.
   - `TooltipVisuals`: `tooltip_bg`, `tooltip_border`, `tooltip_text`, `hint_text` (`76%`), `kbd_bg`, `kbd_border`, `RADII.sm (6px)`, `shadows.md`, `max_width: 260.0` (`320.0` dla `mono_overflow`).
2. **Adapter (`media_tagger_gpui/src/ui/tooltip.rs` + `ui/layers.rs`, D6):**
   - Implementacja **`TooltipHost`** montowanego raz na szczycie `ui::layers::root` (warstwa `layers::priority::TOOLTIP`, zero hitboxa, nie przejmuje fokusu ani zdarzeń myszy).
   - Zachować wszystkie 4 zabezpieczenia z obecnego `ui/tooltip.rs`:
     - `TitleKeeper` (żywotna komórka `Rc<RefCell<TooltipContent>>` aktualizująca tekst w locie np. podczas przeciągania suwaka lub po odpowiedzi zapisu),
     - `TooltipPresses` (natychmiastowe ukrycie na `pointerdown` i blokada przy wciśniętym przycisku, z wyjątkiem jawnego trybu live drag Tier 3 dla suwaka),
     - `cx.intercept_keystrokes` (natychmiastowe ukrycie `0ms` na każdy klawisz, w tym samotny modyfikator),
     - `owns_pointer(true)` dla zagnieżdżonych kontrolek (np. Clear wewnątrz Search).
   - Animacja wejścia: `90ms ease-out` (`opacity 0 → 1` + `3px` przesunięcia w osi placementu; przy ciepłym przeskoku `0ms` przesunięcia), wyjście `70ms ease-in` (`0ms` na klik/klawisz/wheel/reduced-motion). Zero wywołań `busy_for` — wyłącznie haki ADR 0053 (`TOOLTIP_SELECTOR`, `hooks::tooltip_may_show`, `hooks::tooltip_drawn`, `hooks::tooltip_cancelled`).
   - Ergonomiczne API na `Button` i `TooltipExt`: `.tooltip(label)` (Tier 1 kompatybilny wstecz), `.tooltip_content(TooltipContent, TooltipPlacement, cx)` dla Tier 1/2/3.
3. **Inwentarz i teksty:**
   - Zaktualizować `TOOLTIP_SITES` / `ADDED_TOOLTIP_VIEWS` oraz strażnik `ui/tooltip.rs:469`, dopasowując go do nowej architektury v3.1 (wszystkie widoki, które mają tooltipy z `tooltips.md §6`, zarejestrowane jawnie, bez martwych odwołań do usuniętego Solid).
   - Dodać nowe klucze etykiet i krótkich 1-liniowych opisów zachowania (budżet: etykieta `≤ 28` znaków, opis `≤ 76` znaków, skróty wyłącznie w polu `shortcut`) do wszystkich 11 plików w `media_tagger_client/locales/`.

**Wpływ na testy:** `controls/tooltip.rs` (nowe testy `TooltipWarmup` i `place_tooltip`), `ui/tooltip.rs`, `tests/views/tooltips.rs` (27 istniejących testów + warmup, 3-tier layout, keyboard `focus-visible`, auto-flip).

**Bramki:** `cargo xtask locale:check && cargo xtask rust:fmt && cargo xtask rust:clippy && cargo xtask test:client && cargo xtask test:gpui`.

---

### Etap 3: Chrom okna, Galeria `1:1`, Wyszukiwarka, Tag List i Bulk Dock (+ ADR 0086)

**Cel:** Przejść z pływającej wyspy nagłówka (ADR 0070) na dokowany 2-rzędowy pasek `80px`, usunąć cały mechanizm `GridGeometry::cover`, doprowadzić siatkę `1:1`, wyszukiwarkę, Tag List i Bulk Dock do specyfikacji v3.1.

**Zakres prac:**
1. **Chrom okna i rama (`window_chrome.rs`, `shell.rs`, `views/chrome.rs`, `views/shell.rs`, D10):**
   - Przyciski okna (`─`, `□`, `×`): `28×28px`, `RADII.sm (6px)`, `gap: 2px`, Close hover `danger_solid` + `on_danger`.
   - Rozdzielić `Settings` (`28×28` Ghost) od przycisków okna pionowym separatorem `1px × 16px` (`border_default`, `mx: 6px`). Usunąć wspólną pigułkę `workspace-cluster` i `settings-window-cluster`.
   - Dodać wariant `chrome::window_controls_overlay(...)` dla prawego górnego rogu kanwy Ustawień (używany w Etapie 5).
   - Zachować `WindowShape::ROUNDED` (`12px` + `10px` `client_inset`) i `resize_grips`; przekazywać `shape.radius` do górnego paska Galerii, aby górne rogi `Row 1` miały `rounded_tl`/`rounded_tr`.
2. **Dokowany 2-rzędowy pasek Galerii i usunięcie `cover` (`shell.rs`, `gallery/virtual_grid.rs`, `views/gallery.rs`, `views/gallery/{position,selection}.rs`):**
   - Zastąpić `island::*` i `drag_strip` pełnoszerokościowym układem flex w `GalleryView`:
     - **Row 1 (`44px`, `bg_surface`, `border-b: border_subtle`, `px: 12px`):** lewa strefa (`20px` logo palety + `Tagrove` `14px/600`), środek (wyszukiwarka `320–560px` + Primary `Search`), prawa strefa (`Settings` + separator + `─ □ ×`). Pusta przestrzeń Row 1 to strefa przeciągania okna / podwójnego kliknięcia maksymalizacji.
     - **Row 2 (`36px`, `bg_sidebar`, `border-b: border_subtle`, `px: 12px`):** lewa (`SegmentedControl` `All | Images | GIF | Video` `26px`, separator `14px`, Ghost `Tag list`, Ghost toggle `Favorites only` z aktywnym `favorite_subtle`/`favorite_border`/`favorite`), prawa (licznik `mono_sm tabular-nums`, separator, Ghost toggle `Bulk actions`, ikona siatki + wypełniony suwak `Tile size` `88px` z live tooltipem Tier 3).
   - **Usunąć `GridGeometry::cover`** i zaktualizować wszystkie 8 punktów zależności (`virtual_grid.rs`, `gallery.rs` `lead`/`empty_body`/`load_error`/`rectangle`, `selection.rs` `gesture_frame`/`viewport_point`/`selection_press`, `position.rs` scrollbar i timeline — teraz naturalnie wewnątrz viewportu poniżej `80px` paska!).
3. **Siatka `1:1` i akcje hover (`gallery/{geometry,layout}.rs`, `views/gallery/grid.rs`, `runtime.rs`, D11):**
   - Promień kafelka `RADII.md (8px)`, padding kanwy `12px` (prawo `28px` na oba prawe tory), dynamiczny odstęp `6px` (`tile < 170`) / `8px` domyślnie / `10px` (`tile > 260`), płyta grupy `+4px` (`r=12px`, `accent_subtle` + `1px accent_border`).
   - Stałe odznaki: prawy dół `GIF` lub `VIDEO 0:42` (`AssetSummary::duration_ms`, `height: 18px`, `r=4px`, `mono_sm`, ciemna pigułka); prawy górny znacznik ulubionych (`AssetSummary::is_favorite`).
   - Akcje hover (`80ms` opacity, zero skali/przesunięcia): lewy górny checkbox `20×20` (`r=4px`, klik poza selekcją włącza Bulk Mode i zaznacza kafelek) + prawy górny przycisk serca `24×24` (wysyła `RuntimeInput::ToggleAssetFavorite(id)` przez `LibraryModel::SetFavorite` z `stop_propagation()`).
   - 2 puste stany na nowym `EmptyState`: `NoFolders` (`Add first folder`) oraz `NoResults` (`Clear filters` — resetuje wyszukiwarkę i filtry).
   - Stopka `End of results · N items` (`mono_sm`) + `88px` dolnego luzu przy aktywnym trybie selekcji.
4. **Wyszukiwarka (`search/layout.rs`, `views/search.rs`):**
   - Wysokość `30px`, `RADII.sm (6px)`, `bg_input`, chipy `TagChipSize::Search (20px)`, podpowiedź `Ctrl K` (ukrywana przy fokusie lub niepustym polu), przycisk Clear używa **`IconName::Close`** (zamiast `IconName::Reset` w `L1002`), Primary `Search`.
   - Popover autouzupełniania (`min-w 240px`, `max-h 288px`, `RADII.md`, `shadows.md`, wejście `130ms` + `Busy::UiTransition`) z cichym dolnym paskiem składni (klikalne mini-chipy `-tag`, `tags`, `tags:N`, `gN:`).
   - Pasek błędu walidacji / powiadomienia `tagRemoved` jako zgrabna jednoliniowa listwa pod Row 1.
5. **Tag List Modal (`search/tag_list/layout.rs`, `views/tag_list.rs`):**
   - Szerokość `500px`, nagłówek z `×`, pole filtra `32px`, licznik `Included / Excluded`, wirtualizowana lista z chipami `TagChipSize::List (27px)` pogrupowana po kategoriach, stopka z cichą legendą (`Click include · Double-click exclude`) + `Cancel` + Primary `Apply`.
6. **Bulk Dock i Order Board (`bulk/layout.rs`, `views/bulk_dock.rs`, `views/bulk_dock/board.rs`):**
   - Stan `0` zaznaczonych: kompaktowa pigułka `36px` (`Select items · 0` + `×`, `r=12px`, `bg_elevated`, `border_strong`, `shadows.lg`).
   - Stan `≥ 1`: płynne wejście/rozwinięcie (`150ms` + `Busy::UiTransition`, `max-width: 640px`, `bottom: 16px`), normalizacja przycisków nagłówka z `50px` na `30–32px`, wybór kategorii (Segmented ≤4 / menu >4), zakładki `Tags` i `Group & order` + prawy `Select all`, `IconName::Sparkles` dla Generate UUID. Brak przycisku Bulk Delete (zgodność z aplikacją).
   - Order Media Board (`max-width: 820px` lub responsywny, style v3.1).
7. **Tooltipy i ADR 0086:**
   - Podpiąć wszystkie tooltipy z `docs/design-v3/tooltips.md §6.1–6.3` (w tym `TITLE_SITES` / `ADDED_TOOLTIP_VIEWS`).
   - Utworzyć `docs/adr/0086-docked-header-split-settings-and-lightbox-popover.md` (część Galeria/Chrom; uzupełniana w Etapach 4–5) i dopisać `Partially superseded by 0086 (floating header)` w statusie `docs/adr/0070-gpui-floating-header-and-rounded-window.md`.

**Wpływ na testy:** `shell.rs`, `gallery/{layout,virtual_grid}.rs`, `search/layout.rs`, `bulk/layout.rs`, `tests/gallery/{gallery_grid,gallery_selection,gallery_position,gallery_position_render,bulk_dock_window,bulk_dock_ported,dock_categories_window,tag_list_window}.rs`, `tests/views/{shell_window,shell_ported,search_window,search_ported}.rs`.

**Bramki:** `cargo xtask locale:check && cargo xtask rust:fmt && cargo xtask rust:clippy && cargo xtask test:client && cargo xtask test:gpui`.

---

### Etap 4: Lightbox — Scena darkroom, Action Rail `[‹ 3 / 30 ›]`, Wideo, Delete Popover i `328px` Inspector

**Cel:** Przebudować Lightbox na ciemnię v3.1 z nieprzesłoniętą sceną, skonsolidowaną nawigacją w dolnym Action Rail, jednym przyciskiem Fullscreen dla wideo, zakotwiczonym popoverem usuwania oraz zwijanym Media Group i `328px` sidebarem.

**Zakres prac:**
1. **Scena darkroom i auto-fade (`lightbox/{layout,presentation,session}.rs`, `views/lightbox.rs`, `views/lightbox/stage.rs`):**
   - Powierzchnia sceny używa tokenów `stage_bg` i `stage_control_*` (działają kontrastowo w Light i Dark).
   - Zero bocznych strzałek na scenie; margines poziomy `16–20px`.
   - Otwieranie `90ms ease-out`, zamykanie `70ms ease-in`, zmiana poprzedni/następny **`0ms`**.
   - Auto-fade po `3000ms`: reveal `120ms ease-out`, wygaszanie `180ms ease-in`; wstrzymane przy hoverze Action Rail lub otwartym Delete Popover; wygaszone kontrolki nie przyjmują zdarzeń ani nie pokazują tooltipów.
2. **Skonsolidowany dolny Action Rail (`views/lightbox/stage.rs`, D12):**
   - Wysokość `38px`, `RADII.md (8px)`, `bg_elevated`, `1px border_default`, `shadows.lg`:
     - Lewa grupa: `Favorite (♡)` (`favorite` ink gdy aktywne) + `Reset zoom` (**`IconName::ResetZoom`**, wyłączony przy `100%` lub na wideo) + przejściowa odznaka `155%` (`mono_sm`, widoczna wyłącznie przy `zoom > 100%`).
     - Separator `1px × 16px`.
     - Środek: `‹` (`IconName::ChevronLeft`, `28×28`) + licznik `3 / 30` (`LightboxModel::selected_index() + 1 / total`, `mono_sm tabular-nums`, tooltip Tier 3 z `W×H · size · KIND`) + `›` (`IconName::ChevronRight`, `28×28`). **Zachować ADR 0069:** kliknięcie `<`/`>` nie kradnie fokusu z `dialog_focus`!
     - Separator `1px × 16px`.
     - Prawa grupa: `Fullscreen (⛶)` (**ukryty w trybie wideo**, bo tam własny przycisk ma pasek wideo!) + `Delete (🗑)` (`DangerSubtle`).
   - Układ kompaktowy `< 640px`: 2-rzędowa karta `RADII.lg (12px)` z `[ ‹ 3 / 30 › ]` w 1. rzędzie i akcjami w 2. rzędzie.
3. **Zintegrowany pasek wideo (`lightbox/video/controls.rs`, `views/lightbox/video.rs`, D12):**
   - Osadzony na dolnych `88px` ramki wideo na ciemnym gradiencie (`stage_video_scrim` + `stage_video_text` w obu trybach Light/Dark), z rezerwacją `72px` dolnego odstępu sceny ponad Action Rail (zero nakładania); nigdy nie znika przy bezczynności.
   - Rząd 1: pełnoszerokościowy suwak seek z wypełnieniem `accent` i tooltipem czasu.
   - Rząd 2: Play/Pause (`Space`), Mute + inline suwak Volume `64px`, czas `mono_sm`, przycisk prędkości `1×` (Speed menu otwierane w górę `130ms`/`90ms` na warstwie `LIGHTBOX_POPOVER`), jedyny `Video Fullscreen` (`F`, cel `@button:lightbox.fullscreen`/`.exitFullscreen`).
4. **Zakotwiczony Delete Confirmation Popover (`lightbox/delete_confirm.rs`, `views/lightbox/{stage,sidebar}.rs`, D12):**
   - Usunąć kartę potwierdzenia z sidebara oraz `DeleteConfirm::locks_sidebar()`.
   - Renderować zakotwiczony popover `280px` (`RADII.md: 8px`, `bg_elevated`, `border_strong`, `shadows.lg`, `130ms`/`90ms` + `Busy::UiTransition`, warstwa `LIGHTBOX_POPOVER` w `ui::layers`) dokładnie `8px` nad `🗑` (bez obracanych strzałek CSS).
   - Zachować wszystkie wymagania bezpieczeństwa: nazwa pliku, ostrzeżenie o trwałym usunięciu z dysku, auto-fokus pola `"Yes"` jedną klatkę po otwarciu, blokada przycisku Solid Danger `Confirm` do czasu zgodności słowa, slot odmowy `common.libraryBusy`, `Enter` potwierdza, `Esc` zamyka tylko popover, `DeletionNotice` modal po usunięciu bez zmian.
5. **Inspector Sidebar `328px` (`views/lightbox/sidebar.rs`, `lightbox/layout.rs`):**
   - Szerokość `328px` (`≥ 768px`, overlay drawer `< 768px`, bez animowania szerokości flex na każdą klatkę — w trybie zadokowanym natychmiastowa szerokość + fade zawartości `110ms`, w szufladzie slide+opacity `150ms` + `Busy::UiTransition`).
   - Nagłówek `46px`: przycięta nazwa pliku (pełna w tooltipie Tier 3) + `[→]` + `[×]`.
   - **Media Group:** na współdzielonym `Disclosure` — domyślnie **zwinięty** w 1 wiersz `34px` (`Media group · Unassigned`) gdy element nie ma grupy; **rozwinięty** gdy ma grupę. Wewnątrz: klucz + `Copy` (`✓` `1600ms`) + `Generate UUID` (**`IconName::Sparkles`**) + `Order` + Primary `Apply`.
   - **Tagging:** nagłówek z licznikiem `N tags` + `Collapse all`/`Expand all`, szybki filtr kategorii (gdy `≥ 2` kategorie), zwijane koszyki kategorii z `.tag-chip.sz-editor (24px)`, komunikaty `TagNotice::Elsewhere` i błędy zapisu.
   - **Information:** przypięte u dołu na współdzielonym `Disclosure` (domyślnie zwinięte), 2-kolumnowa tabela mono + przycisk `Copy full path` (`1600ms` potwierdzenie).
6. **Tooltipy:** podpiąć komplet z `docs/design-v3/tooltips.md §6.4` + klucze w 11 lokalizacjach.

**Wpływ na testy:** `lightbox/{layout,delete_confirm,presentation,session}.rs`, `tests/lightbox/{lightbox_window,lightbox_ported,lightbox_render,video_window,video_ported,tag_fields_window}.rs`. Dopisać testy: kliknięcie `<`/`>` zachowuje ADR 0069; otwarcie Delete Popover nie otwiera zwiniętego sidebara; w trybie wideo jest dokładnie 1 przycisk Fullscreen.

**Bramki:** `cargo xtask locale:check && cargo xtask rust:fmt && cargo xtask rust:clippy && cargo xtask test:client && cargo xtask test:gpui`.

---

### Etap 5: Ustawienia Split-Pane (7 stron: Scan, Appearance, Language, Duplicates, Import/Export, Danger Zone, About)

**Cel:** Zastąpić 3 pływające karty pełnowysokościowym Split-Pane (`232px` + `740px`), dodać `MotionPreference` w Appearance, przenieść Language na siatkę 2-kolumnową i ujednolicić hierarchię akcji na wszystkich stronach (poza `Tags`, które kończy Etap 6).

**Zakres prac:**
1. **Rama Split-Pane i nawigacja (`settings/{navigation,layout}.rs`, `views/settings.rs`):**
   - Usunąć `settings_header::*` i pływającą ramkę `NAV_SELECTOR`.
   - Lewa szyna `232px` (`bg_sidebar`, `border-r: border_subtle`, górny lewy róg `rounded_tl(shape.radius)`):
     - Górny pas `44px` (drag okna) z Ghost `← Back to library` (`28px`, tooltip z `Esc`).
     - 3 grupy (D13): **General** (`Scan`, `Appearance`, `Language`), **Library** (`Tags`, `Duplicates`, `ImportExport`), **System** (`Danger`, `About`).
     - Pozycje `32px`, `RADII.sm (6px)`, `label_md`; aktywna pozycja `bg_elevated` + `1px border_subtle` + `2px` lewy pasek `accent`; nieaktywna z działającą operacją ma cichy prawy spinner `page_busy` (z tooltipem).
   - Prawa kanwa (`flex_1`, `bg_canvas`, przewijana z `OverlayScrollbar`, górny prawy róg `rounded_tr(shape.radius)`):
     - Prawy górny pas `44px` z samymi przyciskami okna (`chrome::window_controls_overlay`, drag na wolnym tle).
     - Wyśrodkowana kolumna `max-width: 740px` (`px: 40px`, `pt: 12px`, `pb: 64px`): `page_title` (`20/26 600`) + `body_sm` po lewej, maks. 1 Primary CTA po prawej.
     - Delikatne przejście przy zmianie strony (`110ms` `opacity 0.6 → 1` + `+3px → 0`, `0ms` przy reduced motion, `Busy::UiTransition`), przewinięcie na górę natychmiastowe (ADR 0075).
   - Zgrupowane karty (`.group-card`): `bg_surface`, `1px border_subtle`, `RADII.md (8px)`, wiersze rozdzielone `1px border_subtle` z `rounded_t`/`rounded_b(RADII.md)` na skrajnych wierszach (prostokątne obcinanie GPUI).
2. **7 stron ustawień:**
   - **Scan settings (domyślna):** Primary `+ Choose folder`; lista podłączonych folderów z `On startup` Switch, Ghost `Rescan`, **`DangerSubtle` `Remove`** (modal potwierdzenia z mono ścieżką), zwijanie `>3` korzeni (`Show more/less`), `EmptyState` przy 0 korzeniach; sekcja `Thumbnails & indexing` z odznakami `Badge` dla `ffmpeg`/`ffprobe` i paskiem postępu `4px` + Ghost-Danger `Stop`.
   - **Appearance:** 2 karty Light/Dark, których miniatury okienek dynamicznie używają kolorów aktywnej palety; 4 karty palet (`Indigo & Amber`, `Primer`, `Obsidian`, `Teal & Coral`) z logo palety i 3 próbkami; nowa sekcja **Motion** z `SegmentedControl` `System | Reduce | Full` podpiętym do `RuntimeInput::SetMotionPreference`.
   - **Language:** zamiana comboboxa na **2-kolumnową siatkę 11 języków** w jednej zgrupowanej karcie (nazwa natywna + angielski podtytuł + `IconName::Check` dla aktywnego, nawigacja klawiaturą). Cel E2E: zachować/zdefiniować deterministyczne `@control:settings-language-<code>` (np. `settings-language-pl`) oraz zaktualizować `settings_window.rs` (i `specs/appearance.rs` w Etapie 7).
   - **Duplicate manager & Resolver (`views/settings/duplicates.rs`):** strona z Primary `Find duplicates` i podsumowaniem; modal Resolver (`max-width: 780px`, `RADII.lg`) ze sticky nagłówkiem, odznaką `READY`, `IconName::Sparkles` dla Generate UUID, i wariantami przycisków v3.1.
   - **Import / Export (`views/settings/import_export.rs`):** 2 sekcje (`Metadata (ZIP / CSV)` z Primary `Export ZIP` + Secondary `Import file`; `Full database backup` z Secondary `Export backup` + `DangerSubtle` `Restore backup` → modal potwierdzenia).
   - **Danger zone:** karta z `danger_border` + `danger_subtle`, uspokajająca linia „Files on disk remain untouched”, `DangerSolid` `Clear library` → modal potwierdzenia.
   - **About:** nagłówek marki, 3 wiersze metadanych, przyciski linków zewnętrznych (zachowany `opener`, ADR 0052), oraz 2 sekcje prawne (`License (GPL)` i `Privacy notice`) przeniesione z prywatnego `disclosure_marker` na współdzielony `ui::disclosure::Disclosure`.
3. **Tooltipy i lokalizacje:** tooltipy z `tooltips.md §6.5` (dla tych 7 stron) + nowe klucze (m.in. `settings.appearance.motion*`, nagłówki grup nawigacji `General`/`Library`/`System`) w 11 językach.

**Wpływ na testy:** `settings/layout.rs`, `tests/views/{settings_window,settings_ported,settings_render,settings_data_window,settings_data_ported}.rs`.

**Bramki:** `cargo xtask locale:check && cargo xtask rust:fmt && cargo xtask rust:clippy && cargo xtask test:client && cargo xtask test:gpui`.

---

### Etap 6: Strona `Tags` i uproszczony Tag Editor (`460px` Basic + Advanced)

**Cel:** Dostosować stronę `Tags` do `740px` kanwy i zasady 1 Primary CTA oraz uprościć Tag Editor z `1088px` 2-kolumnowego kokpitu do spokojnego, jednokolumnowego modala `460px` z jednym żywym chipem w nagłówku i rozwijaną sekcją `Advanced`.

**Zakres prac:**
1. **Strona `Tags` (`views/settings/tags.rs`, `settings/layout.rs`, D13):**
   - Karta **Categories:** `+ Add category` zmienione na **`Secondary`**; pełnoszerokościowe wiersze kategorii z akcjami `✎` (inline rename), `🎨` (szuflada kolorów na `Disclosure` pod listą), `↑`/`↓`, `DangerSubtle` `🗑` (potwierdzenie „Tags become Uncategorized”).
   - Karta **All tags:** nagłówek z `Badge` `N total`, polem `Name of new tag…` i jedynym **`Primary`** `+ New tag`; pasek filtra z polem wyszukiwania i pigułkami kategorii (aktywna = **`Ghost Active`** w `accent_subtle`/`accent_border`/`accent_text`, nie `Primary`); wirtualizowana tabela 5-kolumnowa z chipem `TagChipSize::List (27px)`, pigułką kategorii, wyrównanymi liczbami mono i akcjami `✎` / `↗`; osobne puste stany (`EmptyState`) dla braku tagów i braku wyników filtra (`Clear filters`).
2. **Tag Editor `460px` (`views/settings/tags.rs`):**
   - Zmienić rozmiar z `ModalSize::Large (1088px)` na **`ModalSize::Small (460px)`**, `RADII.lg (12px)`, `max-h: min(82vh, 680px)`, 1 kolumna, wewnętrzny `ScrollArea` z `OverlayScrollbar` na ciało (przypięty nagłówek i stopka).
   - **Usunąć:** karty `EDITOR_PREVIEW_LIGHT_SELECTOR`, `EDITOR_PREVIEW_DARK_SELECTOR` oraz 3-rozmiarowy pasek podglądu ikon `icon_preview_selector("search"|"editor"|"list")`.
   - **Przypięty żywy nagłówek:** pojedynczy żywy `.tag-chip.sz-list (27px)` aktualizowany w miejscu (60fps `0ms` podczas przeciągania suwaków / wpisywania, `80ms` przy kliknięciu próbki) + cichy `Badge` mono z liczbą mediów (`N items`) + `×`. Bezpośrednio pod linią dzielącą warunkowy wąski pasek statusu/komunikatu (`0px` w spoczynku).
   - **Tier 1 — Basic (otwarty domyślnie, zero przewijania):**
     - **Name:** auto-fokus `32px` + `Secondary sm` `Rename` (nieaktywny bez zmian; kolizja nadal otwiera Merge Confirmation).
     - **Category:** zawijany pasek chipów (`No category` + kategorie z kropką koloru).
     - **Color (Quick Swatches):** 16 próbek `PRESETS` (`2 × 8`, `22px`, `5px` gap) + prawy Ghost `xs` `Reset` (`Default (theme)`). Kliknięcie próbki ustawia kolor tła (tekst pozostaje `Default (theme)`, o ile nie został ręcznie nadpisany w Advanced).
     - **Icon (1-wierszowy well `44px`):** `bg_sidebar`, `RADII.md`, `28×28` okrągły podgląd (lub przerywany placeholder), `Secondary xs` `Choose image…`, `DangerSubtle xs` `Remove`, prawa pigułka `.kbd` `Ctrl+V` (zachowany capture-phase `PasteIcon` w całym modalu).
   - **Pasek `Advanced` (`ui::disclosure::Disclosure`, domyślnie zwinięty):**
     - Cel E2E: `@control:tag-editor-advanced`.
     - Prawy skrót ukrytego stanu (np. `2 meta-tags · Custom text` w `accent_text` albo przygaszone `RGBA · Meta-tags` gdy wszystko domyślne).
   - **Tier 2 — Advanced (po rozwinięciu, `150ms` + `Busy::UiTransition`):**
     - **Precision RGBA Studio:** `SegmentedControl` `Background | Text colour` (z kropkami kolorów) + `Default (theme)` + `ColorPicker` (`112px` pole SV, `10px` Hue/Alpha z szachownicą, podgląd + `#RRGGBBAA` z walidacją; pamiętając o `cancel_drag` przy przełączeniu slotu!).
     - **Meta-tags:** licznik + usuwalne chipy `Editor (24px)` + pole `"Add meta-tag…"` (walidacja samopowiązań i cykli bez zmian).
     - **Belongs here:** klikalne chipy członków przełączające edytor (limit 50 + `+N more` lub ciche `"None"`).
   - **Przypięta stopka (`bg_sidebar`):**
     - Lewa: `DangerSubtle` `Delete tag` otwierający **zakotwiczony popover potwierdzenia `260px`** (`MODAL_POPOVER` w `ui::layers`, liczba mediów + „Files on disk are never deleted”).
     - Prawa: `Secondary sm` `Close` + `Primary sm` `Show in gallery`.
3. **Tooltipy i lokalizacje:** tooltipy z `tooltips.md §6.5` (Tag table + Tag Editor) + nowe klucze (`settings.tags.editor.advanced*`, itp.) i sprzątnięcie nieużywanych kluczy (`previewLight`/`previewDark`, jeśli nieużywane nigdzie indziej) w 11 językach.

**Wpływ na testy:** `tests/views/tags_window.rs` (usunięcie asercji na `EDITOR_PREVIEW_*` i `icon_preview_selector`; nowe testy: domyślny tryb Basic bez scrolla, kolejność Tab w 1 kolumnie, kliknięcie próbki Basic, rozwinięcie `Advanced` i zachowanie stanu `ColorPicker`, popover `Delete tag`, `Ctrl+V` paste ikony).

**Bramki:** `cargo xtask locale:check && cargo xtask rust:fmt && cargo xtask rust:clippy && cargo xtask test:client && cargo xtask test:gpui`.

---

### Etap 7: Tablica `kit`, aktualizacja speców E2E i weryfikacja wizualna `gpui:control`

**Cel:** Zaktualizować wizualną tablicę kontrolną `kit`, dostosować 11 speców E2E do świadomych zmian v3.1 i potwierdzić całość w prawdziwym oknie Xvfb.

**Zakres prac:**
1. **Tablica `kit` (`media_tagger_client/src/kit.rs`, `media_tagger_gpui/src/views/kit.rs`, `tests/views/kit.rs`):**
   - Dodać pionowe przewijanie z `OverlayScrollbar`, żeby rosnący katalog kontrolek nie był przycinany.
   - Rozszerzyć prezentację o brakujące prymitywy v3.1: `Button` (warianty `Primary/Secondary/Ghost/GhostActive/DangerSubtle/DangerSolid` + rozmiary `xs/sm/md/lg`), `TagChip` (wszystkie 4 rozmiary z ikoną i negacją), `Disclosure` (zwinięty i rozwinięty), `Tooltip` (podgląd 3 tierów), `EmptyState`, `Badge`, `Alert` z `3px` paskiem, `Switch`, `Slider`, `SegmentedControl`, `ColorPicker`, `Modal`.
   - Zaktualizować `tests/views/kit.rs` (szerokość modala, czas `MOTION.durations.panel * 2`, sprawdzenia pikselowe dla wszystkich 8 motywów v3.1).
2. **Specy E2E (`src-gpui/xtask/src/e2e/specs/`):**
   - `appearance.rs`: zaktualizować wybór języka ze starego `@language-field` na nową siatkę `@control:settings-language-<code>` + dodać krok przełączania `MotionPreference` i sprawdzenia zapisu w preferencjach.
   - `library_edits.rs`: przed edycją grupy w nieprzypisanym elemencie kliknąć wyzwalacz `Disclosure` Media Group; sprawdzić zakotwiczony Delete Popover bez wymuszonego otwierania sidebara; dodać krok kliknięcia `<`/`>` na dolnym Action Rail i sprawdzenia, że `←`/`→` dalej działają (ADR 0069).
   - `tags_v2.rs`: kliknąć `@control:tag-editor-advanced` przed `@control:tag-color-slot-background` i dodawaniem meta-tagów; sprawdzić szybkie próbki w trybie Basic i popover usuwania taga.
   - Zweryfikować pozostałe 8 speców (`smoke`, `groups`, `selection`, `settings_ops`, `startup`, `timeline`, `video`, `scale`).
3. **Weryfikacja na żywym oknie (seryjnie — najpierw sprawdzić brak `artifacts/gpui-control/active.lock`!):**
   - Uruchomić pełny `cargo xtask test:e2e:gpui` (`core` + `video`).
   - Sesja inspekcyjna `cargo xtask gpui:control`: zrzuty ekranu i wizualne porównanie z prototypami `docs/design-v3/prototypes/*.html` dla:
     - `kit` (wszystkie 4 palety × Light/Dark),
     - Galeria (Light + Dark, pusta bez folderów, z wynikami, z grupami, Bulk Mode `0-sel` i rozwinięty, Tag List modal, Search autocomplete z paskiem składni),
     - Lightbox (foto + zoom `>100%` + Delete Popover + wideo + Speed menu + zwinięty/rozwinięty Inspector),
     - Ustawienia Split-Pane (wszystkie 8 stron + Tag Editor Basic i Advanced).

**Bramki:**
- `cargo xtask test:tools && cargo xtask test:rust`
- `cargo xtask test:e2e:gpui` (100% zielonych kroków w `core` i `video`)
- Potwierdzenie zerowej aktywności ramek w spoczynku (idle stability — brak zapętlonych animacji).

---

### Etap 8: Promocja `docs/design/`, aktualizacja dokumentacji i finalna bramka

**Cel:** Domknąć spójność dokumentacji, usunąć relikty Design v2 i potwierdzić pełną jakość całego repozytorium.

**Zakres prac:**
1. **Katalog `docs/design/`:**
   - Przenieść pozostałe pliki `docs/design-v3/{README,components,tooltips,layouts,motion,gpui-handoff}.md` i `docs/design-v3/prototypes/` do `docs/design/` (poprawiając opis w `gpui-handoff.md` dotyczący paska wideo nad Action Rail — rozbieżność #1; zachowując `docs/design/tokens.yaml` i `docs/design/logo-*.svg`).
   - Usunąć przestarzałe `docs/design/mockups/` oraz pusty katalog stagingowy `docs/design-v3/`.
2. **Aktualizacja stron właścicielskich w `docs/`:**
   - `docs/frontend/gpui-architecture.md` (role v3.1, fonty `Inter` + `JetBrains Mono`, `MotionPreference`, `TooltipHost`, `Disclosure`, `layers::priority`, brak pływającej wyspy).
   - `docs/subsystems/library-query-and-gallery.md` (dokowany 2-rzędowy pasek, brak `GridGeometry::cover`, kafelki `1:1` z hover akcjami i `NoResults` CTA).
   - `docs/subsystems/lightbox.md` (ciemnia `stage-*`, skonsolidowany Action Rail `[‹ 3/30 ›]`, jeden Fullscreen w wideo, zakotwiczony Delete Popover, `328px` sidebar + Media Group `Disclosure`).
   - `docs/subsystems/settings-operations.md` (Split-Pane `232px`/`740px`, 3 grupy nawigacji, Motion, Language 2-kolumnowa siatka, `DangerSubtle` Remove).
   - `docs/subsystems/search-tags-and-media-groups.md` (`460px` Basic+Advanced Tag Editor, 1 Primary CTA w Tags, pasek składni w popoverze wyszukiwania).
   - `docs/development/setup-and-build.md`, `docs/development/testing.md`, `docs/development/linux-packaging.md`.
   - `docs/adr/0085-*.md` i `docs/adr/0086-*.md` (status `Accepted`, aktualne numery linii i linki).
3. **Skille i instrukcje:**
   - `.claude/skills/verify-mediatagger/SKILL.md` (nowe cele E2E: `@control:settings-language-*`, `@control:tag-editor-advanced`, Media Group disclosure, przyciski `<`/`>` w Lightboxie).
   - `CLAUDE.md` i `GEMINI.md` (zaktualizować tabelę planów i opis `docs/design/` — pokazać użytkownikowi diff przed commitem).

**Bramki końcowe:**
- `cargo xtask quality` (locale, rustfmt, clippy, lock:sources, audit, test:tools, test:packaging, test:privacy)
- `cargo xtask test:rust`
- `cargo xtask test:e2e:gpui`
- `cargo xtask privacy:check`
- `git diff --check`
- **Testy ręczne na prawdziwym pulpicie (poza Xvfb):**
  1. Zaokrąglone rogi okna i `client_inset` w Galerii (Row 1) oraz w Split-Pane Ustawień (X11/Wayland z kompozytorem) — brak kwadratowych narożników wystających poza `shape.radius`.
  2. Zmiana systemowego ustawienia *Reduce Motion* i ręczne nadpisanie `System / Reduce / Full` w Appearance.
  3. Płynność skanowania tooltipów (`450ms → 100ms`), `Ctrl+V` wklejania ikony w uproszczonym Tag Editor oraz brak nakładania się paska wideo i Action Rail przy oknie `1024×680` i `< 640px`.

---

## 8. Ryzyka i środki zaradcze

| Ryzyko | Etap | Środek zaradczy |
| --- | --- | --- |
| **Złamanie sandboksa mutantów** przez zmianę ścieżki YAML poza `docs/design` | 1a | D1: `tokens.yaml` trafia od razu do `docs/design/tokens.yaml` (`REPO_INPUTS = ["docs/design"]` pozostaje bez zmian; bez uruchamiania mutantów podczas rozwoju). |
| **Różnice metryk `Inter` (oś `opsz`)** w statycznych instancjach i testach szerokości tekstu | 1b | Odtworzenie `Inter.ttf` z `b887cfc~1`, weryfikacja `gpui:fonts:check` oraz aktualizacja testów szerokości w `tests/process/fonts.rs` i `shell_window.rs`. |
| **Cienie pod półprzezroczystymi elementami** podczas animacji fade (`shadows_beneath`) | 2a, 2b, 3, 4 | W GPUI zawsze usuwać zewnętrzne cienie przy `opacity < 1.0` przez `ui::theme::shadows_beneath`; wszystkie panele (`Tooltip`, `Popover`, `Modal`, `BulkDock`, `ActionRail`) są w 100% nieprzezroczyste w spoczynku. |
| **Niestabilność testów E2E przez nowe animacje** | 2a, 3, 4, 5, 6 | Strukturalne przejścia zawsze wołają `hooks::busy_for(Busy::UiTransition, duration)` (nigdy `Busy::Animation`); po zakończeniu `t == 1.0` zero kolejnych klatek; weryfikacja idle stability w Etapie 7. |
| **Regresja ADR 0069** (strzałki w Lightboxie przestają przełączać zdjęcia po kliknięciu `<`/`>` lub popovera) | 4 | Przyciski `<`/`>` oddają fokus na `dialog_focus`; Delete Popover przywraca fokus przez `ui::layers::release`; dedykowane testy okienne w `tests/lightbox/`. |
| **Prostokątne obcinanie `overflow_hidden` w GPUI** (wystające rogi tła wierszy w kartach lub górnego paska okna) | 3, 5 | Jawne `rounded_t`/`rounded_b(RADII.md)` na skrajnych wierszach kart oraz `rounded_tl`/`rounded_tr(shape.radius)` na górnym pasku Galerii i górnych narożnikach Split-Pane. |
| **Przeliczanie układu sceny wideo/obrazu** przy animowaniu szerokości zadokowanego sidebara Lightboxa | 4 | Nigdy nie animować `width` zadokowanego panelu per klatka: w trybie zadokowanym skok szerokości + fade treści `110ms`; płynny slide wyłącznie w nakładkowej szufladzie `< 768px`. |
| **Rozjechanie 11 plików lokalizacji** przy dużej liczbie nowych tooltipów i etykiet | 2b–6 | `cargo xtask locale:check` jako obowiązkowa bramka na końcu każdego etapu zmieniającego teksty. |

---

## 9. Jak zacząć w nowej sesji

1. Przeczytać ten plan (`docs/plans/design-v3/README.md`) oraz wyłącznie sekcje dokumentów `docs/design-v3/` wskazane dla bieżącego etapu.
2. Pracować na gałęzi `feature/design-v3` (bez git worktree). Sprawdzić [Stan realizacji](#10-stan-realizacji) oraz `git log -n 5`.
3. Decyzje **D1–D13** oznaczone *(Rekomendacja)* są przyjęte w planie — nie pytać ponownie, chyba że użytkownik zgłosi zmianę przed startem etapu.
4. Przed każdą sesją `gpui:control` lub `test:e2e:gpui` sprawdzić brak `artifacts/gpui-control/active.lock`.
5. Po każdym etapie: bramki etapu → `/code-review` (lub `/review-changes`) → `cargo xtask privacy:check` → commit → wpis w [Stanie realizacji](#10-stan-realizacji).

Przykładowe polecenie startowe: *„Zrealizuj Etap 1a planu `docs/plans/design-v3/README.md`.”*

---

## 10. Stan realizacji

Etapy: 1a ☑, 1b ☑, 2a ☑, 2b ☑, 3 ☑, 4 ☑, 5 ☑, 6 ☑, 7 ☑, 8 ☑.

*(Wszystkie etapy 1a–8 oraz poprawki po testach ręcznych na pulpicie zrealizowane i zacommitowane na `feature/design-v3`.)*

- **Etap 1a** (`69872a5`): wypromowano `docs/design/tokens.yaml` (usunięto 4 v2 `design-system-*.md`), wdrożono role Precision Studio v3.1, `Shadows { sm, md, lg }`, `RADII`/`MOTION`/`TYPOGRAPHY`, testy kontrastu AAA/AA, `MotionPreference` (`ui-preferences.json` + `ui::motion::ActiveMotion`/`effective_reduce_motion`), `Busy::UiTransition`, mechaniczną migrację `roles.*` oraz ADR 0085. Bramki: `rust:fmt` PASS, `rust:clippy` PASS, `test:client` PASS (2150/2150), `test:gpui` PASS (929/929, 1 skipped), `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: nazwy rodzin fontów (`Plus Jakarta Sans`/`Sora`) tymczasowo zachowane do Etapu 1b zgodnie z planem; `mutants:sandbox-check` usunięty z planu na polecenie użytkownika (bez mutacji podczas rozwoju); zamknięto 8 znalezisk z wieloagentowego `code-review` (kontrast `ChipTone::Gif`, menu prędkości wideo, tło alertu błędu zapisu/wideo, ikona wyboru Appearance, synchronizacja `docs/`).
- **Etap 1b** (`b859d7c`): przywrócono `Inter.ttf` i `Inter-OFL.txt` z `b887cfc~1`, wygenerowano 5 statycznych instancji (`Inter-{500,600,700}`, `JetBrainsMono-{500,600}`, fontTools 4.69.1, `opsz=14.0`), usunięto `Plus Jakarta Sans` i `Sora` wraz z `fonts::DISPLAY`, zaktualizowano licencje pakietów (`2` OFL, `5` instancji) oraz dodano 5 ikon SVG (`reset-zoom`, `sparkles`, `chevron-left`, `chevron-right`, `check`; `41` ikon / `123` warianty). Bramki: `gpui:fonts:check` PASS, `rust:fmt` PASS, `rust:clippy` PASS, `test:tools` PASS, `test:packaging` PASS (35/35), `test:client` PASS, `test:gpui` PASS, `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: 0 znalezisk w kodzie z `code-review`, poprawiono 2 wpisy dokumentacyjne (`docs/adr/README.md` wiersz `0047`, `docs/development/testing.md` liczba ikon `41`); aktualizacja wersji `fontTools 4.67.0 → 4.69.1` w `CLAUDE.md:90` odłożona do Etapu 8 zgodnie z zasadą przeglądu zmian `CLAUDE.md`/`GEMINI.md`.
- **Etap 2a** (`766e902`): scentralizowano priorytety `deferred` w `ui::layers::priority`, przebudowano wszystkie prymitywy UI na geometrię i ruch v3.1 (`Button` rozmiary `Xs–Lg` + warianty `DangerSubtle`/`DangerSolid`/`GhostActive`/`GhostFavorite`, `SegmentedControl` `110ms` + reduced motion, `Switch` płynny poślizg `110ms`, `Slider` `4px`, `TagChip` `20/24/27/32px`, `TextInput` `is_invalid`, `Modal` `150/110ms` +6px + pasy header/footer, `Alert` `3px` lewy pasek, `Badge` w kliencie, `ProgressBar` pauza przy reduced motion, `OverlayScrollbar` pas `8px`, `ColorPicker` + `QuickSwatches`) oraz dodano prymitywy `Disclosure` (`Busy::UiTransition`, 0 klatek przy reduced motion) i `EmptyState`. Bramki: `rust:fmt` PASS, `rust:clippy` PASS, `test:client` PASS, `test:gpui` PASS (934/934 + 1 skipped), `architecture_boundaries` PASS (14/14), `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: zamknięto wszystkie 8 znalezisk z niezależnego przeglądu GPUI + konwencji (`window.refresh()` w `DisclosureState`, kolejność cieni `ColorPicker`, hover tekstu `SegmentedControl`, `group_hover_color` ikon `Button`, `RingBorder` dla `DisclosureStyle::Flush`, kompensacja 1px obramowania paska `Alert`, synchronizacja `docs/`).
- **Etap 2b** (`3ceffd5`): wdrożono pełną Uniwersalną Architekturę Tooltipów w Opcji A (`TooltipHost` w `ui::layers` na `priority::TOOLTIP`, bez hitboxa, kotwiczony do `Bounds<Pixels>` z auto-flip/clamp przez `place_tooltip`), 3 tiery `TooltipContent`, automat `TooltipWarmup` (`450/100/600/200ms`), zachowane wszystkie 4 zabezpieczenia (`TitleKeeper`, `TooltipPresses` + `live_drag`, `intercept_keystrokes`, `owns_pointer(true)`) i haki ADR 0053, zaktualizowany strażnik `TOOLTIP_SITES` oraz 106 kluczy `tooltips.*` w 11 językach. Bramki: `locale:check` PASS (11 języków), `rust:fmt` PASS, `rust:clippy` PASS, `test:client` PASS, `test:gpui` PASS (39/39 testów tooltipów + cała suita GPUI), `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: zamknięto wszystkie 10 znalezisk z niezależnego przeglądu GPUI + konwencji/lokalizacji (`MouseExitEvent`, ochrona `WaitingFocus` przed ruchem kursora po tle, `Position::Absolute` w `TooltipHostElement::request_layout`, stabilność `live_drag`, `tooltip_cancelled()` przy `WaitingWarm`, synchronizacja `docs/` i `.claude/rules/gpui-port.md`, poprawki tłumaczeń `ko.json`/`ja.json`).
- **Etap 3** (`196b1c6`): wdrożono nowy chrom okna (`Settings | ─ □ ×`, `window_controls_overlay`, zachowane `WindowShape::ROUNDED` z jawnym zaokrągleniem Row 1), dokowany 2-rzędowy pasek Galerii `80px` z całkowitym usunięciem `GridGeometry::cover` i `island::*`, siatkę `1:1` (`8px` promień, dynamiczny gap `6/8/10px`, płyty grup `+4px`, odznaki `GIF`/`VIDEO M:SS`, ciche akcje hover checkbox/ulubione + `RuntimeInput::ToggleAssetFavorite`, `EmptyState` z `NoResults` `Clear filters`), wyszukiwarkę `30px` z `IconName::Close`, `130ms` popoverem (`Busy::UiTransition`) i paskiem składni, `Tag List 500px`, kompaktowy `Bulk Dock` (`36px` 0-sel pigułka → `640px`, `150ms`, `Select all`, `IconName::Sparkles`), tooltipy §6.1–6.3 (`43` pozycje w `TOOLTIP_SITES`), 4 nowe klucze w 11 językach oraz ADR 0086 (częściowo zastępujący ADR 0070). Bramki: `locale:check` PASS, `rust:fmt` PASS, `rust:clippy` PASS, `test:client` PASS, `test:gpui` PASS, `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: zamknięto wszystkie 9 znalezisk z niezależnego przeglądu GPUI + konwencji (poprawka wstawiania `"gN:"` w pasku składni, usunięcie zatrucia `control_pressed` na akcjach hover, kontrast serca ulubionych w trybie Light, `suppress_ancestor_tooltip` dla kafelków grup, pominięcie ukrytych przycisków hover poza hoverem, skrót `Esc` w tooltipie czyszczenia selekcji, synchronizacja `docs/`).
- **Etap 4** (`2dfdffa`): wdrożono Lightbox v3.1 (ciemnia `stage-*`, brak bocznych strzałek, skonsolidowany dolny Action Rail `38px` `[ ‹ 3 / 30 › ]` z ADR 0069 i układem kompaktowym `< 640px`, zintegrowany pasek wideo `88px` nad rezerwacją `72px` z jednym przyciskiem Fullscreen, zakotwiczony `280px` Delete Popover na `LIGHTBOX_POPOVER` bez `locks_sidebar()`, `328px` Inspector Sidebar ze zwijanym Media Group `@control:lightbox-media-group-toggle` i Information na wspólnym `Disclosure`, tooltipy §6.4 / `56` pozycji w `TOOLTIP_SITES`, 11 lokalizacji oraz uzupełnienie ADR 0086). Bramki: `locale:check` PASS, `rust:fmt` PASS, `rust:clippy` PASS, `test:client` PASS, `test:gpui` PASS (177/177 testów Lightboxa + pełna suita GPUI), `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: zamknięto wszystkie 10 znalezisk z niezależnego przeglądu GPUI + konwencji (blokada `<`/`>` przy otwartym potwierdzeniu/usuwaniu, fokus klawiaturowy nagłówków koszyków kategorii, kotwiczenie Delete Popover ponad 1. rzędem kompaktowego raila `< 640px`, wyłączenie interakcji menu prędkości podczas wygaszania `90ms` + brak zbędnego `Busy::UiTransition` w `snap_rate_menu_closed`, Unicode `.to_lowercase()` filtra kategorii, poprawka czeskiej liczby mnogiej `cs.json`, usunięcie nieużywanego klucza `tooltips.mediaGroupToggleHint`, synchronizacja `docs/` i ADR 0086).
- **Etap 5** (`df73a05`): wdrożono Ustawienia Split-Pane v3.1 dla 7 stron poza `Tags` (lewa szyna `232px` z 3 grupami D13 `General/Library/System`, `44px` pasem `← Back to library` i prawym spinnerem `page_busy` + kanwa `740px` z `window_controls_overlay`, `OverlayScrollbar` i przejściem `110ms` / `Busy::UiTransition`; usunięto `settings_header::*`; `Scan` z `DangerSubtle` Remove/Stop, `EmptyState` i `Badge` dla ffmpeg/ffprobe; `Appearance` z dynamicznymi miniaturami aktywnej palety i sekcją `Motion` `System|Reduce|Full`; `Language` jako 2-kolumnowa siatka 11 języków `@control:settings-language-<code>` z nawigacją klawiaturą; `Duplicates` + Resolver `780px` z `IconName::Sparkles`; `Import/Export`; `Danger` z `DangerSolid`; `About` na współdzielonym `Disclosure` bez `disclosure_marker`; tooltipy §6.1/§6.5 w `TOOLTIP_SITES`, 11 lokalizacji, uzupełnienie ADR 0086 i `docs/subsystems/settings-operations.md`). Bramki: `locale:check` PASS, `rust:fmt` PASS, `rust:clippy` PASS, `test:client` PASS, `test:gpui` PASS, `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: zamknięto wszystkie 9 znalezisk z niezależnego przeglądu GPUI + konwencji (usunięcie niezaokrąglonego `.bg()` na korzeniu `SettingsView` + test `WindowShape::ROUNDED`, `.flex_none()` na `settings-back-slot` i `debug_selector` na przycisku Back, nakładka fade zamiast `.opacity()` na potomkach z cieniami + `shadows_beneath` w `SegmentedControl` + `focus_ring` na `roots_card`, wyrównanie odstępu `status_block`, hover ikony w nawigacji, poprawki ADR 0086 i `settings-operations.md`, usunięcie 3 martwych kluczy locale i ujednolicenie tłumaczeń `ja`/`it`/`de`/`fr`/`ru`).
- **Etap 6** (`f9e4685`): wdrożono stronę `Tags` v3.1 (`740px` Split-Pane, 1 Primary CTA `+ New tag`, `+ Add category` jako `Secondary`, `GhostActive` filtry kategorii, szuflada kolorów kategorii na wspólnym `Disclosure`, `DangerSubtle` kosz kategorii, 5-kolumnowa wirtualizowana tabela z `TagChipSize::List 27px`, rozdzielone `EmptyState` dla braku tagów i braku wyników z `Clear filters`) oraz uproszczony jednokolumnowy **Tag Editor `460px`** (`ModalSize::Small`, `max-h: min(82vh, 680px)`, przypięty żywy nagłówek z jednym chipem `27px` + `Badge` + `×`, usunięte panele `EDITOR_PREVIEW_*` i 3-chipowy pasek ikon, Tier 1 Basic z `QuickSwatches` `2×8` i 1-wierszowym well ikony `44px` + `Ctrl+V`, Tier 2 `Advanced` na `Disclosure` `@control:tag-editor-advanced` z `150ms`/`110ms` + `Busy::UiTransition` i `cancel_drag`, zakotwiczony popover `Delete tag` `260px` na `MODAL_POPOVER` ze scrimem, 20 jawnych wpisów w `TOOLTIP_SITES`, pełna pluralizacja CLDR w 11 lokalizacjach, usunięcie starych helperów v2 w `settings/layout.rs`, synchronizacja `docs/` i ADR 0086). Bramki: `locale:check` PASS, `rust:fmt` PASS, `rust:clippy` PASS, `test:client` PASS, `test:gpui` PASS, `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: zamknięto wszystkie 13 znalezisk z niezależnego przeglądu GPUI + konwencji (scrim w popoverze `Delete tag` + natychmiastowy reset przy przełączeniu taga `Belongs here`, woalka `fade_surface` w `Disclosure` eliminująca `shadows_beneath` + zwrot fokusu i `layers::set_inert` przy zwijaniu, `TagChip::truncate(true)` w nagłówku `460px`, `IconButtonKind::DangerSubtle` dla kosza kategorii, obramowanie `Button::leading_dot`, ponowne otwieranie szuflady kolorów w locie, symetryczny obrys ikony `28×28`, reset `body_scroll`, pluralizacja CLDR `deleteMessage` i `tagUsageCount`, zdjęcie zduplikowanego tooltipa z `Default (theme)` oraz poprawki `settings-operations.md` i ADR 0086).
- **Etap 7** (`a04badb`): rozszerzono tablicę `kit` o pionowy scroll z `OverlayScrollbar` (strażnik `("kit.rs", 1, 1)`), pełny katalog prymitywów v3.1 (`Button` wszystkie warianty + `xs/sm/md/lg`, `TagChip` 4 rozmiary z ikoną i negacją, `Disclosure` zwinięty/rozwinięty, statyczny `tooltip::preview_panel` 3 tiery + `mono_overflow`, `EmptyState`, `Badge`, `Alert` z `3px` paskiem, `TextInput` z `invalid`, `Switch`, `Slider`, `SegmentedControl`, `ColorPicker`, 41 ikon, `Modal`) i testy dla 8 motywów + przewijania; zaktualizowano specy E2E (`smoke`, `appearance` z siatką języków i `MotionPreference` + persystencja, `library_edits` z `<`/`>` ADR 0069, Media Group `Disclosure` i Delete Popover przy zwiniętym sidebarze, `tags_v2` z `QuickSwatches` + `Advanced` Disclosure + Delete tag popover `Escape`); podczas inspekcji wizualnej `gpui:control` i wzmacniania asercji wykryto i naprawiono 2 realne błędy UI (`format_tag_count` z brakującym `formattedCount` w nagłówku `TAGGING` Lightboxa oraz wyciek kanału alfa między tagami w `QuickSwatches`/`ColorPicker`, pokryte testami regresyjnymi). Bramki: `locale:check` PASS, `rust:fmt` PASS, `rust:clippy` PASS, `test:tools` PASS (23+9+350), `test:rust` PASS, `test:e2e:gpui` PASS (**62/62 kroków w 10 specach**, `core` + `video`), inspekcja wizualna `gpui:control` + potwierdzenie idle stability (`idle: true`, `busy: []`, 0 klatek w spoczynku, brak `active.lock`), `privacy:check` PASS, `git diff --check` PASS. Odstępstwa/uwagi: `Target::LanguageField` celowo zachowane w `probe.rs` dla spójności z chronionym `xtask/src/gpui_control/{client.rs,input.rs}` (odnotowane w ADR 0086); zamknięto wszystkie 5 uwag `minor` z obu niezależnych recenzji (0 `critical`/`major`).
- **Etap 8 + poprawki z testów na pulpicie** *(commit zamykający gałąź `feature/design-v3`)*: promowano pozostałe pliki `docs/design-v3/{README,components,tooltips,layouts,motion,gpui-handoff}.md` oraz `docs/design-v3/prototypes/` do `docs/design/`, poprawiono rozbieżność #1 w `docs/design/gpui-handoff.md` (pasek wideo nad Action Rail z `72px` odstępu), usunięto przestarzałe v2 `docs/design/mockups/` i pusty `docs/design-v3/`; zaktualizowano komentarze doc w `src-gpui/`, zsynchronizowano strony właścicielskie (`gpui-architecture.md`, `lightbox.md`, `settings-operations.md`, `search-tags-and-media-groups.md`, `setup-and-build.md`, `testing.md`), ADR `0085`/`0086`/`README.md`, skill `verify-mediatagger` (`SKILL.md` + `features/README.md`), `CLAUDE.md` (`fontTools 4.69.1` + wpis `docs/design/README.md`) oraz lokalny `GEMINI.md` *(poza gitem)*. Po testach na prawdziwym pulpicie wdrożono też 7 poprawek UI/animacji z testami regresyjnymi: równy podział 50%/50% ostatniego wiersza siatki `Language`, brak drgania modala `Tag Editor` (inline wskaźnik zapisu w nagłówku), płynne wysuwanie/wsuwanie zadokowanego sidebara Lightboxa (`150ms`/`110ms` nad stałym `328px` panelem + synchronizacja `reduced_motion`), płynny morph rozmiaru `BulkDock` (`0 ↔ ≥1`, `Tags ↔ Group & order`, inline board) z ciągłym cieniem `shadows.lg` przy `opacity = 1.0`, wyjęcie `TagListModal` (i modali `KitView`) z przepływu flex w `SearchBar`, płynną animację wysokości `0 ↔ zmierzona` dla `Scan → Show more/Show less` i współdzielonego `Disclosure` oraz oddzielenie `scrim` + płynną rampę cieni `fading_shadows` w `Modal`/popoverach (`radius - 1px` na `footer_band`). Bramki końcowe: linki Markdown PASS (`135` plików, `0` martwych linków), `quality` PASS (`locale:check` 11 języków, `rust:fmt`, `rust:clippy`, `lock:sources` 700 pakietów, `test:tools` 23+9+xtask, `test:packaging` 35/35, `test:privacy` 12/12), `test:rust` PASS, `test:e2e:gpui` PASS (**62/62 kroków w 10 specach**, `core` + `video`), `privacy:check` PASS, `git diff --check` PASS.
