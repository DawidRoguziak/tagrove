> **Załącznik do [planu](README.md).** Rozpoznanie zrobione na commicie `4eedc47` (gałąź `feature/tags-v2`) przez agenta tylko do odczytu. Numery linii mogą się przesunąć: przed portem sprawdź w źródle (źródło wygrywa).
>
> **Decyzje z README mają pierwszeństwo przed tym tekstem.** W szczególności:
> - crate leży w `src-gpui/xtask/` (nie `src-gpui/crates/xtask/`);
> - komendy mają te same nazwy co skrypty `package.json` (`cargo xtask test:all`, `cargo xtask gpui:control …`), a nie nazwy kebab-case;
> - korzeń repo to bieżący katalog sprawdzony markerami, bez zmiennej ani flagi nadpisującej (żadnego `TAGROVE_XTASK_ROOT`);
> - xtask w runtime nie zależy od crate'ów aplikacji (`media_tagger_client` tylko jako dev-dependency w testach zgodności);
> - strażniki i ich komunikaty przechodzą 1:1, łącznie z tekstowym sprawdzaniem `identity.rs` i `profile.rs`;
> - martwe kroki `gpui` scenariuszy i `timeline-steps.js` są usuwane, nie portowane (decyzja D7);
> - Bun i Biome zostają do etapu 7; warianty „Biome bez Buna” są nieaktualne.

# Plan: usunięcie Bun, Node i JavaScriptu z Tagrove oraz port narzędzi do `cargo xtask`

Zakres: tylko odczyt. Niczego nie edytowałem, nie budowałem i nie uruchamiałem.

Szczegóły modułów JS przeczytało 7 równoległych agentów Explore. Inwentaryzację zrobiłem `git grep` po wzorcu: `\bbun\b|\bBun\b|\bnode\b|\bNode\b|Node\.js|JavaScript|node:test|node:sqlite|package\.json|bun\.lock|bunfig|\.nvmrc|node_modules|[Bb]iome|\.mjs|e2e/|\bnpm\b|\bnpx\b|packageManager|frozen-lockfile`. Wykluczyłem `bun.lock`, samo `e2e/**`, `scripts/*.mjs`, `package.json` i `.claude/workflows/*.js`.

Liczby wystąpień poniżej pochodzą z tego wzorca. Fałszywe trafienia (np. `accesskit::Node`, „JavaScript’s whitespace” w komentarzach semantyki) są wyróżnione osobno.

---

## 0. Fakty wyjściowe

**Ile jest JS.** 12 552 linii w plikach śledzonych:
- `e2e/display.js`, `e2e/fixtures.js` plus testy;
- `e2e/gpui/*.js`: 24 pliki, w tym testy;
- `e2e/gpui/scenarios/*.js`: **32** pliki (nie 34). To tyle samo co `SCENARIOS: [Scenario; 32]` w `src-gpui/crates/media_tagger_client/src/scenario.rs:531` i wpisów w `e2e/gpui/scenarios.json`;
- `e2e/gpui/specs/*.js`: 11 plików;
- `scripts/*.mjs`: 10 plików.

**Pliki ekosystemu JS:**
- `package.json` (40 skryptów, devDependency tylko `@biomejs/biome 2.3.13`);
- `bun.lock` (tylko Biome), `bunfig.toml`, `.nvmrc` (`22.22.0`), `biome.json`;
- `node_modules/`, nieśledzony.

**CI** (`.github/workflows/privacy.yml`) woła tylko `python3` i Gitleaks. Nie wymaga zmian.

**Dockerfile'e** (`Dockerfile.linux`, `Dockerfile.native`, `Dockerfile.flatpak`) nie instalują Node ani Bun. Pakiety już dziś testują brak bun/node (§4b).

**Wersja:**
- `package.json` ma `"version": "0.1.1"`, równe `[workspace.package].version` w `src-gpui/Cargo.toml:6`.
- Pakiety czytają wersję wyłącznie z `src-gpui/Cargo.toml`: `packaging/flatpak/generate.py:33-35`, `packaging/linux/export-native.sh:4`, `packaging/linux/build-appimage.sh:44`.
- `media_tagger_core/Cargo.toml:4` ma własne `version = "0.1.1"` (nie dziedziczy z workspace).


**Zależności już obecne w `src-gpui/Cargo.lock`:**
- regex 1.12.3, serde_json 1.0.151, rusqlite 0.41.1, libc 0.2.189, nix 0.31.3, tempfile 3.27.0, walkdir 2.5.0;
- sha2 0.10.9, hex 0.4.3, getrandom (0.2, 0.3, 0.4), wait-timeout 0.2.1, percent-encoding 2.3.2, time 0.3.47;
- flate2 1.1.9, crc32fast 1.5.1, miniz_oxide 0.8.9, clap 4.5.49, which 8.0.5, toml 0.8/0.9, chrono 0.4.42.

**Zależności, których w locku nie ma:** tokio, ureq, reqwest, signal-hook (jest tylko `signal-hook-registry`), filetime, command-fds, path-clean.

**serde_json** w locku zależy od `indexmap`, więc `preserve_order` jest prawdopodobnie już włączone przez unifikację feature'ów. Do potwierdzenia: `cargo tree --manifest-path src-gpui/Cargo.toml --locked -e features -i serde_json`.

---

## 1. Decyzje do podjęcia przed portem (zapisać w nowym ADR 0082)

Ostatni numer w `docs/adr/` to 0081. Według `docs/adr/README.md` zmiana runtime'u lub toolchainu wymaga ADR-u.

**D1. Położenie crate'u.** `src-gpui/xtask/` (pakiet i binarka `xtask`, `publish = false`), **nie** `src-gpui/crates/`. Powody:
- `crates/` to aplikacja. Skanują ją `release_profile.rs:251+` (`no_source_reads_a_file_the_cutover_removed`), test `REPO_INPUTS` w mutants i lens GPUI w `collect_scope.py`.
- `src-gpui/Cargo.toml:2`: `members` dostaje `"xtask"`.

**D2. Alias.** Plik `/.cargo/config.toml` (korzeń repo) zawiera wyłącznie:
```toml
[alias]
xtask = "run --quiet --locked --manifest-path src-gpui/Cargo.toml -p xtask --"
```
- `--manifest-path` jest względne wobec cwd, więc komenda działa tylko z korzenia repo. To samo zakłada dziś `verify-mediatagger/SKILL.md` („Run from the repository root”).
- Cargo czyta `.cargo/config.toml` także z katalogów nadrzędnych, więc build Flatpaka (`cd src-gpui && cargo build`, `packaging/flatpak/install.sh:14`) zobaczy ten plik. Musi zawierać **tylko** `[alias]`: bez `[build]`, `[target]` i `[env]`.
- Warto dodać test w `packaging/tests/test_packaging.py`, który to pinuje.
- Dziś trzy miejsca twierdzą, że „there is no `.cargo/config.toml`”: ADR 0065:36, `docs/development/setup-and-build.md:16`, `docs/development/testing.md:86`. ADR 0082 musi to odwołać, a dokumentację trzeba poprawić.

**D3. Korzeń projektu.**
- Korzeń to cwd z markerem: istnieją `src-gpui/Cargo.toml`, `rust-toolchain.toml` i `src-gpui/crates/media_tagger_gpui/src/identity.rs`.
- **Bez** nadpisywania przez env lub flagę, bo to osłabiłoby guardy.
- Funkcje biblioteczne przyjmują `root: &Path`.
- Testy procesowe (port `guards.test.js`) uruchamiają `env!("CARGO_BIN_EXE_xtask")` z `cwd` ustawionym na kopię checkoutu w `tempfile`. To odpowiednik dzisiejszego `projectRoot` liczonego z położenia skryptu (`scripts/gpui-build-e2e.mjs:13`).

**D4. Zależności xtask.** Tylko crate'y już obecne w locku: serde, serde_json, regex, rusqlite, libc, nix, sha2, hex, getrandom, wait-timeout, percent-encoding, time, walkdir oraz w dev: tempfile, flate2, crc32fast.
- **Bez tokio.** Kontroler zbudować na wątkach, `std::os::unix::net::UnixListener` i `mpsc`.
- **Bez klienta HTTP.** `locale-generate` woła `curl`.
- **Bez signal-hook.** Zamiast niego `nix::sys::signal` (`SigSet::wait`) i `pthread_sigmask`.
- Każdy nowy pakiet w locku oznacza: `cargo xtask lock-sources`, `cargo audit`, vendoring Flatpaka (`generate.py:58-80` vendoruje cały lock) i notices.

**D5. xtask a `media_tagger_client`.** W runtime xtask nie zależy od `media_tagger_client`, bo ten ciągnie core, SQLite i image, co spowolniłoby każde `cargo xtask`. Jako dev-dependency może zależeć: testy zgodności (seedy, scenariusze, `TIMELINE_GROUP`, kafle) porównują wtedy stałe Rust z Rust zamiast parsować źródła.

**D6. Jedyne źródło wersji** to `src-gpui/Cargo.toml` `[workspace.package].version`. Trzy testy czytające `package.json` trzeba zmienić (§4b).

**D7. Katalog scenariuszy.**
- `e2e/gpui/scenarios/*.js` i `e2e/gpui/scenarios.json` zastępuje jeden plik `src-gpui/xtask/data/scenarios.json`:
  ```json
  { "shell-empty": {"description": "…", "theme": "dark", "seed": "empty"},
    "gallery-timeline": {"description": "…", "theme": "dark", "seed": "timeline", "gpui": [["move","130","460"], …]} }
  ```
- Czytany przez serde z `deny_unknown_fields`. Komunikaty walidacji zostają 1:1.
- Zasada „trzech miejsc” (`.claude/rules/gpui-port.md:24`, `.claude/rules/testing-e2e.md:17`) staje się zasadą dwóch: `SCENARIOS` w `client/src/scenario.rs` i `scenarios.json`.
- Kroki `gpui` są dziś **martwe**: czyta je tylko test, a komenda `scenario` (`gpui-control.js:573-577`) ich nie wykonuje. Rekomendacja: zachować je jako walidowane dane 1:1. Decyzję zapisać w ADR.
- Katalog `e2e/` znika w całości.

**D8. Nazwy komend.** Kebab-case, mapowanie 1:1 (tabela w §2). Argumenty idą bez `--`, bo alias kończy się na `--`. Na przykład `bun run test:e2e:gpui -- --spec x` staje się `cargo xtask test-e2e-gpui --spec x`.

**D9. Biome znika** bez zamiennika (nie ma już JS). `lint` i `format:check` wypadają z `quality`. xtask obejmują `rust-fmt` i `rust-clippy`, bo działają na całym workspace.

**D10. Przejście etapami.** W każdym etapie (§7) wpisy `package.json` przepina się na `cargo xtask …`, więc `bun run quality` działa do końca. Bun, `package.json` i reszta znikają w ostatnim etapie.

**D11. Komunikaty, które muszą się zmienić** razem z testami i dokumentacją:
- `Usage: build-release.mjs`
- `Usage: gpui-gpui-build-e2e.mjs [--release]`
- `usage: node scripts/mutants.mjs …`
- `cargo-mutants is not installed: bun run mutants:install`
- `. Run gpui:control help.`
- `Usage: bun run test:e2e:gpui …`
- `Usage: bun run measure <command>`
- komunikat panic w `src-gpui/crates/media_tagger_gpui/src/identity.rs:82-83` (`(cargo build --release; bun run build:release)`). Testy dopasowują tylko „baked only into a release build”, a w `src-gpui` nie ma innych trafień.

---

## 2. Skrypty `package.json` → `cargo xtask`

| `bun run …` | Dziś (`package.json:13-46`) | `cargo xtask …` | Uwagi |
|---|---|---|---|
| `lint` | `biome lint .` | **usunięty** | nie ma JS |
| `format:check` | `biome format scripts` | **usunięty** | |
| `locale:check` | `node scripts/validate-locales.mjs` | `locale-check` | §5.3 |
| `locale:generate` | `node scripts/generate-locales.mjs` | `locale-generate [--overwrite]` | §5.3, sieć przez `curl` |
| `test:locale-tools` | `node --test scripts/locale-tools.test.mjs` | `test-locale-tools` | `cargo nextest run -p xtask -E 'test(/^locale::/)'` |
| `rust:fmt` | `cargo fmt … --all -- --check` | `rust-fmt` | ten sam argv |
| `rust:clippy` | `cargo clippy … --all-targets --all-features --locked -- -D warnings` | `rust-clippy` | obejmuje xtask |
| `rust:check` | `cargo-dev.mjs check … --all-targets --all-features --locked` | `rust-check` | przez wrapper mold (§5.1) |
| `lock:sources` | `python3 scripts/lock-sources.py` | `lock-sources` | proxy do Pythona |
| `audit:rust` | `cargo audit --file src-gpui/Cargo.lock` | `audit-rust [args…]` | przekazuje dodatkowe argumenty (`run_tools.sh:63` używa `--no-fetch`) |
| `build:release` | `node scripts/build-release.mjs` | `build-release` | §5.1 |
| `build:linux:docker` | `bash scripts/build-linux-docker.sh` | `build-linux-docker [args…]` | proxy |
| `gpui:dev` | `cargo-dev.mjs run … -p media_tagger_gpui` | `gpui-dev [args…]` | mold |
| `gpui:build:e2e` | `node scripts/gpui-build-e2e.mjs` | `gpui-build-e2e [--release]` | §5.1 |
| `gpui:fonts` | `python3 scripts/gpui-font-instances.py` | `gpui-fonts` | proxy |
| `gpui:fonts:check` | `… --check` | `gpui-fonts-check` | proxy |
| `gpui:control` | `node e2e/gpui/gpui-control.js` | `gpui-control <cmd> …` | §5.6-5.8; nowa podkomenda `db` (§5.8) |
| `measure` | `node e2e/gpui/measure.js` | `measure fingerprint\|frames\|memory` | §5.10 |
| `mutants` | `node scripts/mutants.mjs run` | `mutants [opcje]` | §5.4 |
| `mutants:install` | `… install` | `mutants-install` | |
| `mutants:sandbox-check` | `… sandbox-check` | `mutants-sandbox-check` | |
| `test:gpui-tools` | 2× `python3 -m unittest …` oraz `node --test` dla 4 testów skryptów | `test-gpui-tools` | Python bez zmian, testy JS zastępuje `cargo nextest run -p xtask -E 'test(/^(release\|build_e2e\|cargo_dev\|mutants)::/)'` |
| `test:e2e-tools` | `node --test e2e/gpui e2e/display.test.js e2e/fixtures.test.js` | `test-e2e-tools` | `nextest -p xtask` z filtrem modułów `display\|fixtures\|seed\|scenarios\|gpui_control\|session_files\|e2e_runner\|measure` oraz `--test guards` |
| `test:packaging` | `python3 -m unittest discover -s packaging/tests -v` | `test-packaging` | proxy |
| `privacy:check` | `python3 scripts/privacy-check.py` | `privacy-check` | proxy; CI dalej woła Pythona bezpośrednio |
| `test:privacy` | `python3 -m unittest … test_privacy.py` | `test-privacy` | proxy |
| `quality` | łańcuch `&&` | `quality` | kolejno `locale-check`, `test-locale-tools`, `rust-fmt`, `rust-clippy`, `lock-sources`, `audit-rust`, `test-gpui-tools`, `test-e2e-tools`, `test-packaging`, `test-privacy`; stop na pierwszym błędzie, exit code przekazany dalej |
| `test:rust` | `cargo-dev.mjs nextest run … --locked --workspace` | `test-rust` | mold; obejmuje xtask |
| `test:backend` | `… nextest run … -p media_tagger_core` | `test-backend` | |
| `test:backend:integration` | `… test … -p media_tagger_core --test core backend_integration::` | `test-backend-integration` | |
| `test:backend:e2e` | `… --test core backend_e2e::` | `test-backend-e2e` | |
| `test:client` | `… nextest … -p media_tagger_client` | `test-client` | |
| `test:gpui` | `… nextest … -p media_tagger_gpui` | `test-gpui` | |
| `test:e2e:gpui` | `node e2e/gpui/gpui-e2e.js` | `test-e2e-gpui [--tier …\|--spec …] [--list]` | §5.9; zależy od display, uruchamiać seryjnie |
| `test:all` | `quality && test:rust && test:e2e:gpui` | `test-all` | |

`bun install --frozen-lockfile` znika z `CLAUDE.md:80` i `setup-and-build.md:82,179`.

---

## 3. Pliki do usunięcia (ostatni etap)

- `package.json`, `bun.lock`, `bunfig.toml`, `.nvmrc`, `biome.json`.
- `e2e/` w całości: `display.js`, `fixtures.js`, testy i `e2e/gpui/**` łącznie z `scenarios.json`, który przenosi się do `src-gpui/xtask/data/`.
- `scripts/*.mjs`, czyli 10 plików. Pozostają `*.py` i `*.sh`.
- `node_modules/` jest lokalny i nieśledzony; usuwa go użytkownik.
- **Zostają:** `.claude/workflows/*.js` (format Claude Code).

---

## 4. Inwentaryzacja miejsc do zmiany

### 4a. Kod wykonywalny, który woła bun lub node albo zależy od plików JS (zmienia się razem z portem)

| Plik:linia | Co jest | Jak zmienić |
|---|---|---|
| `src-gpui/Cargo.toml:2` | `members` (3 crate'y) | dodać `"xtask"` |
| `Dockerfile.linux:17-24`, `Dockerfile.native:36-43` | kopiują 3 manifesty, robią zaślepki `src/lib.rs` i `cargo fetch --locked` | dodać `COPY src-gpui/xtask/Cargo.toml ./src-gpui/xtask/` i zaślepkę `src-gpui/xtask/src/main.rs` (crate bin). Bez tego `cargo fetch` padnie na brakującym manifeście członka |
| `packaging/flatpak/verify-release.py:10` | `REQUIRED_INPUTS` | dopisać `src-gpui/xtask/Cargo.toml` (członek workspace jest wymagany do buildu) |
| `packaging/linux/notices.py:15-21` | `MANIFESTS` (5 plików) | decyzja: dołączyć manifest xtask albo nie. Vendoring Flatpaka obejmie zależności xtask z locka |
| `.claude/skills/audit/scripts/audit_init.py:33` | `REQUIRED_TOOLS = ["git","bun","node",…]` | **usunąć `bun` i `node`**, bo inaczej `/audit init` padnie bez Bun |
| `.claude/skills/audit/scripts/audit_init.py:139` | `argv.index("bun")` dzieli argv sandboxu z `qa_session.sandbox_argv` | indeksować nowy pierwszy token (`cargo`) |
| `.claude/skills/audit/scripts/qa_session.py:5,44-45,77,199,304` | `bun run app:control start\|stop`, `bun run tauri:build:e2e` (już martwe, Tauri), `BUILD_CACHES=(".cargo",".bun",".cache")` | `cargo xtask gpui-control start\|stop`, `cargo xtask gpui-build-e2e`; z `BUILD_CACHES` usunąć `.bun`. Etapy QA są i tak „unavailable” (`docs/development/audit/README.md:19`) |
| `.claude/skills/audit/scripts/qa_hook.py:164-166` | dopuszcza tylko `bun run app:control …` | dopuścić `cargo xtask gpui-control …` z tym samym `CONTROL_BLOCKED` |
| `.claude/skills/audit/scripts/run_e2e_sweep.py:50-81` | `e2e/specs/*.e2e.js` (Tauri), `bun run test:e2e:tauri` | przepisać na `cargo xtask test-e2e-gpui --list/--spec` albo jawnie oznaczyć jako unavailable |
| `.claude/skills/audit/scripts/run_tools.sh:54-74` | `bun run typecheck`, `vitest` (`bun run test`), `test:app-control`, `test:e2e-build` (wszystkie już nie istnieją), `lint`, `format:check`, `rust:*`, `audit:rust -- --no-fetch`, `locale:*`, `test:backend`, `privacy:check` | zamienić na `cargo xtask …`; martwe wpisy usunąć |
| `.claude/skills/review-changes/scripts/collect_scope.py:25,89-96,150-160` | `LOCKFILES` z `bun.lock`, `TOOLING_LENS_PATHS` (`e2e/**`, `scripts/**`, `package.json`), `category()` | dodać `src-gpui/xtask/**` i `.cargo/**` do lensu tooling. W `category()` sklasyfikować `src-gpui/xtask/` jako `tooling` przed regułą `rust` (dziś wpadłoby do „rust”). `bun.lock` i `package.json` można zostawić (nieszkodliwe) albo usunąć |
| `scripts/privacy-check.py:18` | `LOCAL_DIRECTORIES` zawiera `node_modules` | nieszkodliwe, chroni przed commitem; zostawić albo usunąć (żaden test tego nie pinuje) |
| `.dockerignore:9`, `.gitignore:2` | `node_modules`, `/node_modules/`; w `.gitignore` też `*.tsbuildinfo`, `/coverage/`, `/.nyc_output/`, `.npmrc` | do usunięcia, nieszkodliwe. `.npmrc` może zostać jako strażnik sekretów |
| `src-gpui/crates/media_tagger_gpui/src/identity.rs:82-83` | komunikat panic z `bun run build:release` | `cargo xtask build-release` |
| `src-gpui/crates/media_tagger_gpui/build.rs:1-3`, `src/scenario.rs:1` | komentarze `bun run …` | nowe komendy |
| `src-gpui/crates/media_tagger_client/locales/languages.json:2` | `$comment` wymienia `scripts/locale-contract.mjs` | moduł xtask; pole jest ignorowane przez parsery |
| `src-gpui/.config/mutants.toml:1-5`, `src-gpui/.config/nextest.toml:16` | komentarze `bun run mutants` / `scripts/mutants.mjs` | nowe nazwy |
| `src-gpui/crates/media_tagger_client/src/scenario.rs:2-8,26,37,41,46,59,186,196,359,854,971` | komentarze o `e2e/gpui/*.js` | nowe ścieżki |
| `src-gpui/crates/media_tagger_client/src/probe.rs:49`, `src/i18n/language.rs:156`, `tests/client/i18n_contract.rs:37` | komentarze z nazwami plików JS | nowe ścieżki. W `i18n_contract.rs` dodatkowo rozważyć ASCII-owe `\w` (§5.3) |
| `src-gpui/crates/media_tagger_gpui/assets/fonts/README.md:11,31-32` | `bun run gpui:fonts[:check]`, `test:gpui-tools` | `cargo xtask …` |

### 4b. Testy, które asertują obecność lub brak plików i komend

| Test (plik:linia) | Co asertuje | Co zrobić |
|---|---|---|
| `packaging/tests/test_packaging.py:118-131` `test_the_build_installs_rust_only` | brak `toolchain-{bun,node,npm,BUN_}`, brak `registry.npmjs.org`, `install.sh` bez `'bun '`, `toolchains.json == {rust}` | **zostaje** i dalej przechodzi |
| `packaging/tests/test_packaging.py:387` | notices nie zawierają `bun.lock` | zostaje |
| `packaging/tests/test_packaging.py:405-410` `test_the_release_inputs_are_the_gpui_workspace` | `REQUIRED_INPUTS` bez `bun.lock`, `package.json`, `bunfig.toml` | zostaje; dodać asercję manifestu xtask |
| `packaging/tests/test_packaging.py:455-456` `test_the_package_version_is_the_workspace_version` | **czyta `package.json`** | **zmienić**: porównać `media_tagger_core/Cargo.toml` `version` z `generate.app_version(ROOT)` albo usunąć |
| `src-gpui/crates/media_tagger_client/src/settings/about.rs:193-206` | **czyta `package.json`** i porównuje `version` z `info().version` | usunąć część z `package.json` albo porównać z wersją z `src-gpui/Cargo.toml` (parser linii, jak w `release_profile.rs`) |
| `src-gpui/crates/media_tagger_gpui/tests/process/release_profile.rs:72-91` `the_binary_version_is_the_package_version` | **czyta `package.json`** | przepisać na „wersja core (`crates/media_tagger_core/Cargo.toml`) == `CARGO_PKG_VERSION`” (core ma własną wersję) albo usunąć |
| `release_profile.rs:93-129` `the_one_workspace_holds_the_core_the_client_and_the_adapter` | **dokładnie 3 członków** | dodać `"xtask"` i zmienić nazwę testu |
| `release_profile.rs:190-260` `names_a_removed_file` / `no_source_reads_a_file_the_cutover_removed` | lista usuniętych ścieżek (`node_modules`, `src-tauri/`…) skanowana w `src-gpui/crates` | opcjonalnie dopisać `package.json`, `bun.lock`, `e2e/gpui/`, `.mjs`, po przeniesieniu testów `scenario.rs` |
| `src-gpui/crates/media_tagger_client/src/scenario.rs:1020-1562` | **czyta** `e2e/gpui/scenarios.json`, `e2e/gpui/scenarios/<id>.js` (`js_string_field`), `e2e/gpui/seed.js` (literały, §5.5) | przenieść do testów xtask (dev-dep client) albo przepiąć na `src-gpui/xtask/data/scenarios.json` i stałe `seed.rs` |
| `scripts/mutants.test.mjs:180-210` (przenoszony do Rust) | `REPO_INPUTS` pokrywa każdy plik repo czytany przez crate'y core i client; sanity wymaga `LICENSE` i **`e2e/gpui/seed.js`** | po zmianach about.rs i scenario.rs usunąć z `REPO_INPUTS` (`mutants.mjs:61-68`) wpisy `package.json` i `e2e/gpui`, a w sanity zostawić `LICENSE` |
| `.claude/skills/audit/scripts/test_audit_scripts.py:138-150` `test_batches_reference_existing_files` | każdy glob z `batches.json` trafia w plik | zaktualizować `.claude/skills/audit/references/batches.json:119-122,142,152` (`e2e/*.js`, `e2e/gpui/*.js`, `e2e/gpui/scenarios.json`, `e2e/gpui/scenarios/*.js`, `package.json`, `e2e/gpui/specs/*.js`) na `src-gpui/xtask/**` |
| `test_audit_scripts.py:583,643-665` | `qa_session` kończy się `["bun","run","app:control","start"]`; hook dopuszcza `bun run app:control` i odrzuca `bun x` | zmienić razem z `qa_session.py` i `qa_hook.py` |
| `test_audit_scripts.py:759,792` | `e2e/specs/*.e2e.js` (Tauri, martwe) | razem z `run_e2e_sweep.py` |
| `.claude/skills/review-changes/scripts/test_collect_scope.py:116,165-175` | syntetyczne `scripts/build-release.mjs`, `e2e/gpui/specs/smoke.js` → kategoria `e2e` | przechodzą dalej. Zaktualizować na ścieżki xtask i dodać przypadek `src-gpui/xtask/src/x.rs` → `tooling` |
| Wszystkie `*.test.js` i `*.test.mjs` | — | port na `#[test]` (§6) |

### 4c. Dokumentacja i konfiguracja agentów (przepisać razem z ostatnim etapem; „Source wins over docs”)

| Plik | Liczba | Co tam jest | Jak zmienić |
|---|---|---|---|
| `CLAUDE.md` | 44 | `:11` lista guardów (`scripts/gpui-build-e2e.mjs`, `scripts/build-release.mjs`, `e2e/gpui/gpui-control*.js`); `:13`; `:15` (`bun.lock`, `bun install`); `:17` (mutants: `bwrapArgs`, `scopeArgs`, probe w `scripts/mutants.mjs`); `:31` (`cargo-dev.mjs`); `:35` (stack Bun/Node/Biome); `:56-59` layout; `:80-128` blok Commands; `:135-138` profile; `:155,162` | przepisać sekcje Hard rules (nowe ścieżki guardów xtask i nazwy `bwrap_args`, `scope_args`, `PROBE`), Stack (usunąć linię Bun/Node, dodać xtask), Layout (dodać `src-gpui/xtask/`, usunąć `e2e/`), Commands, Profiles, Skills |
| `README.md` | 1 | `:9` `bun run gpui:dev` | `cargo xtask gpui-dev` |
| `docs/development/testing.md` | 92 | `:3` linki; `:11-35` macierz i tabela „Package scripts”; `:64`; `:86` „no .cargo/config.toml”; `:160,180,194` scenariusze i `seed.js`; `:210,264`; `:273-306` „Scenarios” i „`bun run gpui:control`”; `:308-352` driver i input; `:405-452` probe i `test:e2e:gpui` (**`:441` „49 steps of 9 specs” jest nieaktualne; dziś core ma 55**); `:459-478` pomiary; `:485`; `:508-510`; `:545-568` mutation; `:579-595` | przepisać wymienione sekcje; nagłówki `### \`bun run gpui:control\``, `#### \`bun run test:e2e:gpui\`` zmieniają kotwice (sprawdzić linki do `#gpui-window-driver-and-session-test`) |
| `docs/development/setup-and-build.md` | 41 | `:3` link do `package.json`; `:11` Bun 1.4 i Node ≥22.13 (`node:sqlite`), `.nvmrc`, `packageManager`; `:16` mold przez `cargo-dev.mjs` i „no .cargo/config.toml”; `:79-110` „Install dependencies” i tabela „Package scripts”; `:121,130,132,150,159,161`; `:179-182` checklista; `:193-195` | przepisać sekcje Prerequisites, Install dependencies, Package scripts i Build checklist |
| `docs/architecture/system-overview.md` | 11 | `:126` lock:sources; `:135-138` tabela profili; `:214` lista guardów; `:222-227` testy | nowe komendy i ścieżki guardów |
| `docs/development/localization.md` | 11 | `:3,27,63,71,75,82,98,103,115,116,122` | moduły xtask locale, `cargo xtask locale-*` |
| `docs/development/linux-packaging.md` | 6 (3 realne) | `:42,90,95` `bun run privacy:check`, `test:packaging`, `test:privacy` | `cargo xtask …` albo `python3 …`. `:23` „There is no JavaScript in the application…” zostaje prawdą |
| `docs/frontend/gpui-architecture.md` | 8 (4 realne) | `:183` (`bun run locale:check`), `:259-260` (Node client, `bun run measure memory`; to opis pomiaru z 2026-11-28), `:337` | `:183`, `:337`: nowe komendy. `:259-260`: zostawić jako opis historycznego pomiaru albo dopisać nową nazwę |
| `docs/subsystems/database.md:295`, `data-safety-and-portability.md:216`, `library-query-and-gallery.md:233`, `search-tags-and-media-groups.md:448`, `settings-operations.md:190,216` | 1-2 każdy | ścieżki specs `e2e/gpui/specs/*.js`, `bun run test:*` | nowe ścieżki (`src-gpui/xtask/src/e2e_runner/specs/*.rs`) i komendy. `search-tags…:28,35,46,58` to fałszywe trafienia (semantyka JavaScript) |
| `docs/development/audit/README.md` | 4 | `:18-19`, `:86` (`~/.bun` w bwrap), `:174` (`node --check` dla workflowów) | `:86` usunąć `~/.bun`. `:174`: workflowy zostają JS, ale `node --check` znika z maszyny; przeformułować |
| `docs/development/audit/qa-scenarios.md:20`, `.claude/skills/audit/references/qa-driving.md:6,10,23`, `safety.md:27,32` | | `bun run app:control` (Tauri, już martwe), `--bind ~/.bun` | `cargo xtask gpui-control`; usunąć `~/.bun` |
| `docs/development/tag-save-benchmark.md:83` | 1 | historyczny opis „`bun run test:all` of that time” | zostaje |
| `docs/plans/tags-v2/README.md:176,178`, `docs/plans/tags-v2-ui/README.md:77,121` | 5 | zamknięte plany | zostają jako historyczne (opcjonalnie notka) |
| `.claude/rules/gpui-port.md` | 7 | frontmatter `paths:` `:6,10,11` (`scripts/gpui-build-e2e.mjs`, `scripts/build-release.mjs`, `e2e/gpui/**`); `:18,23,24,26` | `paths` na `src-gpui/xtask/**`; treść poprawić |
| `.claude/rules/testing-e2e.md` | 3 | `:13` guardy w `.mjs/.js`; `:14`; `:17` trzy miejsca scenariusza | nowe ścieżki, dwa miejsca |
| `.claude/rules/localization.md:16` | 1 | `bun run locale:*` | `cargo xtask locale-*` |
| `.claude/agents/review-conventions.md:47-67` | 8 | scenariusze w 3 miejscach, `bun.lock` lub `package.json`, `bun run lock:sources`, lista guardów | przepisać |
| `.claude/agents/review-tooling.md:3,29-50` | 10 | opis lensu: driver `e2e/gpui`, `guards.test.js`, `package.json`, `cargo-dev.mjs`, `validate-locales.mjs` | przepisać na moduły xtask |
| `.claude/agents/review-gpui.md:113` | 1 | `bun run lock:sources` | `cargo xtask lock-sources` |
| `.claude/agents/audit-clerk.md:21`, `qa-refuter.md:19`, `qa-tester.md:22,39` | 4 | `bun run app:control` (martwe) | `cargo xtask gpui-control` przy porcie QA albo zostawić z adnotacją |
| `.claude/skills/verify-mediatagger/SKILL.md` | 44 | `:3` description; `:25-153` wszystkie komendy; **`:140` one-liner `node --input-type=module -e '…import("./e2e/gpui/session-files.js")…queryDb…'`**; `:128,144` | wszystko na `cargo xtask gpui-control …`. `:140` na nową podkomendę `cargo xtask gpui-control db <session> "<sql>"` (§5.8) |
| `.claude/skills/verify-mediatagger/features/README.md:3,8,15` | 3 | ścieżki scenariuszy, komendy | nowe |
| `.claude/skills/review-changes/SKILL.md:14,53,98,108-111,192,210-211` | 9 | `bun run mutants …` (krok 4b parsuje wyjście `--list`), tabela lensów, „Suggested checks” | `cargo xtask mutants …`; zachować prefiksy linii wyjścia (§5.4) |
| `.claude/skills/review-changes/references/signal-bar.md:24-25` | 2 | „Biome”, `bun run locale:check` | usunąć Biome; nowa komenda |
| `.claude/skills/tauri-testing/README.md:9`, `skills/tauri-rust-tests/SKILL.md:54-71`, `skills/tauri-test-strategy/SKILL.md:3,15-28` | 11 | `bun run test:*`, `rust:clippy` | `cargo xtask …` |
| `.claude/skills/deep-review/references/roles-and-runtime.md:30,51` | 2 | `bun run app:control`, `bun run tauri:dev` (martwe) | `cargo xtask gpui-control`, `cargo xtask gpui-dev` |

### 4d. ADR: zostają historyczne

Zaakceptowanych ADR-ów się nie przepisuje.

- **Realne wzmianki o bun, node lub plikach JS:** 0010, 0011, 0023, 0032, 0036, 0047, 0049, 0053, 0059, 0060, 0061, 0063, 0064, 0065, 0073, 0074.
- **Tylko „JavaScript” w sensie historycznej semantyki lub Solid:** 0001, 0002, 0003, 0005, 0009, 0012, 0033, 0034, 0035, 0039, 0041, 0045, 0048, 0050, 0052, 0055, 0072.

Dozwolone są tylko zmiany linii statusu i linków, w konwencji z indeksu `docs/adr/README.md`, np. „Accepted; its commands superseded by [0082]”. Dotyczy to 0065 (teza o braku `.cargo/config.toml`), 0073 i 0074 (`bun run mutants`, `scripts/mutants.mjs`), 0053, 0063 i 0064 (pliki drivera). Nowy wiersz 0082 trafia do indeksu.

### 4e. Fałszywe trafienia (bez zmian)

- `media_tagger_gpui/src/ui/text_input.rs:986-1087`, `tests/views/text_input.rs:1911-1958` (`accesskit::Node`); `src/i18n.rs:64-71`, `control/hooks.rs:25,77`, `ui/layers.rs:29,186` (`node` w innym znaczeniu).
- `tests/lightbox/lightbox_ported.rs:5,1256,1302`, `tests/gallery/gallery_position.rs:939`, `gallery_selection.rs:1205` (historyczne `e2e/gallery-scale`).
- Komentarze „JavaScript’s whitespace” w `search/*.rs` i `utils/tags.rs`.
- `packaging/linux/prepare-source.py:32,67`, `scripts/test_privacy.py:66` (`target-e2e/`).
- `packaging/flatpak/publisher.json`, `linux-packaging.md:7,29`.

---

## 5. Specyfikacja portu (kontrakty, które trzeba zachować 1:1)

### Proponowany układ crate'u
```
src-gpui/xtask/Cargo.toml        [dependencies] wg D4; [dev-dependencies] tempfile, flate2, crc32fast, media_tagger_client (opcjonalnie)
src-gpui/xtask/data/scenarios.json
src/main.rs        dispatch komend z §2 (ręczny parser albo clap z trailing_var_arg/allow_hyphen_values dla proxy)
src/root.rs        korzeń = cwd z markerem (D3)
src/proc.rs        exit_code_of, owned_spawn (setsid), signals (sigmask + wątek sigwait), JS-owe zaokrąglenia
src/cargo_dev.rs  src/release.rs  src/build_e2e.rs  src/locale/{contract,generate}.rs
src/mutants/{consts,sandbox,options,lock,diff,summary,supervise}.rs
src/display.rs  src/fixtures.rs  src/seed/{mod,png,timeline,large}.rs  src/scenarios.rs  src/timeline_steps.rs
src/gpui_control/{consts,request,identity,env,scratch,lock,input,probe_channel,wait,dialog,capture,queue,procs,xvfb,launch,session,client,server}.rs
src/session_files.rs
src/e2e_runner/{cli,spec,registry,select,libmpv,runner,evidence,controller,context,stand_in(cfg test)}.rs + specs/{common,smoke,…}.rs
src/measure/{fingerprint,frames,memory}.rs
tests/guards.rs    port e2e/gpui/guards.test.js (CARGO_BIN_EXE_xtask w kopii checkoutu)
```

### 5.1 `cargo-dev`, `build-release`, `gpui-build-e2e`

Źródła: `scripts/cargo-dev.mjs`, `scripts/build-release.mjs`, `scripts/gpui-build-e2e.mjs` i ich testy.

**cargo-dev** (`cargo-dev.mjs:18-61`):
- Argumenty przechodzą bez parsowania.
- Gdy `TAGROVE_LINKER != "default"` (także `""` i `"mold"`) i `mold` jest na `PATH`, uruchamiane jest `<mold> -run cargo …`. W przeciwnym razie `cargo …`.
- Przy `TAGROVE_LINKER=default` mold w ogóle **nie jest szukany**.
- `find_on_path`: segmenty `PATH` rozdzielone `:`, puste pomijane; plik musi mieć `access(X_OK)` i `stat().is_file()`.
- Kody wyjścia: błąd spawn daje 127 i komunikat `cargo-dev: cannot run <cmd>: <msg>`; sygnał daje `128 + {HUP:1,INT:2,QUIT:3,KILL:9,TERM:15}`, inny sygnał daje 128. Świadomie zachować albo przejść na `128 + sig`; test pinuje tylko SIGINT → 130.
- Tę samą logikę powiela `mutants.mjs:652-654`, tam tylko dla mold spod `/usr/`. Wydzielić wspólną funkcję.

**build-release** (`build-release.mjs:15-81`):
- Bez argumentów. Jakikolwiek argument daje `Usage: …` (D11) zanim ruszy cargo.
- Guardy, kolejno:
  1. `identity.rs` musi zawierać `pub const RELEASE_IDENTIFIER: &str = "com.example.mediatagger";`, inaczej `Refusing release build: identity.rs does not name the release identifier com.example.mediatagger`.
  2. Target `== <root>/src-gpui/target-e2e` albo bez sufiksu `/target` daje `Refusing release build with an unexpected target directory: <dir>`.
- Kroki:
  1. `rm -f src-gpui/target/release/media_tagger_gpui`.
  2. `cargo build --manifest-path <root>/src-gpui/Cargo.toml --locked --release -p media_tagger_gpui` z `cwd=root`, env odziedziczony plus **nadpisane** `CARGO_TARGET_DIR=<root>/src-gpui/target` i `MEDIATAGGER_GPUI_IDENTIFIER=com.example.mediatagger`.
  3. Porażka daje `Release build failed`; brak binarki daje `Release build did not create the binary: <abs>`.
  4. `<bin> --identifier` musi zwrócić (po trim) `com.example.mediatagger`; jeśli nie, binarka jest usuwana, a błąd brzmi `Release build produced a binary for <JSON> instead of com.example.mediatagger`.
- Sukces wypisuje `Release binary for com.example.mediatagger: src-gpui/target/release/media_tagger_gpui`.

**gpui-build-e2e** (`gpui-build-e2e.mjs:13-107`):
- Argumenty: nic albo dokładnie jedno `--release`. Inaczej `Usage …`; odrzucane są m.in. `--release --release` i `release`.
- Guardy czytają **tekst** `profile.rs` i `identity.rs` połączony przez `\n`:
  1. Musi zawierać `"com.example.mediatagger.gpui.e2e"`, a identyfikator musi kończyć się na `.gpui.e2e`. Inaczej `Refusing GPUI E2E build: profile.rs does not allow the isolated identifier com.example.mediatagger.gpui.e2e`.
  2. Musi zawierać `"Tagrove GPUI E2E"`, inaczej `Refusing GPUI E2E build without isolated window title: Tagrove GPUI E2E`.
  3. Target `== src-gpui/target` albo bez sufiksu `/target-e2e` daje `Refusing GPUI E2E build with unsafe target directory: <dir>`.
- Build: `cargo build --manifest-path … --locked -p media_tagger_gpui [--release]`; `--release` **na końcu** (test to pinuje). Env: `CARGO_TARGET_DIR=<root>/src-gpui/target-e2e`, `MEDIATAGGER_GPUI_IDENTIFIER=com.example.mediatagger.gpui.e2e`.
- Usuwana jest tylko binarka wybranego profilu.
- Komunikaty: `GPUI E2E build failed` / `GPUI E2E build did not create the isolated binary: <p>` / `GPUI E2E build produced a binary for <JSON> instead of com.example.mediatagger.gpui.e2e`.
- Publiczne stałe są API dla `gpui-control`: `gpuiE2eTargetDir`, `gpuiE2eBinaryFor(release)`, identyfikator, tytuł.

**Nie wolno** zastępować sprawdzania tekstu `identity.rs` i `profile.rs` przez `#[path]` na stałe Rust, bo guard porównywałby stałą z samą sobą. Kolejność kroków (guard, `rm`, cargo, `--identifier`, usunięcie złej binarki) zostaje.

### 5.2 Fixture binarki w testach

Testy (`build-release.test.mjs:15-61`, `gpui-build-e2e.test.mjs`) kopiują do tymczasowego katalogu prawdziwe `identity.rs` i `profile.rs` oraz fałszywe `bin/cargo` (sh). Fałszywe cargo dopisuje argv do `calls`, a env do `environment`. Sterują nim zmienne `FAIL_CARGO`, `SKIP_BINARY` i `FAKE_IDENTIFIER`.

W Rust testy uruchamiają `CARGO_BIN_EXE_xtask build-release` z `cwd` ustawionym na kopię i `PATH` z fałszywym cargo na początku. Env dziecka ustawiać przez `Command::env`, **nie** przez `std::env::set_var`, bo nextest uruchamia testy równolegle.

### 5.3 Locale

Źródła: `scripts/locale-contract.mjs`, `validate-locales.mjs`, `generate-locales.mjs`, `locale-tools.test.mjs`.

**Stałe i wczytywanie:**
- Katalog `src-gpui/crates/media_tagger_client/locales`, lista języków w `languages.json` (`languages[].code`).
- Lista musi być niepusta i unikalna, a pierwszy kod to `en`. Inaczej: `src-gpui/crates/media_tagger_client/locales/languages.json: languages must be a non-empty list of unique codes starting with en`.
- Pliki `*.json` w katalogu (bez `languages.json`), posortowane, muszą równać się `codes.map(c => c + ".json")`. Inaczej `locale files [...], expected [...]` (kompaktowy JSON).
- Niuans: przy braku pliku JS rzuca ENOENT, zanim pokaże tę różnicę.

**`flatten`:** ścieżki w formie `a.b[0].c`; pusty obiekt lub tablica nie dają liścia.

**`validateLocaleTree`.** Kolejność komunikatów jest kontraktem testu:
1. Dla kluczy canonical, w ich kolejności:
   - `<code>: missing <key>`;
   - `<code>: <key> has type <a>, expected <e>`;
   - `<code>: <key> placeholders <JSON>, expected <JSON>` (posortowane całe tokeny `{{…}}`).
2. Tylko dla kodów innych niż `en`: wartość angielska bez `?`, a wartość lokalna pasuje do `/\?\?|[\p{L}]\?[\p{L}]/u`. Komunikat: `<code>: <key> has a literal "?" inside a word (lost non-ASCII character)`.
3. `<code>: extra <key>`.

`PLACEHOLDER = /\{\{\s*[\w.]+\s*\}\}/g`. W JS bez flagi `u` `\w` oznacza ASCII, więc w Rust pisać `[A-Za-z0-9_.]` (zachowując `\s`). Sukces wypisuje `Locale contract valid for <n> languages.`; błędy idą na stderr połączone `\n` i kończą się exit 1.

**`locale-generate`:**
- Argumenty: tylko `--overwrite` (powtarzalne). Inaczej `Unknown option(s): a, b`.
- Endpoint: `GET https://translate.googleapis.com/translate_a/single?client=gtx&sl=en&dt=t&tl=<enc>&q=<enc>`. Kodowanie jak `encodeURIComponent` (nie koduje tylko `A-Za-z0-9-_.!~*'()`), przez `percent-encoding` z własnym `AsciiSet`.
- Wywołanie przez `curl -sS -L`, bez `--data-urlencode`. Status HTTP sprawdzać osobno.
- Odpowiedź: `payload[0]` musi być tablicą (inaczej `Unexpected translation response format`); wynik to sklejone `chunk[0]`.
- Do 5 prób: `Translation HTTP error <status>`, przerwa `300*attempt` ms, po sukcesie 40 ms. Na końcu `Failed to translate text after retries: <text>\n<err>`. Cache ma klucz `tl\0text`.
- Mapa języków API: `pl, fr, de, it, es, ru, ja, ko, cs` na siebie, `zh` → `zh-CN`. Nieznany kod w Rust powinien być jawnym błędem.
- `REVIEWED_CONFIRM_WORDS`: pl Tak, fr Oui, de Ja, it Sì, es Sí, ru Да, zh 是, ja はい, ko 예, cs Ano. Klucz `lightbox.deleteConfirm.confirmWord` jest zawsze ustawiany na słowo z tej mapy.
- Ochrona tokenów przy tłumaczeniu: placeholder → `__MEDIATAGGER_PLACEHOLDER_<i>__`, `\n` → `__MEDIATAGGER_NEWLINE__`.
- `mergeLocaleTree`: tylko klucze canonical. Istniejący string zostaje, chyba że `overwrite`. Liście inne niż string biorą canonical przy `overwrite` albo różnym typie.
- Zapis tylko przy zmianie (głęboka równość niezależna od kolejności kluczy): `to_string_pretty` + `\n`. Wypisuje `<code>: <n> translated value(s)`. Na końcu walidacja, przy błędzie `Generated locales failed validation:\n…`.

### 5.4 Mutants (krytyczne bezpieczeństwo, ADR 0073)

Źródła: `scripts/mutants.mjs` (683 linie) i `mutants.test.mjs`.

**CLI.** Komendy `sandbox-check`, `install`, `run [opcje]`. Kody wyjścia:

| Kod | Kiedy |
|---|---|
| 64 | błąd użycia |
| 1 | wyjątek; stderr `mutants: <msg>` |
| przekazany | kod cargo-mutants: 0 albo 2 (survivors) |
| 75 | zatrzymanie przez strażnika zasobów lub sygnał |
| 127 | błąd spawn |

**Opcje `run`** (`mutants.mjs:207-257`). Domyślnie `{all:false, base:"main", crates:[], files:[], res:[], jobs:4, list:false, shard:null}`; pusta lista crate'ów oznacza `["core","client"]`.

| Opcja | Walidacja i komunikat |
|---|---|
| `--all`, `--list` | flagi |
| `--base <ref>` | bez walidacji |
| `--file <glob>` | powtarzalna |
| `--re <regex>` | powtarzalna |
| `--shard k/n` | `^(\d+)/(\d+)$`, `k < n`; inaczej `--shard takes k/n with 0 <= k < n` |
| `--jobs` | liczba całkowita 1..=8; inaczej `--jobs takes 1 to 8` |
| `--crate core\|client` | inaczej `--crate takes core or client; the GPUI adapter is out of scope (ADR 0073)` |
| `--in-place` | **zawsze** `--in-place is refused: mutants never touch the working tree (ADR 0073)` |
| inne | `unknown option <a>` |
| wartość brakująca albo zaczynająca się od `--` | `<arg> needs a value` |

**Stałe:**
- `CARGO_MUTANTS_VERSION="27.1.0"`; `CRATES = core → media_tagger_core, client → media_tagger_client` (kolejność ma znaczenie).
- `LIMITS`: memoryMax `16G`, tasksMax 4096, cpuWeight 20, ioWeight 20, tmpBytes 4294967296, minFree 50 GiB, maxScratch 80 GiB, buildJobs 8.
- `SANDBOX`: `/work/src`, `/work/out`, `/work/out/tools`, `/work/out/tmp`, `/work/home`, `/work/cargo`, `/work/rustup`.
- `SYSTEM_DIRS` `/bin /sbin /lib /lib64 /lib32`; `HIDDEN_IN_WORKSPACE` `target target-e2e target-mutants .cargo`.
- `REPO_INPUTS` (`:61-68`) **zmienia się** (§4b).

**`scope_args`** (`:185-205`), dokładnie w tej kolejności:
`--user --scope --quiet --collect --unit tagrove-mutants-<mode>-<pid> -p MemoryMax=16G -p MemorySwapMax=0 -p TasksMax=4096 -p CPUWeight=20 -p IOWeight=20 --`.

Pełne polecenie: `systemd-run <scope> bwrap <bwrap_args> <cmd…>`.

**`bwrap_args`** (`:103-171`), w tej kolejności:
1. `--unshare-all`, `[--share-net tylko install]`, `--die-with-parent --new-session --cap-drop ALL --clearenv --ro-bind /usr /usr`.
2. `SYSTEM_DIRS` według `describe` (semantyka lstat): symlink daje `--symlink <link> <dir>`, katalog daje `--ro-bind`.
3. `--ro-bind /etc /etc`.
4. Tylko install: katalog resolvera spod `/run/` (z `/etc/resolv.conf`).
5. `--proc /proc --dev /dev --size 4294967296 --tmpfs /tmp --dir /work --size 4294967296 --tmpfs /work/home --ro-bind <src-gpui> /work/src`.
6. `--tmpfs /work/src/<hidden>` dla istniejących katalogów (nie symlinków).
7. `--bind <scratch> /work/out` (**jedyny bind rw**).
8. Poza install: `--ro-bind <scratch>/tools /work/out/tools`.
9. Tylko run: `REPO_INPUTS` → `/work/out/tmp/<entry>`.
10. `~/.cargo` i `~/.rustup` (tylko jeśli są katalogami, nie symlinkami) → `/work/cargo`, `/work/rustup`.
11. `--setenv`, w tej kolejności:

    | Zmienna | Wartość |
    |---|---|
    | `PATH` | `/work/out/tools/bin[:/work/cargo/bin]:/usr/local/bin:/usr/bin` |
    | `HOME` | `/work/home` |
    | `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_STATE_HOME`, `XDG_RUNTIME_DIR` | pod `/work/home` |
    | `TMPDIR` | `/work/out/tmp` |
    | `LANG` | `C.UTF-8` |
    | `TERM` | `TERM` albo `dumb` |
    | `CARGO_HOME` | install: `/work/out/install-cargo-home`, inaczej `/work/cargo` |
    | `CARGO_BUILD_JOBS` | `8` |
    | `CARGO_NET_OFFLINE` | `true` (poza install) |
    | `NEXTEST_PROFILE` | `mutants` (poza install) |
    | `RUSTUP_HOME`, `RUSTUP_TOOLCHAIN` | `/work/rustup` i `<channel>`, tylko gdy rustup jest zbindowany |

12. `--chdir /work/src`.

Nigdy `--bind-try` ani `--dev-bind`. Nigdy ro-bind źródeł `$HOME`, repo, `/`, `/home` ani `/run` (poza resolverem w install). `describe` ma być wstrzykiwalny.

**`PROBE`** (`:304-327`) kopiować **bajt w bajt** (raw string). 19 checków w kolejności `PROBE_CHECKS` (`:282-302`):
repo-hidden, home-hidden, profiles-hidden, run-hidden, workspace-read-only, usr-read-only, etc-read-only, toolchain-read-only, tools-read-only, no-network, own-pid-namespace, no-session-bus, no-display, sandbox-home, scratch-writable, tmp-writable, home-writable, cargo-runs, nextest-runs.

`probe_failures` zbiera checki z `PROBE_CHECKS` bez linii `ok <name>`. Przy niepowodzeniu: `the sandbox check failed: <names>|exit <status>`. Sukces wypisuje `mutants: the sandbox holds (19 checks)`.

**Preflight:**
- `bwrap`, `systemd-run` i `systemctl` na PATH, inaczej `missing <a>, <b>: mutants never run without the sandbox`.
- `mkdir -p` dla `scratch`, `tools` i `tmp`.
- `statfs bavail*bsize ≥ 50 GiB`, inaczej `only <x.x> GiB free on the scratch file system (need 50 GiB)`.

**Lock** `src-gpui/target-mutants/active.lock` (biorą go install i run, nie sandbox-check):
- Tworzony z `create_new`, treść `<pid>\n`.
- Przy EEXIST: martwy właściciel (semantyka `parseInt`, `kill(pid,0)`; EPERM oznacza żywego) daje `rm` i druga próba; żywy daje `another mutants run (PID n) holds src-gpui/target-mutants/active.lock`. Po dwóch próbach: `cannot take the mutants lock`.
- Zwalniany w `Drop` tylko wtedy, gdy treść to własny PID. `main` zwraca `ExitCode`, bez `process::exit` przed dropem.

**Przebieg run:**
1. parse, preflight, lock, sandbox-check.
2. Musi istnieć `tools/bin/cargo-mutants`, inaczej komunikat (D11).
3. `rm run/summary.json`.
4. Bez `--all`:
   - `base = git merge-base <base> HEAD`;
   - `git diff --relative=src-gpui <base> -- src-gpui/crates/<crate>/src`;
   - nieśledzone `*.rs`: `git ls-files --others --exclude-standard`, dla każdego `git diff --no-index -- /dev/null <rel>` z `cwd=src-gpui`;
   - zapis `run-input/diff.patch`;
   - pusty diff: `summary.json` z zerami, linia `mutants: no Rust change of core, client against <base>`, exit 0;
   - inaczej linia `mutants: the diff against <base> (<sha10>)`.
5. `rm -rf tmp` i `mkdir tmp`.
6. `cargo mutants --dir /work/src --config /work/src/.config/mutants.toml --output /work/out/run --jobs n` + `--package` + `--file` + `--re` + `--shard` + `[--in-diff /work/out/run-input/diff.patch]` + `[--list]`. Gdy mold leży pod `/usr/`: `mold -run cargo …`.
7. Strażnik co 30 s: free < 50 GiB albo `du -sb scratch` > 80 GiB daje `stop(reason)`.
8. SIGINT i SIGTERM też dają `stop("interrupted")`. `stop` jest idempotentny: stderr `mutants: stopping: <reason>`, `systemctl --user stop <unit>.scope`, SIGTERM do dziecka; kod 75.
9. Bez `--list` zapis `summary.json` (pretty + `\n`), klucze w tej kolejności: `exit_code, mode, base, crates, files, caught, missed, timeout, unviable, survivors[{path,line,column,mutation}], output`.
   - `parse_missed`: regex `^([^:]+):(\d+):(\d+): (.*)$`; ścieżka dostaje prefiks `src-gpui/`.
   - Linie wyjścia: `mutants: caught N, missed N, timeout N, unviable N` oraz, gdy są survivors, `mutants: survivors (no test noticed them), src-gpui/target-mutants/run/mutants.out/missed.txt:` i treść pliku.

**Skill `review-changes` (krok 4b)** parsuje liczbę mutantów z `--list` (progi 400 i 150 w core), kody 0 i 2 oraz `summary.json`. Prefiksy linii zachować.

**26 testów** (`mutants.test.mjs`) przenieść 1:1. Najważniejsze guardy: `:59, :70, :82, :101, :224, :239`. Test pokrycia `REPO_INPUTS` (`:180`) wymaga zmiany sanity (§4b).

### 5.5 Seed, fixtures, display, scenariusze

**`e2e/display.js:17-55`, `assert_private_display(env, proc_root, uid)`.** Kolejność i komunikaty są kontraktem:
1. `DISPLAY` pasuje do `^:(\d+)$`, inaczej `Refusing native capture: DISPLAY <JSON> is not a local :N display.`
2. `== MEDIATAGGER_NATIVE_DISPLAY`, inaczej `… is not MEDIATAGGER_NATIVE_DISPLAY (the run's private display).`
3. `N > 1`, inaczej `Refusing native capture: <d> may be a real desktop.`
4. `XAUTHORITY` absolutne, inaczej `… XAUTHORITY must name the private display's authority file.`
5. W `/proc/<pid>` tego uid jest proces z `basename(argv0) == "Xvfb"`, `argv[1] == display` i (`-auth <authority>` albo `XAUTHORITY=<authority>` w environ). Inaczej `… no Xvfb owned by this user serves <d> with authority <a>.`

**`e2e/fixtures.js`:**
- `copy_png_fixtures(root, prefix, n)`: źródło `packaging/linux/icons/*.png`. **Sortować bajtowo**, bo Node zwraca posortowane nazwy: `128x128, 16x16, 256x256, 32x32, 512x512, 64x64`. Plik `prefix-(i+1).png` to `src[i % len]`.
- Playable media przez ffmpeg (`FFMPEG_PATH` albo `ffmpeg`):
  - GIF: `-hide_banner -loglevel error -f lavfi -i testsrc=size=96x64:rate=8 -t 1 -y <p>.gif`
  - MP4 #1: `… -i testsrc2=size=160x90:rate=24 -t 8 -c:v mpeg4 -q:v 5 -an -y <p>-1.mp4`
  - MP4 #2: to samo plus `-movflags +faststart` przed `-y`.
- Szablon: memo per proces i ścieżka (po porażce wpis jest usuwany, więc kolejna próba ponawia). Szablon `playable*` kopiowany z `create_new` (`COPYFILE_EXCL`), nigdy jako link.

**`e2e/gpui/seed.js`:**
- `SEEDS = [empty, control, duplicates, timeline, startup-roots, broken, tags]`; dodatkowo `large:<n>` z regexem `^large:([1-9][0-9]{0,5})$`, max 100000.
  - Błąd `The large seed holds at most 100000 files: <s>` ma pierwszeństwo przed „Unknown seed”.
  - Inaczej `Unknown seed <JSON>; expected one of … or large:<n>`.
- `CONTROL_SEED_ORDER`: `control-playable.gif, control-1..4.png, control-playable-1.mp4, control-playable-2.mp4`. Mtime = `1577881800 − rank*60`.
- Duplikat `copy/control-1.png` z mtime 1577881380.
- broken: `broken-image.png` = sygnatura PNG + `"this is not a picture "`×8, mtime 1577881320. `broken-later.mp4`: ffmpeg `-f lavfi -i testsrc2=size=64x48:rate=8 -t 1 -c:v mpeg4 -q:v 8 -an -y`, mtime 1577881260.
- timeline: 120 PNG 64×64 (115 z datą, 5 undated). Algorytm w `seed.js:111-191`:
  - lata `[2023, 2022, 2021]`; puste miesiące `2023-08, 2023-03, 2022-10, 2022-05, 2021-12, 2021-07`;
  - liczności cyklicznie `[2,3,4,5,6,3]`;
  - `seconds = UTC(year, month-1, 20-rank, 12)`;
  - undated: `−2635200 − rank*86400`, kolor szary 128.
  - Kolor HSL (`:145-161`): `hue = (mi*137) % 360`, `s = 0.6`, `l = 0.3 + rank*0.08`. Kolejność działań f64 zachować.
- startup-roots: `root-a/root-a-1..3.png`, `root-b/root-b-1..2.png`.
- large: `part-<i/5000:02>/large-<i+1:06>.png`, 8×8, `seconds = 1577881800 − i`, kolor `[i&255, i>>8&255, i>>16&255]`.
- **`plain_png`** (`:227-254`) bajt w bajt: IHDR (8, 2, 0, 0, 0), IDAT = `78 01 | 01 | len LE | !len LE | rows (filtr 0) | adler32 BE`, IEND, CRC-32 0xEDB88320. Rozmiar 1..128.
- **Guardy:** pin, duplicate, broken i replace odmawiają, gdy posortowany `readdir` ≠ `CONTROL_SEED_ORDER` (`Refusing to … that does not hold exactly the control seed: <root>`). `seed_media` odmawia niepustego katalogu (`Refusing to seed a directory that is not empty: <root>`). Odmowa niczego nie zapisuje.
- Czasy przez `File::set_times` (atime = mtime), także ujemne; testy porównują dokładnie.

**Scenariusze** (`e2e/gpui/scenarios.js`):
- Walidacja, w tej kolejności:
  1. `A scenario is an object`
  2. `Unknown scenario fields: …` (np. `tauri`, `steps`)
  3. id: `^[a-z0-9]+(-[a-z0-9]+)*$`, ≤64
  4. id == klucz
  5. `theme ∈ {dark, light}`
  6. `validate_seed`
  7. `gpui` jest listą
  8. kroki: komenda ∈ `move click dblclick modclick press release drag wheel keys type wait`, potem `validate_request`
- `KIT_BOARD = {kit, dark, empty, []}`; `POINTER_HOME = ["720","450"]`.
- Nieznany scenariusz: `Unknown scenario <id>; known: <ids, …|none>`.
- 32 scenariusze z ich theme, seed i gpui: tabela w raporcie agenta seed (kroki timeline = §5.10a). Do przepisania z plików `e2e/gpui/scenarios/*.js` do JSON.

**Testy `client/src/scenario.rs`, które dziś parsują JS** (do przeniesienia lub przepięcia):

| Linie | Co sprawdza |
|---|---|
| `:1047-1072` | id, theme i seed w pliku scenariusza |
| `:1335-1347` | kolejność `.gif < .png < .mp4` w `CONTROL_SEED_ORDER` |
| `:1405-1407` | literał `CONTROL_DUPLICATE_NAME = \`${CONTROL_PNG_PREFIX}-1.png\`` |
| `:1510-1520` | `TIMELINE_GROUP_KEY = "trip"` i `TIMELINE_GROUP_TILES = [1, 2]` |
| `:1531-1553` | dokładna lista `SEEDS` |
| `:1557-1562` | brak `kit` w katalogu |

Dodać brakującą kontrolę: każde id z `SCENARIOS` jest w `scenarios.json`. Dziś robi to tylko JS.

### 5.6 `gpui-control`: wsparcie, czyli walidatory, guardy i wejście

Źródło: `e2e/gpui/gpui-control-support.js`, 1310 linii.

**Stałe:**
- `SCREEN 1440x900x24`, `SCRATCH_PREFIX "media-tagger-gpui-control-"`.
- Zmienne środowiskowe: `MEDIATAGGER_GPUI_SCENARIO_MEDIA`, `MEDIATAGGER_GPUI_FRAME_LOG`, `MEDIATAGGER_E2E_DIALOG_ROOT` (zgodne z `client/src/scenario.rs:197` i `probe.rs:52,65`).
- `DIALOG_PATHS_MAX 8`; lock `artifacts/gpui-control/active.lock`.
- Identyfikatory Tauri: `com.example.mediatagger`, `.dev`, `.e2e`. Oczekiwane: `com.example.mediatagger.gpui.e2e`, tytuł `Tagrove GPUI E2E`.
- Arności `COMMAND_ARITIES` (`:32-54`):

  | Komenda | Arność | Komenda | Arność | Komenda | Arność |
  |---|---|---|---|---|---|
  | `doctor` | 0 | `scenario` | 1 | `restart` | 0-1 |
  | `screenshot` | 0 | `logs` | 0 | `stop` | 0 |
  | `probe` | 0 | `wait` | 1-3 | `dialog` | 1-8 |
  | `locate` | 1 | `halt` | 0 | `move` | 1-2 |
  | `click` | 1-5 | `dblclick` | 1-3 | `modclick` | 3-4 |
  | `press` | 2-3 | `release` | 0-1 | `drag` | 2-7 |
  | `wheel` | 3-4 | `keys` | 1-6 | `type` | 1 |

  Argument to string o długości ≤256 **jednostek UTF-16**.
- Błąd ogólny: `Invalid control command or arguments[ (<detail>)]. Run gpui:control help.` (D11).

**`validate_request`** przyjmuje `serde_json::Value`, bo testy pinują `null`, brak `args` i `args:[42]`. Komenda musi być własnym kluczem tabeli (`__proto__`, `start` i `help` są odrzucane).

**`parse_start_arguments`:**
- `--release`, `--frame-log`, `--scenario <id>`, `--launch-timeout <ms>`; każda flaga raz; `ms` w zakresie 20000..120000.
- Inaczej `(start takes --scenario <id>, --release, --frame-log and --launch-timeout <ms>)`.
- `integer`: `^-?\d{1,6}$` (wiodące zera dozwolone); komunikaty `<name> is a whole number` / `<name> is from <a> to <b>`.

**Guardy tożsamości** (`:183-229, 337-363`):
- `validate_gpui_identity`, kolejno:
  1. identyfikator: `Refusing GPUI control: expected isolated identifier …, received …`
  2. tytuł: `… expected isolated window title Tagrove GPUI E2E, received …`
  3. target: `Refusing GPUI control with unsafe target directory: …`
  4. binarka `target-e2e/{debug|release}/media_tagger_gpui` (release tylko przy `=== true`): `… with a binary outside the E2E target: …`
- `assert_baked_identifier`: `Refusing to launch a binary built for <JSON> instead of com.example.mediatagger.gpui.e2e`.
- `parse_window_properties` (xprop):
  - linia: `^NAME\([A-Z0-9_]+\) = (.*)$`;
  - cytaty: `"((?:[^"\\]|\\.)*)"`;
  - tytuł z `_NET_WM_NAME`, a gdy brak, z `WM_NAME`;
  - `pid` tylko jako `^\d+$`.
- `assert_window_identity`: `Refusing unexpected window title: …` / `Refusing unexpected window class: …` / `Refusing a window of process <p>; the session owns <pid>`.
- `profile_directory`: wyłącznie `<scratch>/data/com.example.mediatagger.gpui.e2e`, inaczej `Refusing unsafe GPUI app data cleanup: <dir>`.

**Środowisko:**
- `assert_private_display_name`: `^:\d+$` i ≠ `:0`/`:1` (porównanie literalne). Inaczej `Refusing: the session display is not a private display.`
- `session_environment` (dokładny obiekt):
  - `base` plus `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_RUNTIME_DIR` = `<s>/{data,config,cache,runtime}`;
  - `DBUS_SESSION_BUS_ADDRESS=unix:path=<s>/runtime/bus`;
  - `XAUTHORITY=<s>/Xauthority`, `DISPLAY`;
  - `LANGUAGE=en`, `LC_ALL=C.UTF-8`, `LANG=C.UTF-8`;
  - `MEDIATAGGER_GPUI_SCENARIO_MEDIA=<s>/media`, `MEDIATAGGER_E2E_DIALOG_ROOT=<s>`;
  - usunięte: `WAYLAND_DISPLAY`, `WAYLAND_SOCKET`, `MEDIATAGGER_GPUI_FRAME_LOG`;
  - frame log tylko absolutny (`Refusing: the frame log path is not absolute.`);
  - scratch absolutny z prefiksem (`Refusing: the session scratch path is not absolute.` / `… is not a GPUI controller root.`).
- `display_environment`: **dokładnie** `PATH`, `DISPLAY`, `MEDIATAGGER_NATIVE_DISPLAY`, `XAUTHORITY`.
- `XTool`: bez funkcji `prove` → `An X tool runner needs its display proof.` Przed każdym wywołaniem `prove(env)` = `assert_private_display`; timeout 15 s.
- `assert_input_display` działa w kliencie i kontrolerze:
  - `Refusing input: the session manifest names no display.`
  - `… <JSON> is not a private display.`
  - `… <d> is the DISPLAY of the invoking environment, not a session's own display.` (DISPLAY bez `\.\d+$`)
  - `… <d> is the Wayland session of the invoking environment.`

**Scratch i lock:**
- `assert_owned_scratch`: `dirname == realpath(tmpdir)`, prefiks, nie symlink, `owner` (bez trim) == id. Inaczej `Refusing unsafe temporary directory cleanup: <root>`.
- `reset_scenario_state`: `rm -rf` profilu i media, potem `mkdir media`.
- `acquire_lock`: `create_new`, treść `{"id":…,"pid":…}`. Przy istniejącym: `A GPUI controller may already own this checkout. Inspect <lock>; do not delete a live lock.`
- `release_lock`: usuwa tylko przy `owner.id == id`.
- `validate_session_id`: `^[a-f0-9]{32}$`, inaczej `Expected a session ID from start.`
- `validate_socket_path`: ≤107 bajtów UTF-8, inaczej `The control socket path is <n> bytes; Linux allows 107. Start with a shorter TMPDIR.`
- `choose_display_number`: 90..=189, inaczej `No free X display between :90 and :189 for the private Xvfb.`

**Wejście, `parse_input` i `xdotool_arguments`** (`:428-829`):
- Przyciski left/middle/right = 1/2/3. Modyfikatory `Shift|Control|Alt` → `shift|ctrl|alt`, bez powtórzeń.
- Aliasy klawiszy: Enter→Return, Esc→Escape, Space→space, Backspace→BackSpace, Arrow*→Left/Right/Up/Down, PageUp→Prior, PageDown→Next, Control/Shift/Alt. Keysym: `^[A-Za-z0-9_]{1,32}$`.
- `type`: 1..256 znaków `[\x20-\x7e]`, tekst po `--`.
- `wheel`: kroki ±1..50, ≠0; dodatnie znaczą w dół (przycisk 5).
- Opcje kliknięcia w dowolnej kolejności: przycisk, modyfikatory, count `^\d$` 1..3, hold `^\d{1,4}$` 0..3000. Powtórzenie: `<kind> is given twice`; nadmiar: `unexpected argument …`.
- argv (`moveTo` = `mousemove --window <id> --sync x y`; `keydown` przed akcją, `keyup` odwrotnie po niej):

  | Akcja | argv xdotool |
  |---|---|
  | click | `[kd] moveTo click --repeat <c> --delay 40 <btn> [ku]` |
  | press | `moveTo mousedown <btn>` |
  | release | `mouseup <btn>` |
  | drag | `[kd] moveTo mousedown <btn> sleep <hold/1000 .3f>`, potem dla 9 punktów `mousemove --window <id> x y sleep 0.030`, na końcu `mouseup <btn> [ku]` |
  | wheel | `[kd] moveTo click --repeat <|s|> --delay 40 <4\|5> [ku]` |
  | keys | `key --delay 12 a+b+c` |
  | type | `type --delay 12 -- <text>` |

- `drag_path`: wektor jednostkowy (przy długości <6 przyjmowane `(1,0)`), pierwszy punkt `round(from + u*6)`, potem 8 kroków. **JS `Math.round`** = `(x+0.5).floor()`.
- `release_arguments` przy błędzie: `keyup` w odwrotnej kolejności, potem `mouseup` dla click, press i drag.
- `input_budget_ms`: 10000 plus pauzy.
- Wyszukiwanie okna: `search --name ^<regex-escaped title>$`; wynik dokładnie jeden id `^\d{1,10}$`, inaczej `Expected one application window, xdotool found <JSON>`. Fokus: `windowfocus --sync <id>`. Wersja: `^xdotool version (\S+)` (m).
- **Cele `@name`:** regex `TARGET_NAME` (`:507-508`), długość ≤160, tylko dla move, click, dblclick i drag. `target_center = floor(x+w/2), floor(y+h/2)` obcięte do ekranu. Złe bounds: `The application located <name> without bounds.`

**Kanał probe z aplikacją** (stdin i stdout aplikacji uruchomionej z `--control`; Rust: `client/src/probe.rs:37-546`, `gpui/src/control/surface.rs`):
- Linia odpowiedzi: `@tagrove-e2e ` + **obiekt** JSON (tablica, null i nie-JSON to zwykły log).
- Splitter: dzieli po `\n`, zdejmuje jedno `\r`.
- **Hello** `{"hello":1,"identifier":…}`:
  - `Unsupported control surface version <v>; expected 1.`
  - `Refusing the control surface of <JSON>; the session runs <id>.`
  - timeout 30 s: `The application did not announce its control surface within 30000 ms.`
- **Żądania**, kolejność kluczy jest kontraktem testów (`#[derive(Serialize)]` na strukturach):
  - `{"id":N,"request":"probe"}`
  - `{"id":N,"request":"idle","timeoutMs":T}`
  - `{"id":N,"request":"dialog","paths":[…]}` albo `{"id":N,"request":"dialog","cancel":true}`
  - `{"id":N,"request":"locate","name":"…"}`
- Budżet odpowiedzi: `(idle ? T : 0) + 5000`. Po nim: `The application did not answer the <kind> request within <b> ms.` Odmowa: `The application refused the request: <error|no reason given>`.
- `close(reason)` odrzuca wszystkie oczekujące żądania.
- `require_idle`: `The application was not idle <what> (waited <n> ms); busy: <a, b|unknown>.`
- Implementacja: synchroniczna maszyna stanów plus wątek czytający stdout i `mpsc::recv_timeout`; testy z fałszywym zegarem przechodzą wtedy 1:1.

**wait i dialog:**
- `parse_wait`:
  - `idle [ms]`: 1..120000, domyślnie 20000;
  - fakt `^[A-Za-z]+(\.([A-Za-z]+|\d{1,3}))*$`, bez segmentów `__proto__|constructor|prototype`; wartość to JSON albo tekst; ms 1..90000, domyślnie 15000; interwał 50 ms.
- Błąd czekania: `<path> did not become <JSON> within <t> ms; it is <JSON|null>.`
- `fact_at` obsługuje `length` tablic i tylko kanoniczne indeksy.
- `fact_equals` przez stringify: w serde liczby porównywać przez `as_f64`.
- `parse_dialog`:
  - `dialog takes cancel, or 1 to 8 paths` / `dialog cancel takes nothing else` / `a dialog path is relative to the session scratch, without . or ..`;
  - rozwinięcie wewnątrz scratch, inaczej `Refusing: a dialog path is outside the session scratch.`

**Zrzuty i stabilizacja:**
- Zrzut: xTool `import -display <d> -window root png:<f>`, potem (bez xTool) `magick identify -format "%# %w %h" <f>`, parsowane jako `^([a-f0-9]{64}) (\d+) (\d+)$`.
- `SettleTracker` (`:402-411`).

**Kolejka komend** (`:1231-1261`):
- `stop` idzie poza kolejką.
- Przed startem zadania: `The session is stopping or stopped; the command was not run.` / `The client disconnected before the command started; it was not run.`
- Porażka nie blokuje kolejki.
- `poll` nie jest używany, ale ma test: przenieść albo usunąć razem z testem.

**Procesy:**
- `owned_spawn`: `setsid` w `pre_exec`; odmowa po `stopping` atomowo z wpisem do `children`.
- `live_group_members`: `/proc/*/stat`, pola po ostatnim `)`; stan ≠ `Z`, pgrp == pid.
- `stop_owned_group`: SIGTERM, potem SIGKILL do `-pid`, za każdym razem 20×100 ms. Na koniec `Owned process group <pid> did not stop; preserving temporary data.`
- **Nigdy po nazwie.**

### 5.7 `gpui-control`: sesja

Źródło: `e2e/gpui/gpui-control.js`, 825 linii.

**Klient:**
- Bez komendy albo `help`: tekst pomocy (`:87-146`) i exit 0.
- Inne komendy:
  1. `validate_session_id`.
  2. `validate_request`.
  3. Odczyt `artifacts/gpui-control/<id>/session.json`; brak pliku daje błąd z nazwą `ENOENT`, który test dopasowuje.
  4. `stop` na sesji ze statusem `stopped` wypisuje kompaktowe `{"status":"stopped","evidence":"…"}` i exit 0.
  5. Dla komend wejścia `assert_input_display` przed połączeniem.
  6. Gniazdo unix z `manifest.socket`: wysyłany `{"command","args"}\n`, odbiór do EOF. Wynik `{ok, value|error}`, gdzie `value` jest wypisywane jako pretty JSON.
- Błędy połączenia:
  - `The controller for <id> is not reachable (<ENOENT|ECONNREFUSED>); it may have exited. Inspect <evidenceRoot>/<id>/session.json and the checkout lock. Never delete a lock because a client cannot connect.`
  - `Control command timed out` (180 s), `Controller closed without a response`.
- Błąd wypisywany jest jako `String(error)`, czyli z prefiksem `Error: `, i daje exit 1.
- Nazwy errno (ENOENT, EEXIST, ECONNREFUSED) trzeba w Rust mapować z `ErrorKind` lub `raw_os_error`.

**`start`.** Kolejność jest krytyczna: wszystkie guardy przed lockiem i buildem.
1. Ścieżka binarki.
2. Guard tekstu `profile.rs` i `identity.rs` (§5.1).
3. `validate_gpui_identity`.
4. Wczytanie katalogu scenariuszy i `require_scenario`.
5. `mkdir -p artifacts/gpui-control`.
6. id = 16 losowych bajtów w hex.
7. **Lock.**
8. Handlery SIGHUP, SIGINT i SIGTERM wołają `exit_after_cleanup(129/130/143)`.
9. Evidence 0700; `scratch = mkdtemp(realpath(tmpdir)/media-tagger-gpui-control-)`; `owner` (0600, bez `\n`); manifest; katalogi `data`, `config`, `cache`, `media`, `runtime` (0700).
10. Sprawdzenie narzędzi: `Xvfb -help`, `xauth -V`, `xprop -version`, `xdotool version`, `import -version`, `magick -version`, `<ffmpeg> -version`.
11. stdout `BUILD <id>; output: <evidence>/process.log`.
12. Build jako owned child wywołujący logikę §5.1 (dziś `bun run gpui:build:e2e`).
13. `<bin> --identifier`, potem `assert_baked_identifier`.
14. Xvfb:
    - `xauth -f <s>/Xauthority add :N MIT-MAGIC-COOKIE-1 <hex16>`;
    - `Xvfb :N -displayfd 3 -screen 0 1440x900x24 -nolisten tcp -auth <s>/Xauthority -noreset` (fd 3 przez `pipe` i `dup2` w `pre_exec`);
    - gotowość `^\d+\n$` w 15 s (`Xvfb readiness timed out` / `Xvfb exited before readiness`);
    - do 10 numerów; numer zajęty, gdy istnieje `/tmp/.X11-unix/X<n>` albo `/tmp/.X<n>-lock`.
15. `launch`.
16. Status `ready`, `listen` na gnieździe z chmod 0600, monitor Xvfb co 1 s.
17. stdout `READY <kompaktowy JSON doctor>`. Parsuje to `controller` (§5.9) i Python w audycie.

**`launch`:**
- Bez `keep`: reset profilu i seed (szablon w `<s>/seed-template`).
- `frames-NN.log` przy `--frame-log`.
- **`begin_launch`, kolejność pinowana:** `xdotool mousemove 720 450`, potem baseline zrzutu, dopiero potem spawn aplikacji. Test `gpui-launch.test.js:167-182` czyta źródło regexem; w Rust zapewnić to strukturą (jedyna droga do spawnu prowadzi przez `begin_launch(spawn: impl FnOnce)`).
- Spawn `<bin> --control [--scenario <id>]` ze stdio `[pipe, pipe, log]`.
- Okno: deadline 30 s, sprawdzanie co 100 ms, potem `assert_window_identity`.
- hello, potem `idle`, potem pętla settle (20 s, co 200 ms) i usunięcie `settle.png`.
- `manifest.launch = {windowMs, helloMs, idleMs, settledMs, spawnedAt, frames, frameLog, release}`; znaczniki czasu muszą rosnąć, inaczej `The launch marks are not in order: …`.

**Komendy kontrolera** (`:563-646`):

| Komenda | Wynik |
|---|---|
| `stop` | `{status:"stopped", evidence}` |
| `logs` | ostatnie 24000 znaków UTF-16 `process.log` |
| `scenario` | `{command, status:"ok", ...doctor}` |
| `halt` | `{command, status:"halted", dataDir}`; `appPid = null` |
| `restart [ms]` | jak `scenario` |
| `doctor` | `+ xdotool:<ver>` |
| `probe` | `{idle, busy, snapshot}` |
| `wait` | patrz §5.6 |
| `dialog` | `{command, queued}` |
| `locate` | `{command, name, bounds, center}` |
| wejście | `{command, [targets], idle, waitedMs, snapshot}` |
| `screenshot` | `screen-NNNN.png` → `{file, signature, width, height, scenario, state}` |

Komunikaty `doctor`:
- `The owned Xvfb exited`
- `The application is not running; see <ev>/process.log. restart or scenario <id> starts it again.`
- `No window titled Tagrove GPUI E2E on <d>`
- `The application did not open its profile in <dataDir>`
- `xdotool is not available (…); input commands cannot run.`

Przebieg komendy wejścia: rozwinięcie celów `@` przez `locate`, potem `assert_input_display`, potem `window_id`. Przy pierwszym wejściu po starcie `windowfocus` i `require_idle("after its window was activated")`. Następnie xdotool z budżetem; przy błędzie release, potem `xdotool failed for <cmd>: …`; na koniec `require_idle("after <cmd>")`.

**Pliki i cleanup:**
- `actions.jsonl` (`:241-245`): fazy `before`, `after`, error oraz `startup`; `time` jako ISO.
- `cleanup` (memo):
  1. stop monitora i serwera;
  2. `stop_owned_group` w odwrotnej kolejności. Jakikolwiek błąd: **scratch i lock zostają**, błąd jest rzucany;
  3. `remove_owned_scratch`;
  4. `status:"stopped"`;
  5. `release_lock`.
- Kody wyjścia: 0 (help, sukces, `start` zakończony przez `stop`), 1 (błąd, śmierć Xvfb, zniknięcie launchera), 129/130/143 (sygnał; test oczekuje 143).
- **Zastępstwo IPC Node** (`:657-664`, `disconnect`): ukryty tryb `--exit-with-stdin`, w którym launcher daje stdin jako pipe, a EOF na stdin oznacza `exit_after_cleanup(1)`. Domyślnie (z terminala) tryb jest wyłączony.

### 5.8 `session_files` i nowa podkomenda `db`

Źródło: `e2e/gpui/session-files.js`.

**`session_roots`**, kolejno, z prefiksem `Refusing a session file: `:
1. status `stopped`
2. scratch nie jest absolutny
3. `dirname != realpath(tmpdir)` albo brak prefiksu
4. scratch jest symlinkiem
5. brak pliku `owner` albo inna wartość
6. `media` różne od `<s>/media`
7. `appData` różne od `profile_directory`

**`media_path(rel)`:**
- `rel` niepuste, bez NUL i nie absolutne.
- `resolve` leksykalny **i** realpath najbliższego istniejącego przodka muszą leżeć wewnątrz scratch.
- Zabronione pliki sterujące w samym scratch: `owner`, `control.sock`, `Xauthority`.
- `../stash/x` jest dozwolone.
- Potrzebna własna leksykalna normalizacja `resolve` i `relative`.

**Operacje na plikach:**
- `copy_media`: źródło musi być zwykłym plikiem; bez `overwrite` → `create_new`.
- `corrupt_media`: komunikaty `below the size`, `past the end`, `offset and length are whole numbers, length at least 1.`
- `touch_media`: `the time is a number of seconds.`
- `seed_session_media`: tylko `large:<n>`.
- `thumbnail_file_count`: `*.jpg` bez `*.tmp.jpg`.

**`read_db` / `query_db`:**
- Odmowa, gdy `appPid` żyje: `the application (pid N) is running; read the database only once it has stopped.` Przy `pid ≤ 0` też odmawiać.
- `media.db` musi być zwykłym plikiem.
- `rusqlite` z `SQLITE_OPEN_READ_ONLY`; wiersze jako `Map<String, Value>`.

**Nowe:** `cargo xtask gpui-control db <session> "<sql>"` zastępuje one-liner z `verify-mediatagger/SKILL.md:140`. Te same guardy, wypisuje pretty JSON.

### 5.9 Runner `test-e2e-gpui` i controller

Źródła: `e2e/gpui/gpui-e2e.js`, `gpui-e2e-support.js`, `controller.js`, `controller-support.js`.

**CLI:**
- `--list` (raz), `--tier core|video|scale|all` (raz), `--spec <name>` (powtarzalne, duplikaty po cichu pomijane).
- `--tier` razem z `--spec` daje `--tier and --spec do not go together. <usage>`.
- Inne argumenty: `Unknown arguments <JSON array>. <usage>`.
- Nazwa speca: `^[a-z0-9]+(-[a-z0-9]+)*$`, ≤64, inaczej `Invalid spec name "<v>": lower-case words joined by hyphens.`

**Przebieg:**
1. Wczytanie i walidacja specs (zawsze).
2. `--list` wypisuje `name tier scenario` i `  i step`, **bez locka i bez gate'ów**.
3. **Guard locka:** `Refusing to run the GPUI session test: artifacts/gpui-control/active.lock exists: a gpui:control session owns this checkout. Stop it first; never delete a live lock.`
4. Gate'y:
   - video wymaga libmpv (`ldconfig -p` w `ldconfig`, `/sbin/…`, `/usr/sbin/…`, regex `^\s*libmpv\.so(\.\d+)*\s` (m); fallback: pliki `{/usr/lib,/usr/lib64,/usr/lib/x86_64-linux-gnu,/usr/local/lib}/libmpv.so.{2,1}`);
   - scale wymaga `MEDIATAGGER_E2E_SCALE == "1"` dokładnie.
   - Jawny wybór, którego nic nie może uruchomić: `Refusing to run the GPUI session test: nothing of the chosen specs can run here: …`
5. Controller startuje `gpui-control start --scenario <first>`, a gdy wszystkie specs są w tierze scale, dodatkowo `--release --frame-log --launch-timeout 120000`.
6. Kolejność: tier, `smoke` jako pierwszy, potem nazwa. Przełączenie `scenario` wysyłane, gdy spec nie jest pierwszy albo scenariusz jest inny.

**Wyjście (TAP-podobne):**
- `ok N - spec: step (ms ms)` / `not ok …` z liniami `  # <err>`, `  # evidence: …`, `  # no evidence: …`.
- `# skipped spec …`, `# skipped: spec: step`.
- Podsumowanie: `# P/T steps of K specs passed in X ms[; failed specs: …]; session <rel>`.

**Evidence:** `failed[-<spec>]-NN-<slug>.{png,log,json}`. Slug: lowercase, `[^a-z0-9]+` → `-`, przycięte, potem `slice(0,60)` **bez** ponownego przycinania; puste → `step`. NN=00 dla nieudanego przełączenia scenariusza. `.json` = `{spec, step, error, [screenshotError, logsError], snapshot}`.

**Controller:**
- READY w 45 min; komenda: proces klienta z timeoutem 200 s i limitem 16 MiB wyjścia.
- Format błędu komendy: `gpui <name> <args> failed: <stderr|msg>`.
- stop: `stop`, potem po 5 s SIGTERM **tylko do PID-u**, potem 90 s czekania. Komunikat: `gpui controller <pid> did not stop within 90000 ms; inspect its lock and session before any manual recovery.`
- Linie: `READY {json}` z `id` `^[a-f0-9]{32}$`, `BUILD <id>;`.
- Sygnały runnera: stop sesji, potem exit 129/130/143. Sesja nigdy nie przeżywa runnera.

**Specs w Rust:**
- Statyczny rejestr zamiast `import()`. Krok: `fn(&mut dyn Command, &mut Context) -> anyhow::Result<()>`.
- Asercje zwracają `Err` zamiast panikować, bo inaczej evidence nie zostanie zebrane.
- `trait Command` pozwala uruchomić smoke na atrapie (`gpui-e2e-support.test.js:47-162`) z trybami `searchNeverApplies`, `noTooltip`, `idleBeforeTheNextTooltip`.

### 5.10 Specs, measure i timeline

**(a) `timeline-steps`** (`e2e/gpui/timeline-steps.js`):
- `RAIL {left:1406, width:10, top:4, height:892}`, `HOVER_POINT ["1411","363"]`.
- Miesiące: hover `August 2022`, pierwszy `December 2023`.
- `PARK [["move","130","460"],["move","247","460"]]`.
- `REST` = PARK + `wait gallery.timeline.focused false`.
- `HOVER` = `move 1411 363` + `wait gallery.timeline.label "August 2022"`.
- `FOCUS` = 14× `keys Tab` + `wait focused true` + PARK + `wait focused true` + `wait label "December 2023"`.

**(b) Specs:** 11 specs, 55 kroków w core. Pełne kroki, asercje i SQL są w raporcie agenta „specs”. Do przepisania: `e2e/gpui/specs/*.js`. Każda nazwa kroku zostaje dosłownie, bo jest w TAP, evidence i `--list`.

SQL, które trzeba skopiować dosłownie:
- `groups.js:12-13`
- `library-edits.js:149-152`
- `startup.js` (`SELECT path, kind FROM assets ORDER BY path`; `SELECT path, auto_scan_on_startup AS auto FROM scan_roots ORDER BY path`)
- `tags-v2.js:70-97` (6 zapytań)

Procesy zewnętrzne specs:
- `video.js:110-116`: ffmpeg z `sine=frequency=440:sample_rate=48000 -t 60 -c:v mpeg4 -q:v 8 -c:a aac -b:a 64k -shortest`;
- `ffprobe -v error -show_entries stream=codec_type -of csv=p=0`;
- `magick <f> -crop WxH+X+Y -depth 8 rgba:-`.

Wyniki scale: `artifacts/gpui-e2e/scale/<ISO z [:.]→->/<case>.json`. Zmienne `MEDIATAGGER_E2E_SCALE_FILES` (50000..100000) i `MEDIATAGGER_E2E_PERF_STRICT=1`.

**(c) Measure** (`e2e/gpui/measure.js`, `measure-support.js`):
- Liczby całkowite akceptowane jako `^\d{1,15}$`, inaczej `<name> must be a whole number\n<help>`.
- **fingerprint:**
  - linie `l|f\t<rel>\t<size>\t<mtimeNs>`;
  - sortowanie jak w JS po jednostkach UTF-16;
  - sha256 z `line + "\n"`;
  - wynik `{files, bytes: <string>, sha256}`;
  - DFS bez wchodzenia w symlinki.
- **frames:**
  - linia logu `^(\d+) (\d+) (\d+)$`; ucięta ostatnia linia jest pomijana, inaczej `Line N of the frame log is not a frame: <JSON>`;
  - percentyl nearest-rank;
  - zaokrąglenia jak JS `toFixed` (remisy w górę); liczby całkowite wypisywać bez `.0`;
  - wynik `{frames, spanMs, tookMs{mean,p50,p95,p99,max}, over(>16.7), intervalMs}`.
- **memory:** drzewo procesów z `/proc`:
  - pola `VmRSS, VmHWM, RssAnon, RssFile, RssShmem, VmSwap` oraz `Pss` z `smaps_rollup`;
  - sumy `totalRssKb` i `totalPssKb`;
  - PID-y sortować numerycznie.

---

## 6. Testy JS → Rust

| Test JS | Rodzaj | Cel w Rust |
|---|---|---|
| `scripts/build-release.test.mjs` (5), `gpui-build-e2e.test.mjs` (6), `cargo-dev.test.mjs` (7) | procesowe z fałszywym cargo / jednostkowe | `xtask::release::tests`, `build_e2e::tests`, `cargo_dev::tests`. Test `node -e` z czasem zastąpić odpowiednikiem bez Node |
| `scripts/locale-tools.test.mjs` (5) | jednostkowe | `locale::tests` |
| `scripts/mutants.test.mjs` (26) | jednostkowe plus 3 czytające repo | `mutants::tests` |
| `e2e/display.test.js` (2) | fałszywe `/proc` | `display::tests` |
| `e2e/fixtures.test.js` (2) | ffmpeg i ffprobe | `fixtures::tests` (bez cichego pomijania przy braku ffmpeg) |
| `e2e/gpui/seed.test.js` (~20) | F/FF (pliki tymczasowe, ffmpeg) | `seed::tests`; PNG weryfikowane przez flate2 i crc32fast |
| `e2e/gpui/scenarios.test.js` (9) | repo i jednostkowe | `scenarios::tests`, z rejestrem JSON i `SCENARIOS` przez dev-dep client |
| `gpui-control-support.test.js` (~18), `gpui-input.test.js` (~30), `gpui-launch.test.js` (7), `session-support.test.js` (7), `controller-support.test.js` (3) | jednostkowe, fałszywy zegar, prawdziwe `/proc` | `gpui_control::*::tests`, `e2e_runner::controller::tests` |
| `session-files.test.js` (8) | pliki tymczasowe | `session_files::tests` (EEXIST jako `ErrorKind::AlreadyExists`) |
| `gpui-e2e-support.test.js` (17) | jednostkowe, atrapa okna, repo | `e2e_runner::tests`; komunikat `/7 !== 0/` z asercji Node zastąpić własnym formatem |
| `measure-support.test.js` (9) | pliki tymczasowe | `measure::tests` |
| **`e2e/gpui/guards.test.js`** (9 + 4 warianty) | procesowe w kopii checkoutu z atrapami narzędzi | `src-gpui/xtask/tests/guards.rs` (szczegóły pod tabelą) |

**Zakres `tests/guards.rs`:**
- drugi start odrzucony, lock nietknięty;
- SIGTERM w trakcie Xvfb daje 143, bez drugiego Xvfb, bez scratch i locka, `status:"stopped"`;
- runner przy locku odmawia;
- `--list` i `--headed`;
- guardy wejścia (`:97` i `:97.0`, Wayland, brak display, `:0`, `:1`, `host:97`);
- nieznany scenariusz;
- tożsamość: zamiast edytować `.mjs` edytować `identity.rs` i `profile.rs` w kopii. Przypadki „target dir” i „binary outside” przechodzą do testów jednostkowych `validate_gpui_identity`;
- `Expected a session ID`, `Invalid control command`, ENOENT, `help` daje 0.

---

## 7. Kolejność etapów

Każdy etap zamyka weryfikacja i osobny commit, zgodnie z pamięcią projektu.

**Etap 0: szkielet.**
- ADR 0082 (D1-D11) i wiersz w indeksie ADR.
- `src-gpui/xtask` z proxy wszystkich komend z §2, które nie wymagają portu: `rust-*`, `test-*` przez cargo-dev, `lock-sources`, `audit-rust`, `privacy-*`, `gpui-fonts*`, `test-packaging`, `build-linux-docker`, `quality`, `test-all`.
- `/.cargo/config.toml`, `members`, Dockerfile'e, `verify-release.py`, `release_profile.rs` (members), zmiana źródła wersji (3 testy z §4b).
- W `package.json` przepiąć odpowiednie wpisy na `cargo xtask`.
- Bramki: `cargo xtask rust-fmt`, `rust-clippy`, `test-rust`, `test-packaging`, `lock-sources`, `cargo tree -p media_tagger_core -e normal` bez zmian.

**Etap 1:** `build-release`, `gpui-build-e2e`, `cargo-dev`. Testy jak w §6; `rust-check` i `gpui-dev` przez wrapper mold.

**Etap 2:** `locale-check`, `locale-generate`, `test-locale-tools`. Bramka: `cargo xtask locale-check` daje „valid for 11 languages”.

**Etap 3:** `mutants*` (26 testów). Bramki: `cargo xtask mutants-sandbox-check` i `cargo xtask mutants --list`. Skill `review-changes` 4b przepiąć w tym samym commicie.

**Etap 4:** display, fixtures, seed, scenariusze (`data/scenarios.json`). Przeniesienie testów `client/src/scenario.rs`; aktualizacja `REPO_INPUTS` i jego testu.

**Etap 5:** `gpui-control` (§5.6-5.8) z podkomendą `db` i `tests/guards.rs`. Przepiąć `package.json` `gpui:control`.
- Weryfikacja zależna od display, wyłącznie seryjnie i tylko gdy nie istnieje `artifacts/gpui-control/active.lock`: `cargo xtask gpui-control start --scenario gallery-default`, `doctor`, `screenshot`, `stop`.

**Etap 6:** runner `test-e2e-gpui`, controller, measure, 11 specs.
- Bramki: `cargo xtask test-e2e-gpui --list` (bez display), potem `cargo xtask test-e2e-gpui` (core i video), uruchamiane seryjnie.

**Etap 7: sprzątanie.**
- Usunięcie plików z §3.
- Wszystkie zmiany z §4a, §4b i §4c.
- Skrypty audytu (`audit_init.py`, `qa_*`, `run_tools.sh`, `run_e2e_sweep.py`, `batches.json`) z ich testami: `python3 -m unittest` w `.claude/skills/audit/scripts` i `review-changes/scripts`.
- Bramki: `cargo xtask quality`, `cargo xtask test-all`, `git grep -nE '\bbun\b|node --test|\.mjs|package\.json'`, który powinien zwrócić tylko ADR-y, plany i fałszywe trafienia z §4e, oraz `git diff --check`.

---

## 8. Pułapki semantyki JS → Rust (zbiorczo)

1. **`Math.round`.** W JS .5 zaokrągla się w stronę +∞, a `f64::round` od zera. Dotyczy `drag_path`, `bring_into_view` w `scale` i liczb ujemnych. Użyć `(x+0.5).floor()`.
2. **`toFixed`** rozstrzyga remisy w górę (0.125 → "0.13"). Liczby całkowite w JSON wypisywać bez `.0`.
3. **Regexy.** W crate `regex` `\d`, `\w` i `\s` są unikodowe, w JS (bez flagi `u`) ASCII. Pisać `[0-9]` i `[A-Za-z0-9_]`.
4. **Długości.** `.length` i `.slice` liczą jednostki UTF-16 (limit 256 argumentu, 24000 znaków logów), więc `encode_utf16().count()`.
5. **`path.resolve` i `path.relative` są leksykalne.** Napisać własne; od nich zależą guardy dialogu, `media_path` i `profile_directory`.
6. **`readdir` w Node zwraca posortowane nazwy** (ikony do seedów, katalog, wynik). Sortować bajtowo.
7. **Kolejność kluczy JSON.** Żądania probe i manifest przez `#[derive(Serialize)]`; `summary.json` w ustalonej kolejności. Równość faktów przez porównanie liczb jako f64.
8. **`os.tmpdir()`** czyta `TMPDIR`, `TMP`, `TEMP`, potem `/tmp`; `env::temp_dir()` tylko `TMPDIR`. Ujednolicić.
9. **Nazwy errno w komunikatach** (ENOENT, EEXIST, ECONNREFUSED) są dopasowywane w testach. Mapować `ErrorKind` lub `raw_os_error`.
10. **Procesy.** `detached:true` oznacza `setsid`. Dodatkowy fd 3 przez `pre_exec`. Dzieci trzeba zbierać (`try_wait`), bo Rust nie robi tego automatycznie. Exit 143 po SIGTERM wymaga pełnego sprzątania.
11. **Zagnieżdżone cargo.** `cargo xtask` uruchamia `cargo build` lub `cargo nextest`. Sprawdzić, że dziedziczone `CARGO_*` i `RUSTUP_TOOLCHAIN` z `cargo run` nie zmieniają buildu. `CARGO_TARGET_DIR` zawsze ustawiać jawnie.
12. **`cargo nextest --workspace` obejmie xtask.** Jego testy z ffmpeg i `/proc` liczą się do `test-rust`. cargo-mutants skopiuje xtask do TMPDIR, ale `--package` ogranicza mutacje do core i client.

---

## 9. Rozbieżności znalezione przy okazji (do decyzji, nie poprawiać po cichu)

- **Pozycja szyny timeline.** `e2e/gpui/timeline-steps.js:6-10` zakłada szynę 24 px od krawędzi (`left: 1406`, hover x=1411). W Rust jest `TIMELINE_RIGHT = 14.0` (`src-gpui/crates/media_tagger_client/src/gallery/timeline.rs:29`), a test `rail_clip(1440)` daje `left: 1416` (`timeline.rs:850-860`). Punkt hover może leżeć poza szyną. Sprawdzić przed portem 1:1.
- **Nieaktualny opis w testing.md.** `docs/development/testing.md:441` podaje „49 steps of 9 specs”, a dziś tier core ma 55 kroków (tags-v2 ma 12).
- **Martwe kroki `gpui` w plikach scenariuszy** (D7) oraz nieużywane funkcje `replaceControlSeedWithTimeline` i `startupRootsSeedDirectories` (`seed.js:270-291`, używane tylko w testach i dokumentacji).
- **Pozostałości po Tauri w skryptach audytu.** `qa_session.py`, `run_e2e_sweep.py`, `run_tools.sh` (`typecheck`, `vitest`, `test:app-control`, `test:e2e-build`) i agenci QA wołają nieistniejące komendy `app:control` i `tauri:*` (lock `artifacts/app-control`).
- **Różnice gramatyki JS kontra Rust w probe.** `tile:` w JS ma limit 9 cyfr, w Rust dowolny `usize`. `LOCATE_GRAMMAR` (`probe.rs:237`) nie wymienia `control:`. Błąd z `"id":null` JS ignoruje aż do timeoutu.
- **`i18n_contract.rs:36-57`** używa `is_alphanumeric()` (Unicode), a kontrakt JS dopuszcza tylko ASCII `\w`.

---

## 10. Czego nie zweryfikowałem (tylko odczyt)

- Czy `serde_json/preserve_order` jest faktycznie włączone. Lock zawiera zależność od `indexmap`, ale nie uruchamiałem `cargo tree`.
- Czy `cargo fetch` padnie bez manifestu xtask w Dockerfile'ach. To wniosek z zasad Cargo; nie uruchamiałem.
- Czy `cargo run` zwalnia locki przed `exec`, czyli zagnieżdżony `cargo build` z xtask.
- Zachowanie Flatpaka z dodatkowymi pakietami xtask w locku (vendoring i notices).
- Żadnych testów, buildów ani sesji zależnych od display nie uruchamiałem.
