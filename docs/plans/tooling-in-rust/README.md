# Narzędzia w Ruście: bez Buna i bez JavaScriptu

Plan wieloetapowy. Stan: **w realizacji, etapy 0, 1, 2, 3 i 4 zrealizowane** (zob. [Stan realizacji](#stan-realizacji)). Plan został przygotowany tak, żeby nowa sesja mogła go wykonać bez ponownego rozpoznania: szczegółowe kontrakty każdego pliku JS są w czterech załącznikach, a ten dokument mówi, co z nimi zrobić, w jakiej kolejności i po czym poznać, że etap jest skończony.

## Cel

1. **Bez Buna.** Znikają `package.json`, `bun.lock`, `bunfig.toml`, `biome.json` i `.nvmrc`. Komendy deweloperskie uruchamia `cargo xtask <nazwa>`.
2. **Bez JavaScriptu i Node.** Znikają `scripts/*.mjs` i cały katalog `e2e/` (sterownik okna `gpui:control`, runner `test:e2e:gpui`, specy, seedy, `measure`). Ich logika przechodzi 1:1 do crate'u narzędziowego `xtask` w workspace `src-gpui/`.
3. **Zachowanie bez zmian.** Te same strażniki, te same komunikaty błędów (poza nazwami komend), ten sam protokół sesji, te same specy i kroki, te same seedy bajt w bajt (poza plikami z ffmpeg). Po porcie `test:all` przechodzi tak jak dziś (61/61 kroków E2E w `core` i `video`).
4. **Python zostaje** (prywatność, pakiety, fonty, `lock-sources.py`, skrypty skilli). Pliki `.claude/workflows/*.js` zostają, bo to format Claude Code, a nie część projektu.

Poza zakresem: przeniesienie etapów QA skilla `/audit` na `gpui:control` (dziś niedostępne, zostają niedostępne), zastąpienie ImageMagick/xdotool/Xvfb bibliotekami Rusta, zmiany w samej aplikacji.

## Stan obecny (z rozpoznania na `4eedc47`)

| Obszar | Pliki | Linie JS | Kto woła | Załącznik |
| --- | --- | --- | --- | --- |
| Skrypty budowania i narzędzia | `scripts/{build-release,gpui-build-e2e,cargo-dev,mutants}.mjs` + testy | ~1 700 | `package.json`, `gpui-control.js` (`bun run gpui:build:e2e`, importy stałych) | [spec-scripts.md](spec-scripts.md) §1–4, §6 |
| Locale | `scripts/{validate-locales,generate-locales,locale-contract}.mjs` + test | ~360 | `package.json` | [spec-scripts.md](spec-scripts.md) §5 |
| Sterownik okna | `e2e/gpui/gpui-control{,-support}.js`, `controller*.js`, `session-files.js`, `e2e/display.js` + testy | ~5 500 | `package.json`, skille, runner | [spec-gpui-control.md](spec-gpui-control.md) |
| Runner, specy, seedy, scenariusze, measure | `e2e/gpui/gpui-e2e*.js`, `specs/*.js` (11), `seed.js`, `e2e/fixtures.js`, `scenarios.js`, `scenarios/*.js` (32), `scenarios.json`, `timeline-steps.js`, `measure*.js` + testy | ~5 000 | `package.json`, sterownik | [spec-e2e-runner.md](spec-e2e-runner.md) |
| Odwołania w repo | CLAUDE.md, `docs/`, `.claude/`, Python skilli, testy Rusta i pakietów, Dockerfile'e | – | – | [spec-references.md](spec-references.md) |

Fakty, które zmieniają kształt planu:

- **Rust czyta pliki JS.** Testy `#[cfg(test)]` w `src-gpui/crates/media_tagger_client/src/scenario.rs` (okolice linii 1020–1562) parsują `e2e/gpui/scenarios.json`, `scenarios/<id>.js` i literały z `seed.js`. Odwrotnie `scenarios.test.js` czyta `scenario.rs`.
- **Rust czyta `package.json`.** `media_tagger_client/src/settings/about.rs` (test wersji), `media_tagger_gpui/tests/process/release_profile.rs` (`the_binary_version_is_the_package_version`) i `packaging/tests/test_packaging.py` (`test_the_package_version_is_the_workspace_version`).
- **`release_profile.rs` pinuje trzech członków workspace'u** (`the_one_workspace_holds_the_core_the_client_and_the_adapter`).
- **Mutanty wiążą pliki repo w sandboksie** (`REPO_INPUTS` w `scripts/mutants.mjs`: `package.json`, `e2e/gpui`), bo testy klienta je czytają. Test tego zbioru skanuje źródła core i klienta.
- **Dockerfile'e kopiują manifesty członków** przed `cargo fetch --locked` (`Dockerfile.linux`, `Dockerfile.native`), a `packaging/flatpak/verify-release.py` ma listę `REQUIRED_INPUTS`. Nowy członek workspace'u musi tam trafić.
- **ADR 0065 mówi „nie ma `.cargo/config.toml`”** (też `setup-and-build.md` i `testing.md`). Alias `xtask` to zmienia; nowy ADR musi to odwołać.
- **Kroki `gpui` scenariuszy są martwe od E22.** Pole `gpui` w 7 plikach `scenarios/*.js` czyta tylko test; `gpui-control.js` ich nie wykonuje. Dodatkowo `timeline-steps.js` zakłada szynę osi czasu na `left: 1406`, a klient liczy `left: 1416` (`gallery/timeline.rs`, `TIMELINE_RIGHT`).
- **`serde_json/preserve_order`** jest włączone w buildzie całego workspace'u (sprawdzone `cargo tree -e features -i serde_json`), ale `cargo run -p xtask` aktywuje tylko feature'y grafu xtask. xtask musi włączyć `preserve_order` sam.

## Stan docelowy

### Układ

```
.cargo/config.toml                 tylko [alias] xtask = "run --manifest-path src-gpui/Cargo.toml --locked --quiet -p xtask --"
src-gpui/Cargo.toml                members += "xtask"
src-gpui/xtask/
  Cargo.toml                       package xtask, publish = false, edition/rust-version z workspace, jedna binarka
  data/scenarios.json              katalog scenariuszy: id -> {description, theme, seed}
  src/main.rs                      dispatch po nazwie komendy, Result -> kod wyjścia
  src/root.rs                      korzeń = cwd sprawdzony markerami
  src/process.rs                   find_on_path, exit_code_of, owned spawn, sygnały, wspólne helpery
  src/cargo_dev.rs  src/release.rs  src/build_e2e.rs  src/tasks.rs (quality, test:all, proxy)
  src/locale/{mod,generate}.rs     + #[path] do media_tagger_client/src/i18n/contract.rs
  src/mutants/{mod,options,sandbox,probe,lock,diff,summary,supervise}.rs
  src/display.rs  src/fixtures.rs  src/seed/{mod,png,timeline,large}.rs  src/scenarios.rs
  src/gpui_control/{args,input,identity,env,scratch,lock,procs,probe_channel,wait,dialog,capture,settle,queue,manifest,xvfb,launch,daemon,client}.rs
  src/session_files.rs
  src/e2e/{mod,cli,select,libmpv,runner,evidence,launcher,context,snap}.rs + specs/{common,smoke,appearance,groups,library_edits,selection,settings_ops,startup,tags_v2,timeline,video,scale}.rs
  src/measure/{fingerprint,frames,memory}.rs
  tests/xtask/main.rs              testy procesowe przez env!("CARGO_BIN_EXE_xtask") (port guards.test.js)
```

Podział na moduły jest propozycją; wiążące są kontrakty z załączników i decyzje poniżej.

### Komendy

Nazwy komend są **takie same jak nazwy skryptów `package.json`**, więc migracja odwołań to zamiana `bun run ` na `cargo xtask `. xtask ignoruje jeden wiodący argument `--` (dziś `bun run test:e2e:gpui -- --spec x`), żeby stare wywołania z `--` działały.

| `cargo xtask …` | Co robi | Port w etapie |
| --- | --- | --- |
| `rust:fmt`, `rust:clippy`, `rust:check` | jak dziś; `rust:check` przez wrapper mold | 0 (proxy), 1 (mold) |
| `test:rust`, `test:backend`, `test:backend:integration`, `test:backend:e2e`, `test:client`, `test:gpui` | jak dziś, przez wrapper mold | 0/1 |
| `gpui:dev [args…]` | `cargo run … -p media_tagger_gpui` przez wrapper mold | 0/1 |
| `build:release` | port `build-release.mjs` | 1 |
| `gpui:build:e2e [--release]` | port `gpui-build-e2e.mjs` | 1 |
| `lock:sources`, `audit:rust [args…]`, `privacy:check`, `test:privacy`, `test:packaging`, `gpui:fonts`, `gpui:fonts:check`, `build:linux:docker [args…]` | proxy do Pythona / cargo audit / bash (argumenty przekazane, kod wyjścia przekazany) | 0 |
| `locale:check`, `locale:generate [--overwrite]` | port locale | 2 |
| `mutants [opcje]`, `mutants:install`, `mutants:sandbox-check` | port `mutants.mjs` (`mutants` = dzisiejsze `run`) | 3 |
| `measure fingerprint|frames|memory …` | port `measure.js` | 4 |
| `gpui:control <cmd> …` | port sterownika + nowa podkomenda `db <session> "<sql>"` | 5 |
| `test:e2e:gpui [--tier …|--spec …] [--list]` | port runnera i speców | 6 |
| `test:tools` | testy Pythona narzędzi (fonty, `test_lock_sources.py`) + `cargo nextest run --locked -p xtask` | 0 (rośnie z etapami) |
| `quality` | `locale:check`, `rust:fmt`, `rust:clippy`, `lock:sources`, `audit:rust`, `test:tools`, `test:packaging`, `test:privacy` (do etapu 7 także `lint`, `format:check` i testy JS) | 0 (rośnie) |
| `test:all` | `quality`, potem `test:rust`, potem `test:e2e:gpui` | 0 (rośnie) |

Znikają w etapie 7: `lint`, `format:check` (nie ma już JS), `test:locale-tools`, `test:gpui-tools`, `test:e2e-tools` (wchodzą w `test:tools` i `test:rust`).

## Decyzje

Oznaczenia: *(Rekomendacja)* — przyjęta w planie, można zgłosić sprzeciw przed etapem, którego dotyczy.

1. **D1. Crate `src-gpui/xtask/`, członek jedynego workspace'u.** Nie `src-gpui/crates/`: tam jest aplikacja, którą skanują `release_profile.rs`, test `REPO_INPUTS` i lens GPUI w `collect_scope.py`. Nie osobny workspace: łamałby „jeden `Cargo.lock`” (ADR 0060). *(Rekomendacja)*
2. **D2. Alias w `/.cargo/config.toml`, który ma wyłącznie tabelę `[alias]`.** Bez `[build]`, `[target]`, `[env]`, `rustflags` (to było powodem odrzucenia w ADR 0065, opcja 7). Plik jest widziany także przez build Flatpaka i kontekst Dockera, więc test (w xtask i w `packaging/tests`) pinuje, że zawiera tylko `[alias]` z kluczem `xtask`. Alias działa tylko z korzenia repo (względne `--manifest-path`), tak jak dziś `bun run`. *(Rekomendacja)*
3. **D3. Nazwy komend = nazwy skryptów `package.json`; jeden wiodący `--` jest ignorowany.** *(Rekomendacja)*
4. **D4. Korzeń repo = bieżący katalog**, sprawdzony markerami: istnieją `src-gpui/Cargo.toml`, `rust-toolchain.toml` i `src-gpui/crates/media_tagger_gpui/src/identity.rs`. Brak markerów: odmowa z komunikatem „run cargo xtask from the repository root”. **Żadnej zmiennej ani flagi nadpisującej korzeń** (osłabiłaby strażniki). Funkcje biblioteczne biorą `root: &Path`; testy procesowe uruchamiają `CARGO_BIN_EXE_xtask` z `cwd` = kopia checkoutu w `tempfile` (odpowiednik dzisiejszego kopiowania checkoutu w `guards.test.js`). *(Rekomendacja)*
5. **D5. Zależności xtask tylko spośród pakietów już obecnych w `src-gpui/Cargo.lock`** (np. `serde`, `serde_json` z `preserve_order`, `libc`, `tempfile`, `rusqlite` (workspace, do `read_db`), `sha2`, `wait-timeout`, `percent-encoding`, `signal-hook-registry`; w dev: `flate2`, `crc32fast`, `image`). Bez tokio, bez klienta HTTP (generator locale woła `curl`), bez `clap` (CLI jest małe, a komunikaty błędów są kontraktem testów). Lockfile zmienia się tylko o wpis pakietu `xtask`. **xtask w runtime nie zależy od crate'ów aplikacji** (każda edycja core/klienta przebudowywałaby xtask przed każdą komendą); `media_tagger_client` wolno dodać jako dev-dependency do testów zgodności. *(Rekomendacja)*
6. **D6. Strażniki 1:1.** Wszystkie warunki, kolejność kroków i teksty błędów z załączników przechodzą bez zmian, łącznie z tekstowym sprawdzaniem, że `identity.rs` i `profile.rs` zawierają identyfikator i tytuł E2E (`gpui:build:e2e`, `gpui:control start`) oraz literał `RELEASE_IDENTIFIER` (`build:release`). Zmieniają się tylko nazwy komend w tekstach pomocy i usage (`Usage: cargo xtask gpui:build:e2e [--release]`, `Run cargo xtask gpui:control help.`, `cargo-mutants is not installed: cargo xtask mutants:install`). Nowe pliki strażników trafiają do listy chronionych w `CLAUDE.md` w tym samym commicie, w którym powstają. *(Wymóg CLAUDE.md, nie do dyskusji)*
7. **D7. Scenariusze w dwóch miejscach zamiast trzech:** `SCENARIOS` w `media_tagger_client/src/scenario.rs` i `src-gpui/xtask/data/scenarios.json` (`{"<id>": {"description", "theme", "seed"}}`, serde z `deny_unknown_fields`). Test w xtask (dev-dependency na klienta) pilnuje zgodności w obie strony, `kit` poza katalogiem, nazw seedów (`Seed::name()` = `seed::SEEDS`), `CONTROL_SEED_ORDER` względem `CONTROL_*_TILE`, `CONTROL_DUPLICATE_NAME`, `TIMELINE_GROUP`. Testy w `scenario.rs`, które dziś parsują JS, są usuwane w tym samym commicie. **Martwe kroki `gpui` i `timeline-steps.js` nie są portowane**; poprawia się opis w `testing.md` („harness sends …”) i test `the_timeline_scenarios_start_on_the_timeline_seed_and_get_their_input_from_the_harness`. Zapisać w ADR. *(Potwierdzone przez użytkownika 2026-12-06; odrzucona alternatywa: wykonywać je w `scenario`/`start --scenario`, co zmienia zachowanie i wymaga poprawienia współrzędnych szyny)*
8. **D8. Kontrakt locale jako kod Rusta współdzielony przez `#[path]`:** nowy `media_tagger_client/src/i18n/contract.rs` (tylko `std` + `serde_json`, bez `crate::`), w kliencie `#[cfg(test)] mod contract;` z testem na prawdziwych plikach; xtask wciąga ten sam plik przez `#[allow(dead_code)] #[path = "../../crates/media_tagger_client/src/i18n/contract.rs"]` dla `locale:check` i walidacji po generowaniu. Generator woła `curl -fsS --max-time 30`. *(Rekomendacja)*
9. **D9. Bun, `package.json` i Biome zostają do etapu 7.** Od etapu, w którym komenda jest przeportowana, jej wpis w `package.json` woła `cargo xtask <nazwa>`, więc `bun run …`, skille i pamięć działają przez cały czas. Biome lintuje pozostały JS, dopóki istnieje. W etapie 7 znika wszystko naraz. *(Rekomendacja)*
10. **D10. Jedno źródło wersji:** `[workspace.package].version` w `src-gpui/Cargo.toml`. Trzy testy czytające `package.json` (wyżej) przechodzą na ten plik albo znikają, gdy stają się tautologią. *(Rekomendacja)*
11. **D11. Sterownik bez kanału IPC Node.** Dzisiejszy `process.once("disconnect")` zastępuje ukryta flaga `start --exit-with-stdin`: launcher daje stdin jako pipe, a EOF na stdin oznacza cleanup i exit 1. Runner rozmawia z demonem **w procesie** przez `UnixStream` (ten sam protokół linii JSON, ta sama walidacja co klient), zamiast uruchamiać proces na każdą komendę. *(Rekomendacja)*
12. **D12. Sygnały przez handler, nie przez blokowaną maskę.** Maska sygnałów dziedziczy się przez `exec`, więc zablokowane SIGTERM w dziecku popsułoby sprzątanie grup procesów. Handler `sigaction`/self-pipe (np. `signal-hook-registry`), kody wyjścia 129/130/143 po pełnym cleanup. *(Wymóg wierności)*
13. **D13. ADR 0082** „Narzędzia deweloperskie w Ruście (`cargo xtask`), bez Buna i Node” powstaje w etapie 0 (status `Accepted`, bo szkielet ląduje w tym commicie) i obejmuje D1–D12 oraz odrzucone alternatywy: osobny workspace dla xtask, wszystko w Pythonie, `just`/Makefile (zostawia Node dla E2E), `.cargo/config.toml` z `rustflags`. Statusy starszych ADR dostają dopiski w etapach, w których dana część znika (dozwolone są tylko linie statusu i linki): 0065 (cargo-dev, „brak `.cargo/config.toml`”), 0073 i 0074 (`scripts/mutants.mjs`, `bun run mutants`), 0053/0063/0064 (pliki sterownika). Indeks w `docs/adr/README.md`.

## Zasady portu

- **Najpierw testy, potem usunięcie.** Każdy test JS z danego obszaru ma odpowiednik w Ruście (listy w załącznikach: [spec-scripts.md](spec-scripts.md) §6, [spec-gpui-control.md](spec-gpui-control.md) §15, [spec-e2e-runner.md](spec-e2e-runner.md) §10), zanim plik JS zniknie. Test, którego nie da się przenieść 1:1 (np. JS czyta własne źródło regexem), zastępuje się strukturą kodu, która wymusza tę samą własność, i zapisuje to w opisie commitu.
- **Złote wyniki z JS, zanim JS zniknie.** Przed usunięciem plików wygenerować i wpisać do testów Rusta: bajty/sha256 `plainPng(64,[200,60,60])` i `plainPng(8,[1,2,3])`, listę `timelineSeedFiles()` (nazwy, sekundy, kolory), wyjście `node e2e/gpui/gpui-e2e.js --list`, `measure fingerprint` dla katalogu z nazwami ASCII. Porównanie bajtowe Rust ↔ JS jest kryterium akceptacji etapów 4 i 6.
- **Semantyka JS, której nie wolno zgubić** (szczegóły w załącznikach):
  - `Math.round` to `(x + 0.5).floor()`, a `toFixed` rozstrzyga remisy w górę; liczby całkowite w JSON bez `.0`.
  - Regexy JS bez flagi `u`: `\d`, `\w`, `\s` są ASCII; w Ruście pisać `[0-9]`, `[A-Za-z0-9_]`.
  - `.length`/`.slice` liczą jednostki UTF-16 (limit 256 znaków argumentu, ostatnie 24 000 znaków logu).
  - `path.resolve`/`path.relative` są leksykalne; napisać własną normalizację, bo od niej zależą strażniki `media_path`, `dialog` i `profile_directory`.
  - `fs.readdir` w Node zwraca nazwy posortowane bajtowo (źródła PNG seedów, katalogi); w Ruście sortować jawnie.
  - Porównanie faktów `wait` i asercje speców porównują liczby jako f64 (`1 == 1.0`), a brak klucza w snapshocie to `null`.
  - Kolejność kluczy JSON (żądania probe, `session.json`, `summary.json`) przez `#[derive(Serialize)]` albo `preserve_order`.
  - Nazwy errno w komunikatach (`ENOENT`, `ECONNREFUSED`, `EEXIST`) trzeba mapować z `ErrorKind`/`raw_os_error`.
  - Dzieci trzeba zbierać (`wait`/`try_wait`); Node robił to sam.
  - `os.tmpdir()` czyta `TMPDIR`, `TMP`, `TEMP`, potem `/tmp`; `std::env::temp_dir()` tylko `TMPDIR`. Zachować zachowanie Node.
  - Ujemne czasy plików (seed `timeline`) przez `File::set_times` z `UNIX_EPOCH - Duration`.
- **Zagnieżdżone cargo.** `cargo xtask` to `cargo run`, które dokłada zmienne `CARGO_*` i może dopisać `LD_LIBRARY_PATH`. Komendy uruchamiające cargo albo aplikację usuwają `CARGO_PKG_*`, `CARGO_MANIFEST_DIR`, `CARGO_PRIMARY_PACKAGE`, `CARGO_CRATE_NAME`, `CARGO_BIN_NAME` i ustawiają `CARGO_TARGET_DIR` jawnie tam, gdzie robił to JS. Sprawdzić w etapie 0, czy `cargo run` robi `exec` (PID xtask = PID procesu, sygnały i kod wyjścia przechodzą) i czy nie trzyma locka katalogu `target` podczas działania xtask (xtask uruchamia `cargo build`/`nextest` w tym samym `src-gpui/target`).
- **Sesje okna seryjnie.** Każde uruchomienie `gpui:control` albo `test:e2e:gpui` (JS czy Rust) tylko gdy nie istnieje `artifacts/gpui-control/active.lock`; nigdy nie kasować cudzego locka, nigdy nie zabijać procesów po nazwie.
- **Lockfile.** `Cargo.lock` zmienia się wyłącznie o wpis `xtask` (jednorazowo bez `--locked` w etapie 0, potem zawsze `--locked`) i po każdej zmianie `lock:sources`. `bun.lock` nie zmienia się do etapu 7, w którym jest usuwany.

## Etapy

Każdy etap kończy się tak (jak w poprzednich planach):

1. **Bramki etapu** (lista przy etapie) plus zawsze: `cargo xtask rust:fmt`, `cargo xtask rust:clippy`, `cargo nextest run --manifest-path src-gpui/Cargo.toml --locked -p xtask`, testy dotkniętych crate'ów, a do etapu 6 włącznie `bun run quality` (dowód, że stary świat nadal działa).
2. **Pętla `/review-changes`**: poprawki i ponowny przegląd, aż 0 znalezisk, najwyżej 6 rund; nienaprawione znaleziska trafiają do opisu etapu w [Stanie realizacji](#stan-realizacji).
3. **Przegląd diffu pod kątem danych prywatnych**, `python3 scripts/privacy-check.py`, commit na gałęzi planu, hash w [Stanie realizacji](#stan-realizacji).

Gałąź: `feature/tooling-in-rust`, od `main` po scaleniu `feature/tags-v2` (bez worktree; `CLAUDE.md` projektu tego zabrania). Modele: **Opus** planuje etap, bierze etapy oznaczone „Opus” i robi przegląd końcowy; **Sonnet (effort high)** buduje etapy dobrze odgraniczone. Fable nie jest używany.

| # | Etap | Buduje | Załącznik |
| --- | --- | --- | --- |
| 0 | Szkielet xtask, alias, proxy, ADR 0082, pakiety, źródło wersji | Opus | spec-scripts §1–2, §7; spec-references §1–4 |
| 1 | `cargo-dev` (mold), `build:release`, `gpui:build:e2e` | Opus | spec-scripts §3, §6 |
| 2 | Locale: `contract.rs`, `locale:check`, `locale:generate` | Sonnet | spec-scripts §5 |
| 3 | Mutanty w sandboksie | Opus | spec-scripts §4, §6 |
| 4 | Biblioteki E2E bez okna: PNG, fixtures, seedy, katalog scenariuszy, display guard, pliki sesji, `measure` | Sonnet | spec-e2e-runner §4–5, §7, §9; spec-gpui-control §11.11, §13 |
| 5a | Sterownik: czyste moduły (argumenty, wejście, tożsamość, env, scratch, lock, kanał probe, wait, dialog, settle, kolejka, grupy procesów) i ich testy | Sonnet | spec-gpui-control §3–6, §9–12, §15 A–M |
| 5b | Sterownik: demon, klient, `start`/`launch`, `db`, testy procesowe, przełączenie `gpui:control` | Opus | spec-gpui-control §1–2, §7–8, §14–17 |
| 6a | Runner: CLI, wybór, bramki, TAP, evidence, launcher, kontekst, atrapa okna | Opus | spec-e2e-runner §2–3, §8, §10–11 |
| 6b | 11 speców i przełączenie `test:e2e:gpui` | Sonnet | spec-e2e-runner §6 |
| 7 | Usunięcie JS i Buna, dokumentacja, CLAUDE.md, reguły, skille, agenci, skrypty audytu, statusy ADR | Opus | spec-references §3–4 |

Etapy 1, 2 i 3 nie zależą od siebie (po 0). Etap 4 przed 5, 5 przed 6. Etap 7 na końcu.

### Etap 0: szkielet

Zakres:
- `src-gpui/xtask/` (`Cargo.toml` z `[package]` dziedziczącym z workspace, `src/main.rs`, `root.rs`, `process.rs`, `tasks.rs`), `members += "xtask"`, `/.cargo/config.toml` (D2), wpis w `Cargo.lock`.
- Proxy wszystkich komend z tabeli, które nie wymagają portu (cargo, Python, bash), plus `quality`, `test:all`, `test:tools` złożone z komend xtask i (do czasu portu) z `bun run`/`node` dla części JS. Kody wyjścia przekazywane jak `exitCodeOf` w `cargo-dev.mjs` (127 przy błędzie spawnu, 128+n przy sygnale). Na czas trwania dziecka xtask ignoruje SIGINT (dziecko dostaje go przez grupę procesów).
- Wiodący `--` ignorowany (D3). Nieznana komenda: lista komend na stderr, exit 64.
- `package.json`: wpisy przeportowanych komend wołają `cargo xtask <nazwa>` (D9).
- Pakiety: `Dockerfile.linux` i `Dockerfile.native` (`COPY src-gpui/xtask/Cargo.toml` i zaślepka `src-gpui/xtask/src/main.rs` w pętli przed `cargo fetch --locked`), `packaging/flatpak/verify-release.py` (`REQUIRED_INPUTS`), decyzja dla `packaging/linux/notices.py` (`MANIFESTS`: xtask nie trafia do pakietu, więc raczej nie), testy w `packaging/tests/test_packaging.py` (manifest xtask w źródłach, `/.cargo/config.toml` tylko z `[alias]`).
- Testy Rusta: `release_profile.rs` (czterech członków; nowa nazwa testu), źródło wersji (D10) w `about.rs`, `release_profile.rs` i `test_packaging.py`.
- ADR 0082 i wiersz w indeksie; dopisek statusu w 0065 („its ‘no `.cargo/config.toml`’ superseded by 0082”).
- `docs/development/setup-and-build.md` (sekcja o `.cargo/config.toml` i nowa sekcja „cargo xtask”), `testing.md` (to samo zdanie o `.cargo/config.toml`), wpis `src-gpui/xtask/` w Layout w `CLAUDE.md`.

Testy: dispatch i `--`; przekazywanie kodów wyjścia (fałszywe programy na `PATH` dziecka); odmowa poza korzeniem (cwd bez markerów); zawartość `/.cargo/config.toml`.

Bramki: `cargo xtask test:rust`, `cargo xtask test:packaging`, `cargo xtask lock:sources`, `cargo tree --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_core -e normal` i `-p media_tagger_client` bez zmian, `bun run quality`. Sprawdzić ręcznie (i zapisać wynik w ADR): `cargo run` robi `exec`; `cargo xtask test:rust` działa, mimo że nextest przebudowuje binarkę xtask.

Gotowe, gdy: każda komenda z tabeli oznaczona „0” działa przez `cargo xtask` i przez `bun run`, a `bun run test:all` przechodzi.

### Etap 1: cargo-dev, build:release, gpui:build:e2e

Zakres: [spec-scripts.md](spec-scripts.md) §3.1–3.3 i testy z §6 (`build-release.test.mjs`, `gpui-build-e2e.test.mjs`, `cargo-dev.test.mjs`) z fałszywym `cargo` jako skryptem sh na `PATH` dziecka (`Command::env`, nigdy `std::env::set_var`, bo nextest uruchamia testy równolegle).
- Wrapper mold (`TAGROVE_LINKER`) dla `test:*`, `rust:check`, `gpui:dev`; nigdy dla `build:release`, `gpui:build:e2e` i pakietów (ADR 0065).
- `build:release`: guardy, `rm -f`, cargo z nadpisanymi `CARGO_TARGET_DIR` i `MEDIATAGGER_GPUI_IDENTIFIER`, `--identifier`, usunięcie złej binarki, komunikat sukcesu. Kolejność argumentów cargo jak w JS (`--release` na końcu dla E2E).
- Usunąć `scripts/build-release.mjs`, `scripts/cargo-dev.mjs` i ich testy; `package.json` woła `cargo xtask`. **`scripts/gpui-build-e2e.mjs` zostaje do etapu 5b**, bo `gpui-control.js` importuje z niego stałe i `validateGpuiE2eBuildConfiguration`; jego CLI nie jest już wołane (`bun run gpui:build:e2e` w `gpui-control.js` przechodzi przez `package.json` do xtask). Test `scripts/gpui-build-e2e.test.mjs` przenieść do Rusta, a w JS zostawić tylko część dotyczącą eksportów, jeśli `guards.test.js` jej wymaga.
- `CLAUDE.md` (Hard rules): dopisać `src-gpui/xtask/src/release.rs` i `build_e2e.rs` do chronionych; `build.rs:1-3` i komunikat w `identity.rs` (`bun run build:release` → `cargo xtask build:release`; tylko tekst, logika bez zmian); `docs/development/setup-and-build.md`, `testing.md` (mold).

Bramki: testy xtask; `cargo xtask gpui:build:e2e` (prawdziwy build do `target-e2e`, bez okna); `cargo xtask build:release` **nie** uruchamiać bez zgody użytkownika (buduje binarkę dla jego biblioteki; nie jest szkodliwy, ale to jego profil wydania) — wystarczą testy z fałszywym cargo. `node --test e2e/gpui` przechodzi.

### Etap 2: locale

Zakres: [spec-scripts.md](spec-scripts.md) §5 (wszystkie reguły walidacji z kolejnością komunikatów, skaner placeholderów bez regexu, heurystyka zgubionego `?`, generator z `curl`, ochrona tokenów, `mergeLocaleTree`, `REVIEWED_CONFIRM_WORDS`, zapis tylko przy zmianie, `to_string_pretty` + `\n`). Walidator sortuje błędy przed wypisaniem (niezależność od `preserve_order`).
- `contract.rs` w kliencie (D8) z testami syntetycznymi z `locale-tools.test.mjs` i testem na prawdziwych plikach; nie dublować `i18n/tests.rs` i `i18n/language.rs`.
- Generator testowany z `translate` jako domknięciem; **nie uruchamiać go z siecią**.
- Usunąć `scripts/{validate-locales,generate-locales,locale-contract}.mjs` i `locale-tools.test.mjs`; `package.json`; komentarze (`languages.json` `$comment`, `i18n/language.rs`, `tests/client/i18n_contract.rs`); `docs/development/localization.md`; `.claude/rules/localization.md` (glob `scripts/*locale*` musi trafiać w plik: zmienić na nowe ścieżki).

Bramki: `cargo xtask locale:check` → `Locale contract valid for 11 languages.`; `cargo xtask test:client`; celowo zepsuty klucz w kopii katalogu daje ten sam komunikat co JS.

### Etap 3: mutanty

Zakres: [spec-scripts.md](spec-scripts.md) §4 w całości i 26 testów z §6. **Argumenty `bwrap` i `systemd-run`, ich kolejność i tekst sondy (`PROBE`, raw string bajt w bajt) są krytyczne dla bezpieczeństwa (ADR 0073); żadnego trybu bez sandboksa, żadnego `--in-place`.** Lock `target-mutants/active.lock`, preflight, strażnik zasobów co 30 s, handler SIGINT/SIGTERM zatrzymujący scope (`systemctl --user stop <unit>.scope`), kod 75, diff względem merge-base, `summary.json` z tą samą kolejnością kluczy, te same prefiksy linii wyjścia (czyta je skill `review-changes`, krok 4b).
- Składnia: `cargo xtask mutants [opcje]` (= dzisiejsze `run`), `cargo xtask mutants:install`, `cargo xtask mutants:sandbox-check`; usage: `usage: cargo xtask mutants [options] | mutants:install | mutants:sandbox-check`, exit 64.
- `REPO_INPUTS`: bez `package.json` (po etapie 0 nie czyta go żaden test core ani klienta) i — po etapie 4/5 — bez `e2e/gpui`; test pokrycia zbioru przeportowany (skan `include_str!`/`include_bytes!` i `repository_root().join` w core i kliencie).
- Usunąć `scripts/mutants.mjs` i jego test; komentarze w `src-gpui/.config/mutants.toml` i `nextest.toml`; `CLAUDE.md` (Hard rules: „Mutation testing only through `cargo xtask mutants`”, `bwrap_args`, `scope_args`, `PROBE` w `src-gpui/xtask/src/mutants/`); `testing.md` (Mutation testing); skille `review-changes` (krok 4b, „Suggested checks”) i `deep-review`; dopiski statusu ADR 0073 i 0074.

Bramki: testy xtask; `cargo xtask mutants:sandbox-check` (lekkie, bez buildu) → `mutants: the sandbox holds (19 checks)`; `cargo xtask mutants --list --crate client` (pojedynczo). Pełnego przebiegu mutantów nie trzeba.

### Etap 4: biblioteki E2E bez okna i measure

Zakres:
- `seed` (wszystkie seedy, `plain_png` bajt w bajt, CRC/Adler, czasy, `large:<n>`, odmowy), `fixtures` (ikony sortowane bajtowo, ffmpeg z tymi samymi argumentami, szablon kodowany raz i kopiowany z `create_new`), `display` (`assert_private_display` z wstrzykiwanym `proc_root` i uid), `session_files` (`session_roots`, `media_path`, `copy/corrupt/touch`, `read_db` przez `rusqlite` `SQLITE_OPEN_READ_ONLY` bez `immutable`, `thumbnail_file_count`, `process_alive`), `scenarios` (wczytanie `data/scenarios.json`, walidacja, `require_scenario`, `KIT_BOARD`, `POINTER_HOME`), `measure` (fingerprint, frames, memory) — [spec-e2e-runner.md](spec-e2e-runner.md) §4–5, §7, §9; [spec-gpui-control.md](spec-gpui-control.md) §11 pkt 11, §13.
- `data/scenarios.json` wygenerować z dzisiejszych `scenarios/*.js` + `scenarios.json` (32 wpisy, bez pola `gpui`, D7). **Do etapu 6b oba katalogi współistnieją**; test xtask pilnuje, że JSON i pliki JS zgadzają się w `id`, `theme`, `seed` (to tymczasowy test, usuwany w etapie 7).
- Testy zgodności z klientem (D7) w xtask; z `media_tagger_client/src/scenario.rs` usunąć testy, które parsują `seed.js` i `scenarios/*.js`, oraz poprawić test o krokach osi czasu. `REPO_INPUTS` mutantów: `e2e/gpui` usunąć, gdy klient przestanie czytać te pliki (test pokrycia to potwierdzi).
- `measure` przełączyć (`package.json` → `cargo xtask measure`), usunąć `measure.js`, `measure-support.js` i test; `testing.md` (pomiary) i `setup-and-build.md`.
- Seedy i reszta nie są jeszcze używane przez sterownik (JS dalej ma swoje); to celowe.
- Złote wyniki z JS (zob. Zasady portu) wpisać do testów.

Bramki: testy xtask (ffmpeg wymagany jak dziś w `test:e2e-tools`; bez cichego pomijania); porównanie bajtowe seedów `control`, `timeline`, `startup-roots`, `broken` (pliki bez ffmpeg) między `node` a xtask na dwóch świeżych katalogach; `cargo xtask measure fingerprint <dir>` = wynik JS.

### Etap 5a: sterownik, czyste moduły

Zakres: [spec-gpui-control.md](spec-gpui-control.md) §3–6, §9–12 jako funkcje bez skutków ubocznych albo z wstrzykiwanymi zależnościami (zegar, `execute`, `proc_root`, `describe`), i testy z §15 A–M (gramatyka, złote linie xdotool, `drag_path`, display wejścia, kanał probe z fałszywym zegarem, tożsamość, środowiska, scratch, xprop, lock, settle, dialog, `begin_launch` jako jedyna droga do spawnu aplikacji, kolejka komend, grupy procesów z prawdziwymi `sleep` w `sh -c`).
Funkcji `poll` kolejki (relikt konsoli Tauri) nie portować; usunąć razem z jej testem.

Bramki: testy xtask. Nic jeszcze nie jest przełączone.

### Etap 5b: sterownik, demon i klient

Zakres: [spec-gpui-control.md](spec-gpui-control.md) §1–2, §7–8, §14–17.
- Klient (`cargo xtask gpui:control <cmd> <session> …`): walidacja, `session.json`, `assert_input_display` przed połączeniem, `UnixStream`, timeout 180 s, te same komunikaty (`is not reachable (ENOENT)`, `Expected a session ID from start.`, `Invalid control command or arguments …`), `help` → 0.
- Demon `start` w tej samej kolejności co JS (strażniki przed lockiem i buildem; lock; sygnały; evidence; scratch; sprawdzenie narzędzi; `BUILD …`; build przez własną podkomendę `gpui:build:e2e` jako dziecko we własnej grupie; `--identifier`; Xvfb z `-displayfd` (fd przez pipe; `assert_private_display` sprawdza tylko `argv[0]`, `argv[1]`, `-auth`, więc numer fd może się zmienić, jeśli to upraszcza); `launch`; socket 0600; monitor Xvfb; `READY {json}`). Atomowość „sprawdź `stopping` + spawn + dopisz do dzieci” pod jednym mutexem. Jawny `exit(0)` po odpowiedzi na `stop`. `--exit-with-stdin` (D11).
- Nowa podkomenda `db <session> "<sql>"`: te same strażniki co `read_db` (aplikacja zatrzymana przez `halt`), wynik jako pretty JSON. Zastępuje one-liner `node --input-type=module …` w `verify-mediatagger/SKILL.md`.
- Port `guards.test.js` do `src-gpui/xtask/tests/xtask/` (kopia checkoutu w tempdir jako cwd, fałszywe narzędzia na `PATH`): druga sesja odrzucona przy żywym locku; SIGTERM w trakcie czekania na Xvfb → 143, bez drugiego Xvfb, bez scratch i locka, `status: "stopped"`; strażniki wejścia (`:97`, `:97.0`, Wayland, `:0`, `:1`, `host:97`); nieznany scenariusz przed sesją; edytowane `identity.rs`/`profile.rs` w kopii → odmowa przed lockiem i buildem.
- Przełączenie: `package.json` `gpui:control` → `cargo xtask gpui:control`; `e2e/gpui/controller.js` (launcher runnera JS) uruchamia binarkę xtask zamiast `node gpui-control.js` (ścieżka: `src-gpui/target/debug/xtask` po `cargo build -p xtask`, albo `cargo xtask gpui:control` — wybrać jedno i opisać). CLI i JSON odpowiedzi muszą być identyczne, bo runner JS dalej ich używa.
- Usunąć `gpui-control.js`, `gpui-control-support.js`, `e2e/display.js`, `scripts/gpui-build-e2e.mjs` i ich testy (część `guards.test.js` dotycząca runnera zostaje do 6a). `CLAUDE.md` Hard rules i `.claude/rules/testing-e2e.md`, `.claude/rules/gpui-port.md`: nowe chronione ścieżki `src-gpui/xtask/src/gpui_control/**`, `build_e2e.rs`. Skill `verify-mediatagger` na `cargo xtask gpui:control` (wszystkie przepisy). `testing.md` (sekcja sterownika, tabela troubleshooting z komunikatami). Dopiski statusu ADR 0053/0063/0064.

Bramki (sesje okna seryjnie, tylko bez locka):
1. testy xtask;
2. `cargo xtask gpui:control start --scenario gallery-default`, potem `doctor`, `probe`, `screenshot`, `click @settings-button`, `wait view settings`, `halt`, `db <id> "SELECT count(*) AS n FROM assets"`, `restart`, `stop`; lock i scratch znikają;
3. **`bun run test:e2e:gpui` (runner JS na demonie Rusta) → 61/61.**

### Etap 6a: runner

Zakres: [spec-e2e-runner.md](spec-e2e-runner.md) §2–3, §8, §10–11: argumenty i usage (`Usage: cargo xtask test:e2e:gpui [--tier core|video|scale|all | --spec <name> ...] [--list]`), rejestr speców (statyczny), kolejność, bramki (libmpv, `MEDIATAGGER_E2E_SCALE`), odmowa przy locku, `--list` bez locka i bramek, TAP i podsumowanie, evidence (stem, `.png`, `.log`, `.json`), `run_steps`/`run_specs`, przełączanie scenariuszy, launcher z `--exit-with-stdin`, klient w procesie (D11), sygnały (stop sesji, potem 129/130/143), `catch_unwind` wokół kroku, `Snap` z `at("a.b.c")` zwracającym `Null` dla braku klucza, makra asercji zwracające `Err`, porównanie liczb jako f64, `FakeControl` (port `standIn` z `gpui-e2e-support.test.js`) i testy runnera, część runnera z `guards.test.js`.
Na tym etapie rejestr zawiera tylko `smoke` (żeby runner był sprawdzalny na żywo).

Bramki: testy xtask; `cargo xtask test:e2e:gpui --list --spec smoke` = wynik JS (7 linii); `cargo xtask test:e2e:gpui --spec smoke` → 6/6 na żywym oknie.

### Etap 6b: specy

Zakres: [spec-e2e-runner.md](spec-e2e-runner.md) §6 — dziesięć pozostałych speców z tymi samymi nazwami kroków (są w TAP, evidence i `--list`), tymi samymi SQL (skopiować dosłownie), tymi samymi limitami czasu i pętlami ponowień (np. `selection` krok 5, `tags-v2` `reveal`), wspólne pomocniki w `specs/common.rs`. `video`: piksele przez `image` zamiast `magick … rgba:-`; ffmpeg/ffprobe jak w JS. `scale`: stan speca w kontekście (`Cx::state`), zapis `artifacts/gpui-e2e/scale/<ISO>/<case>.json`; uwaga w `testing.md`, że czasy `roundTripMs` po porcie nie są porównywalne ze starymi (brak narzutu procesu `node` na komendę).
Po komplecie: `package.json` `test:e2e:gpui` → `cargo xtask test:e2e:gpui`; usunąć `gpui-e2e*.js`, `controller*.js`, `session-files.js`, `seed.js`, `e2e/fixtures.js`, `scenarios.js`, `scenarios/`, `scenarios.json`, `timeline-steps.js`, `specs/`, `guards.test.js`, `index.js` i pozostałe testy JS; tymczasowy test „JSON = pliki JS” z etapu 4. Zasada „scenariusz w trzech miejscach” w `.claude/rules/gpui-port.md`, `.claude/rules/testing-e2e.md`, `.claude/agents/review-conventions.md`, `review-tooling.md`, `.claude/skills/audit/references/batches.json` staje się „w dwóch miejscach” (D7). `docs/subsystems/*.md` z odwołaniami do `e2e/gpui/specs/*.js`.

Bramki: `cargo xtask test:e2e:gpui --list` bajtowo równe zapisanemu wyjściu JS; `cargo xtask test:e2e:gpui` → 61/61 (core + video); `MEDIATAGGER_E2E_SCALE=1 cargo xtask test:e2e:gpui --tier scale` tylko na wyraźną prośbę użytkownika (długie, 100 000 plików).

### Etap 7: sprzątanie

Zakres ([spec-references.md](spec-references.md) §3–4 to pełna lista miejsc):
- Usunąć `package.json`, `bun.lock`, `bunfig.toml`, `biome.json`, `.nvmrc`, resztki `e2e/` i `scripts/*.mjs` (jeśli coś zostało). `node_modules/` usuwa użytkownik (nieśledzone).
- `quality` bez `lint`/`format:check` i testów JS; `test:tools` w ostatecznym kształcie.
- `CLAUDE.md`: Stack (bez linii Bun/Node/Biome; xtask), Layout, Commands (cały blok na `cargo xtask`), Hard rules (lockfiles: tylko `Cargo.lock`; chronione pliki Rusta), Profiles, Skills. **Zmiany CLAUDE.md i `.claude/**` są częścią tego planu**; pokazać użytkownikowi diff `CLAUDE.md` przed commitem etapu.
- `docs/`: `setup-and-build.md`, `testing.md` (tabela „Package scripts”, nagłówki sekcji ze zmienionymi kotwicami — sprawdzić linki), `system-overview.md`, `localization.md`, `linux-packaging.md`, `gpui-architecture.md`, `docs/development/audit/*`, `README.md`, `assets/fonts/README.md`. Zamknięte plany i historyczne opisy zostają.
- `.claude/`: reguły, agenci, skille (`verify-mediatagger`, `review-changes` i `scripts/collect_scope.py` — `src-gpui/xtask/**` i `.cargo/**` w lensie tooling, kategoria `tooling` przed regułą `rust`; `deep-review`, `tauri-testing`, `audit`: `audit_init.py` bez `bun`/`node` w `REQUIRED_TOOLS`, `qa_session.py`, `qa_hook.py`, `run_tools.sh`, `run_e2e_sweep.py`, `batches.json` i ich testy Pythona). Martwe komendy Tauri w skryptach audytu zamienić na `cargo xtask gpui:control` tam, gdzie to mechaniczne; etapy QA zostają oznaczone jako niedostępne.
- `scripts/privacy-check.py`, `.gitignore`, `.dockerignore`: wpisy `node_modules` itp. mogą zostać (nieszkodliwe strażniki); decyzja w commicie.
- `release_profile.rs` `names_a_removed_file`: opcjonalnie dopisać `package.json`, `bun.lock`, `e2e/gpui/`, `.mjs`.
- Statusy ADR, których części zniknęły w tym etapie; `docs/adr/README.md`.
- Pamięć projektu Claude (poza repo): wpisy wspominające `bun run` (np. o `test:all` i o monitach przy `bun run`) zaktualizować na `cargo xtask`.

Bramki: `cargo xtask test:all` (pełny, z E2E); `python3 -m unittest` w `.claude/skills/audit/scripts` i `.claude/skills/review-changes/scripts`; `git grep -nE '\bbun\b|bun run|node --test|\.mjs\b|package\.json|bun\.lock|[Bb]iome'` zwraca tylko ADR-y, zamknięte plany, historyczne opisy i fałszywe trafienia z [spec-references.md](spec-references.md) §4e; `git ls-files '*.js' '*.mjs'` zwraca tylko `.claude/workflows/*.js`; `git diff --check`.

## Ryzyka

- **Sandbox mutantów** (etap 3): pomyłka w argumentach `bwrap` daje mutantom dostęp do HOME albo checkoutu. Testy z [spec-scripts.md](spec-scripts.md) §6 muszą przejść przed usunięciem `mutants.mjs`, a `mutants:sandbox-check` musi pokazać 19/19.
- **Sygnały i procesy** (etapy 5b, 6a): odziedziczona maska, niezebrane dzieci, wyścig „stopping/spawn”. Test procesowy „przerwany start” (143, bez drugiego Xvfb) jest bramką.
- **Timingi E2E**: klient w procesie jest szybszy niż `node` na komendę; pętle ponowień w specach (`selection`, `tags-v2`) zostają, bo zależą od czasu aplikacji, nie klienta.
- **Pakiety**: nowy członek workspace'u psuje build w Dockerze dopiero tam; lokalne testy tego nie złapią. Przed najbliższym wydaniem `./scripts/build-linux-docker.sh --format native` (i flatpak).
- **`.cargo/config.toml` w korzeniu** jest widoczny dla każdego cargo w repo, także Flatpaka; test pinuje, że ma tylko `[alias]`.
- **Komendy w nawykach i notatkach**: do etapu 7 `bun run` działa (D9); po nim stare komendy przestają istnieć. Skille i pamięć muszą zmienić się w etapie 7, nie później.
- **Monity uprawnień**: nie wiadomo, czy `cargo xtask …` będzie wywoływał w Claude Code te same monity co dziś `bun run …`. Sprawdzić w etapie 0 i zapisać wynik, nie zgadywać.

## Rozbieżności znalezione przy rozpoznaniu (nie poprawiać po cichu)

1. Kroki `gpui` scenariuszy nie są wykonywane od E22, a `testing.md` mówi, że harness je wysyła (D7).
2. `timeline-steps.js` zakłada szynę osi czasu na `left: 1406`, klient liczy `1416` (`gallery/timeline.rs`). Znika razem z D7.
3. `docs/development/testing.md` podaje „49 steps of 9 specs”, a tier `core` ma dziś 55 kroków w 9 specach (z `video` 61 w 10). Poprawić w etapie 6b.
4. Skrypty i agenci audytu wołają usunięte komendy Tauri (`app:control`, `tauri:build:e2e`, `test:e2e:tauri`, `typecheck`, `vitest`). Etap 7.
5. Gramatyka celów `locate`: JS ogranicza `tile:` do 9 cyfr, Rust nie; `LOCATE_GRAMMAR` w `probe.rs` nie wymienia `control:`. Port zachowuje regułę JS; rozbieżność w kliencie zgłosić osobno.
6. `tests/client/i18n_contract.rs` traktuje znaki placeholderów unikodowo (`is_alphanumeric`), kontrakt JS jako ASCII. Oba mogą zostać; `contract.rs` trzyma się ASCII.
7. Funkcje `replaceControlSeedWithTimeline` i `startupRootsSeedDirectories` w `seed.js` używają tylko testy i dokumentacja. Portować razem z testami albo usunąć z opisem w commicie.

## Jak zacząć w nowej sesji

1. Przeczytać ten plik, potem tylko załącznik danego etapu (są duże; czytać sekcje wskazane w tabeli etapów).
2. Pracować na gałęzi `feature/tooling-in-rust` (utworzona od `main` po scaleniu `feature/tags-v2`). Sprawdzić [Stan realizacji](#stan-realizacji) i `git log` tej gałęzi.
3. Przed etapem z decyzją oznaczoną *(Rekomendacja)* nic nie pytać, chyba że użytkownik zgłosił sprzeciw; decyzje są przyjęte w tym planie.
4. Przed każdą sesją okna sprawdzić, że nie istnieje `artifacts/gpui-control/active.lock`.
5. Po każdym etapie: bramki, `/review-changes` (≤6 rund), przegląd prywatności, commit, wpis w Stanie realizacji (hash, odstępstwa).

Przykładowe polecenie startowe: „Zrealizuj etap N planu `docs/plans/tooling-in-rust/README.md`.”

## Stan realizacji

Etapy: 0 ✓, 1 ✓, 2 ✓, 3 ✓, 4 ✓, 5a –, 5b –, 6a –, 6b –, 7 –.

**Etap 0** (commit `feat(xtask): skeleton of cargo xtask, the alias and the proxy commands`, `03211c0`). Crate `src-gpui/xtask/` (`main.rs`, `root.rs`, `process.rs`, `tasks.rs`, testy procesowe w `tests/xtask/`), alias w `/.cargo/config.toml`, 21 komend z tabeli oznaczonych „0”, ADR 0082. Odstępstwa i ustalenia:
- Skrypty `package.json` przeportowanych komend to `cargo xtask <nazwa> --`, nie `cargo xtask <nazwa>`: `bun run X -- …` zdejmuje jeden `--`, a xtask (D3) drugi, więc bez końcowego `--` `bun run test:backend:integration -- -- --nocapture` przestałby działać. Pilnuje tego test xtask (czyta `package.json`; usunąć w etapie 7 razem z dev-zależnością `serde_json`).
- `package.json` nie ma już pola `version` (D10); testy wersji w `about.rs`, `release_profile.rs` i `test_packaging.py` czytają `[workspace.package].version`. ADR 0061 dostał dopisek statusu (jego „`package.json` carries the same value”), poza listą D13.
- `test:tools` i komendy testowe idą jeszcze przez `node scripts/cargo-dev.mjs` (mold); `quality` uruchamia części JS bezpośrednio (`node …`, `bun run lint`/`format:check`), a `test:all` kończy się `node e2e/gpui/gpui-e2e.js`. `test:gpui-tools` w `package.json` zostaje bez zmian do etapu 1.
- Sprawdzone ręcznie: `cargo run` robi `exec` (rodzicem xtask jest powłoka, PID ten sam); `cargo xtask test:rust` przechodzi także po zmianie źródeł xtask; `LD_LIBRARY_PATH` dopisany przez `cargo run` nie powoduje przebudowań na zmianę z bezpośrednim `cargo nextest`; `cargo tree` core i klienta identyczne z `64bfb15`; `cargo fetch --locked --offline` na samych manifestach z zaślepkami jak w Dockerfile'ach przechodzi (bez zaślepki `main.rs` pada).
- Monity uprawnień: nie dało się sprawdzić w tej sesji (wywołania szły w trybie bez monitów); do obserwacji przy pierwszej sesji w trybie z monitami.
- Nie uruchomione: `build:linux:docker` (Docker; prawdziwy build pakietów przed wydaniem), `gpui:fonts` (przebudowuje instancje), okno `gpui:dev` (tylko `--identifier`).
- Bramki: `bun run test:all` (quality, 3157 testów Rusta, E2E 61/61), `cargo xtask test:packaging`, `lock:sources`, `rust:fmt`, `rust:clippy`. `/review-changes`: runda 1 — 5 znalezisk P3 (dokumentacja: `linux-packaging.md`, `CLAUDE.md`, ten wpis, ADR 0061), runda 2 — 1 znalezisko P3 (wiersz `xtask` w tabeli „Test binaries” w `testing.md`), runda 3 — 2 znaleziska P3 w `testing.md` (zdanie o `package.json` w „Mutation testing”, `test:tools` na liście komend przez mold), runda 4 — 0 znalezisk; wszystkie poprawione.

**Etap 1** (commit `feat(xtask): cargo-dev, build:release and gpui:build:e2e in Rust`, `454b9a9`). Moduły `src-gpui/xtask/src/cargo_dev.rs` (wrapper mold: `cargo_command`, `find_on_path`, `executable_file`), `release.rs` (`build:release`) i `build_e2e.rs` (`gpui:build:e2e [--release]`); w `tasks.rs` warianty planu `Cargo` (cargo przez mold: `test:*`, `rust:check`, `gpui:dev`, część xtask w `test:tools`) i `Own` (komenda w Ruście); w `process.rs` wspólne `command`/`status`/`baked_identifier`/`remove_file_if_present`. Usunięte `scripts/build-release.mjs`, `scripts/cargo-dev.mjs` i ich testy oraz `scripts/gpui-build-e2e.test.mjs`; `package.json` `build:release` i `gpui:build:e2e` → `cargo xtask <nazwa> --`, `test:gpui-tools` i `quality` bez usuniętych testów JS. Testy przeniesione 1:1: 5 z `build-release.test.mjs`, 6 z `gpui-build-e2e.test.mjs` (procesowe, fałszywe `cargo` jako skrypt sh na `PATH` dziecka, kopia prawdziwych `identity.rs` i `profile.rs`, `CARGO_TARGET_DIR` i `MEDIATAGGER_GPUI_IDENTIFIER` dziecka ustawione inaczej, żeby sprawdzić nadpisanie), 7 z `cargo-dev.test.mjs` (jednostkowe w `cargo_dev::tests` i `process::tests`, procesowe `rust:check`/`test:client`/`gpui:dev` z fałszywym `mold` i `cargo`) plus testy czystych funkcji `validate` obu buildów na prawdziwym checkoucie. Odstępstwa i ustalenia:
- Strażniki tekstowe jak w JS (D6): `build:release` i `gpui:build:e2e` czytają w czasie działania `identity.rs` i `profile.rs` z korzenia; stałe identyfikatorów i tytułu są literałami w xtask. Bez `#[path]` do `identity.rs` (propozycja spec-scripts §2.3): skompilowana stała nie wykryłaby edycji pliku w kopii checkoutu, którą sprawdza test procesowy, a tekstowe sprawdzenie pilnuje tej samej własności.
- Błąd użycia (`Usage: cargo xtask build:release`, `Usage: cargo xtask gpui:build:e2e [--release]`) kończy się kodem 64 (konwencja xtask), nie 1 jak nieobsłużony wyjątek w Node; pozostałe błędy: `error: <komunikat>` i 1. Komunikaty bez zmian poza nazwą komendy; `"<id>"` w „produced a binary for” z `{:?}` Rusta (dla identyfikatorów ASCII równe `JSON.stringify`).
- Nie ma komendy `dev` (spec-scripts §3.1/§6 L66): komendy xtask = skrypty `package.json`, więc test procesowy przekazywania argumentów i kodu cargo idzie przez `rust:check`. Wiersz polecenia z mold jest echem `$ <ścieżka mold> -run cargo …`; buildy, jak w JS, nie wypisują echa.
- `scripts/gpui-build-e2e.mjs` zostaje do etapu 5b, ale tylko ze stałymi i `validateGpuiE2eBuildConfiguration` (importuje je sterownik, a `guards.test.js` edytuje ich literały); CLI, `parseBuildArguments`, `buildGpuiE2eApp` i `gpuiManifestPath` usunięte. `gpui-control.js` dalej woła `bun run gpui:build:e2e` (przez `package.json` do xtask, cwd = korzeń).
- Poza listą etapu, bo wskazywały usunięte pliki: `CLAUDE.md` także Stack (mold przez `cargo xtask`) i Layout (`xtask/`, `scripts/`); `.claude/rules/gpui-port.md` (glob `scripts/build-release.mjs` → `release.rs`, `build_e2e.rs`; reguła wymaga, by każdy glob trafiał w plik), `.claude/rules/testing-e2e.md`, agenci `review-tooling` i `review-conventions` (listy plików strażników), `docs/architecture/system-overview.md`; dopisek statusu ADR 0059 (`scripts/build-release.mjs`) obok 0065 (`cargo-dev.mjs`). Syntetyczna ścieżka `scripts/build-release.mjs` w `test_collect_scope.py` zostaje do etapu 7.
- Sprawdzone ręcznie: `cargo xtask gpui:build:e2e` (prawdziwy build do `target-e2e`, binarka zwraca `com.example.mediatagger.gpui.e2e`) i `bun run gpui:build:e2e` (przekazanie przez `package.json`, cargo odtwarza usuniętą binarkę bez przebudowy); `bun run build:release --debug` i `cargo xtask build:release -- --debug` → usage, exit 64, bez buildu; w `bun run quality` część xtask szła jako `/usr/bin/mold -run cargo nextest …`.
- Nie uruchomione: prawdziwy `build:release` (bez zgody użytkownika; wystarczają testy z fałszywym cargo), `build:linux:docker`, sesje okna (etap ich nie zmienia).
- Bramki: `cargo xtask rust:fmt`, `cargo xtask rust:clippy`, `cargo nextest run … -p xtask` (49/49), `cargo xtask test:gpui` (927 passed, 1 skipped), `node --test e2e/gpui` (138/138), `bun run test:gpui-tools`, `bun run quality` (wszystkie kroki zielone), `git diff --check`. `Cargo.lock` i `bun.lock` bez zmian.
- `/review-changes`: runda 1 — 3 kandydatów; 1 potwierdzony P3 (linia testów narzędzi w `CLAUDE.md` bez `test:tools`, poprawiona), 2 odrzucone (wiersze indeksu ADR: nie ma reguły powtarzania statusu; lens tooling dla `src-gpui/xtask/**` w `collect_scope.py`: zaplanowany na etap 7).

**Etap 2** (commit `feat(xtask): the locale contract in Rust, locale:check and locale:generate`, `fc2dbe2`). Kontrakt locale jako kod Rusta: `media_tagger_client/src/i18n/contract.rs` (tylko `std` i `serde_json`; w kliencie `#[cfg(test)] mod contract;`, testy w `i18n/contract_tests.rs` łącznie z testem na prawdziwych plikach), `src-gpui/xtask/src/locale/{mod,generate}.rs` (`locale:check` i `locale:generate [--overwrite]`; `contract.rs` wciągnięty przez `#[path]`), `serde_json` z `preserve_order` w zależnościach xtask. Usunięte `scripts/{validate-locales,generate-locales,locale-contract}.mjs` i `locale-tools.test.mjs`; `package.json`: `locale:check` i `locale:generate` → `cargo xtask <nazwa> --`, skrypt `test:locale-tools` usunięty; `quality` zaczyna od kroku Rustowego `locale:check` (bez `node scripts/locale-tools.test.mjs`). Testy przeniesione 1:1: 5 z `locale-tools.test.mjs` (odrzucenie missing/extra/type/placeholder, odwracalność ochrony tokenów, zachowanie przejrzanych wartości bez `--overwrite` i z nim, zmiana poprawionego słowa potwierdzenia z kolejnością kluczy, heurystyka `?`) oraz testy z §5.4 „Dodatkowo” (lista języków: pusta, duplikat, brak `en` pierwszego, nie-string; niezgodność zbioru plików; skaner placeholderów `{{ a }}` ≠ `{{a}}`, `{{}}`, `{{{a}}}`), do tego generator od końca do końca na katalogu tymczasowym (słowo potwierdzenia bez tłumaczenia, kompletny plik nie jest przepisywany, brakujący tekst z ochroną placeholderów, wynik łamiący kontrakt, język bez wpisu w tabelach), ponowienia i cache `translate_text` z atrapą `fetch` i zegara, `encodeURIComponent`, oraz test procesowy `locale:check` na kopii plików locale (zepsuty plik daje linie błędów i exit 1). Odstępstwa i ustalenia:
- Błędy kontraktu idą w kolejności reguł (brakujące/typ/placeholdery, zgubiony `?`, nadmiarowe), a w obrębie reguły posortowane po ścieżce liścia (`BTreeMap`), nie w kolejności pliku jak w JS: wynik nie zależy od `preserve_order`, a testy porównują listy bez zależności od kolejności tam, gdzie JS ją dziedziczył z pliku. Treść komunikatów bez zmian.
- `\s` w skanerze placeholderów to biały znak jak w regexie JS (Unicode White_Space bez U+0085 i z U+FEFF), nie `[ \t\n]`; `\w` jest ASCII, zgodnie z planem. Spec §5.1 mówił o `\s` jako ASCII, ale w JS `\s` bez flagi `u` też obejmuje znaki Unicode (np. U+00A0).
- Funkcje kontraktu biorą katalog locale (`&Path`), a nie korzeń repo (spec: `root`), żeby test klienta czytał `CARGO_MANIFEST_DIR/locales` bez sięgania poza `src-gpui` (sandbox mutantów). Komunikat o liście języków zachowuje ścieżkę względem korzenia.
- `locale:check` z argumentem i `locale:generate` z nieznaną opcją kończą się kodem 64 (konwencja xtask z etapu 1), a nie 1 jak wyjątek w Node; `locale:check` bez argumentów go nie przyjmuje (JS ignorował argumenty). Nieznany kod języka (bez wpisu w tabelach API i słów potwierdzenia) to jawny błąd przed zapisem czegokolwiek (JS wstawiał `undefined`).
- `curl` nie zwraca statusu HTTP, więc komunikat to `Translation HTTP error (<status curl>): <stderr>`; ponowienia (5 prób, 300 ms razy próba, 40 ms po sukcesie) i końcowy komunikat `Failed to translate text after retries: …` jak w JS (`Error: ` przed szczegółem).
- Poza listą etapu, bo wskazywały usunięte pliki: `.claude/skills/audit/scripts/run_tools.sh` (`locale:check` przez xtask, wpis `test:locale-tools` usunięty), `.claude/agents/review-tooling.md`, `CLAUDE.md` (Stack, Layout), `testing.md` (wiersze `xtask` i klienta), `setup-and-build.md`, `.claude/rules/localization.md` (glob `scripts/*locale*` → `src-gpui/xtask/src/locale/**`; zasada „każdy glob trafia w plik”). `signal-bar.md` (`bun run locale:check` działa dalej) zostaje do etapu 7. Wpisy ADR bez zmian: etap nie nazywa żadnego dopisku statusu.
- Sprawdzone ręcznie: `cargo xtask locale:check` i `bun run locale:check` → `Locale contract valid for 11 languages.`; zepsuty klucz w kopii katalogu (test procesowy) daje `pl: missing …` i `pl: extra …`, exit 1; `Cargo.lock` i `bun.lock` bez zmian (`preserve_order` nie dodaje wpisów); `cargo tree` core i klienta bez zmian (xtask nie jest ich zależnością).
- Nie uruchomione: `locale:generate` z siecią (zakaz etapu); `--overwrite`.
- Bramki: `cargo xtask locale:check`, `cargo xtask test:client` (1767 testów), `cargo nextest run -p xtask` (66/66), `cargo xtask rust:fmt`, `cargo xtask rust:clippy`, `cargo xtask lock:sources`, `bun run quality` (zob. wynik w commicie).
- `/review-changes`: runda 1 — 3 znaleziska P3 w dokumentacji (krok 5 w `localization.md` wskazywał nieistniejące jeszcze `cargo xtask gpui:control`; zdanie o kolejności błędów kontraktu; lista komend xtask w `setup-and-build.md` bez komend locale), wszystkie potwierdzone i poprawione.

**Etap 3** (commit `feat(xtask): mutation testing through cargo xtask mutants`, `f2af84a`). Mutanty w sandboksie: `src-gpui/xtask/src/mutants/` (`mod.rs`: stałe, `Layout`, preflight, `sandbox_command`, komendy; `options.rs`, `sandbox.rs` (`bwrap_args`, `scope_args`, `host_paths`, `toolchain_channel`, leksykalne `join`/`resolve` jak `path.join`/`path.resolve`), `probe.rs` (`PROBE` jako raw string, `probe_failures`), `lock.rs`, `diff.rs`, `summary.rs`, `supervise.rs` (handler SIGINT/SIGTERM ustawiający flagę, pętla `try_wait` co 200 ms, strażnik co 30 s, `systemctl --user stop <unit>.scope` i SIGTERM, kod 75)); komendy `mutants`, `mutants:install`, `mutants:sandbox-check` w `tasks.rs`. Usunięte `scripts/mutants.mjs` i `scripts/mutants.test.mjs`; `package.json`: trzy skrypty → `cargo xtask <nazwa> --`, `test:gpui-tools` bez `node --test scripts/mutants.test.mjs`; `quality` bez tego kroku. Testy przeniesione 1:1 (wszystkie z `mutants.test.mjs`: tryby `check`/`run`/`install` × jedyny bind z zapisem, przestrzenie nazw, środowisko; narzędzia tylko do odczytu i offline; workspace/toolchain i ukryte `target*`; katalog/plik/link; `REPO_INPUTS` w `run`; skan `include_str!`/`repository_root().join` w core i kliencie; bez rustup; nieznany tryb; scope; opcje; `cargo_mutants_args`; `mutants.toml`; sonda; kanał; `host_paths`; `lock_is_stale`; `parse_missed`; kody wyjścia), do tego złote wektory argumentów `bwrap` (cztery fixtury), `scope_args` i `cargo_mutants_args` nagrane z `mutants.mjs` przed usunięciem, lock na katalogu tymczasowym (przejęcie martwego, odmowa przy żywym, zwolnienie tylko własnego), diff na syntetycznym repo Git (commit gałęzi, zmiana roboczej kopii, nieśledzony plik `.rs`, filtr crate'ów, pusty diff, zły `--base`), `summary.json` bajt w bajt (kolejność kluczy, 2 spacje, `\n`), `supervise` z prawdziwymi `sh` (kod, 143, 127, zatrzymanie → 75 i jedno `stop`), flaga sygnału przez `raise`, oraz test procesowy odmów przed jakimkolwiek narzędziem (usage 64 dla argumentu `mutants:install`/`mutants:sandbox-check`, `--in-place`, `--crate gpui`, `-p`, brak `bwrap`/`systemd-run`/`systemctl` bez tworzenia `target-mutants`). Odstępstwa i ustalenia:
- Argumenty `bwrap` i `systemd-run`, ich kolejność i tekst `PROBE` są te same co w JS: złote testy w `sandbox.rs` i `options.rs`, a `PROBE` porównany bajtowo z wartością eksportowaną przez `mutants.mjs` przed jego usunięciem. Jedyna zamierzona różnica: `REPO_INPUTS` bez `package.json` (plan; skan potwierdza, że core i klient go nie czytają), więc złoty wektor trybu `run` to wyjście JS bez tej jednej pary `--ro-bind`. `e2e/gpui` zostaje do etapu 4 (skan dalej znajduje `e2e/gpui/seed.js`).
- Komunikaty i kody jak w JS, nie konwencja `error:` z etapów 1–2: błąd → `mutants: <komunikat>` i 1, argument `mutants:install`/`mutants:sandbox-check` → `usage: cargo xtask mutants [options] | mutants:install | mutants:sandbox-check` i 64, zatrzymany przebieg → 75; prefiksy linii (`mutants: the sandbox holds`, `mutants: the diff against`, `mutants: no Rust change of`, `mutants: caught …`, `mutants: survivors …`) bez zmian. `cargo-mutants is not installed: cargo xtask mutants:install` (D6).
- HOME, `CARGO_HOME`, `RUSTUP_HOME` i ścieżka korzenia, które nie są UTF-8, dają odmowę (`<NAZWA> is not UTF-8`) zamiast stratnej konwersji Node: zła ścieżka w `PROBE_HOME` czy `--ro-bind` osłabiłaby sondę.
- Strażnik zasobów: błąd `statvfs` w trakcie przebiegu liczy się jak brak miejsca i zatrzymuje przebieg (w JS wyjątek w `setInterval` zabijał Node, a scope działał dalej). Wolne miejsce z `statvfs` (`f_bavail * f_frsize`), `du -sb` zostaje; `toFixed(1)` jako arytmetyka całkowita z remisami w górę.
- `--crate` przyjmuje tylko `core`/`client` (JS przez `CRATES[name]` przepuszczał też klucze prototypu, np. `toString`); `--jobs` czyta wartość jak `Number()` (`" 3 "`, `3.0`, `0x3`).
- Lock jako guard z `Drop` (usuwa plik tylko, gdy nadal zawiera własny PID); ścieżka sygnału kończy się normalnym powrotem z kodem 75, więc `Drop` wystarcza. Podczas `sandbox-check` (`output()`) sygnały mają domyślną dyspozycję, jak `spawnSync` w Node.
- Poza listą etapu: agent `review-tooling` dostał punkt „Mutation sandbox” (nowe chronione pliki), a w `CLAUDE.md` także Layout (`mutants/`) i dwie linie Commands (`cargo xtask mutants:install`, `cargo xtask mutants`). Wiersze indeksu ADR bez zmian (jak w etapie 1).
- Sprawdzone ręcznie: fałszywy `systemd-run` na początku `PATH` (zapisuje argumenty, sondzie odpowiada samymi `ok`) dla `node scripts/mutants.mjs sandbox-check`/`run --list --crate client` i `cargo xtask mutants:sandbox-check`/`mutants --list --crate client`: argumenty obu sond bajtowo równe (po zamianie PID w nazwie unitu), argumenty przebiegu równe poza parą `package.json`, `run-input/diff.patch` bajtowo równy. Na prawdziwym sandboksie: `cargo xtask mutants:sandbox-check` → `mutants: the sandbox holds (19 checks)`; `cargo xtask mutants --list --crate client` → exit 0 (diff względem `main` to tylko kod `#[cfg(test)]` z etapu 2, więc „No mutants to filter”); `cargo xtask mutants --list --all --crate client --file 'crates/media_tagger_client/src/search/grammar.rs'` wypisuje mutanty; `bun run mutants:sandbox-check` przechodzi przez `package.json`; lock znika po każdym przebiegu.
- Nie uruchomione: pełny przebieg mutantów (bramka go nie wymaga), `mutants:install` (sieć, przebudowa narzędzi), Ctrl-C/SIGTERM i strażnik 30 s na żywym przebiegu (pokryte testami `supervise` i flagi sygnału).
- Bramki: `cargo xtask rust:fmt`, `cargo xtask rust:clippy`, `cargo nextest run … -p xtask` (107/107), `bun run quality` (exit 0), `cargo xtask lock:sources` (700 pakietów), `git diff --check`. `Cargo.lock` i `bun.lock` bez zmian.
- `/review-changes`: runda 1 — 1 znalezisko P3 (linia statusu ADR 0073 mówiła „the same sandbox arguments”, a z `REPO_INPUTS` trybu `run` celowo wypadł `package.json`; poprawione). Stability i tooling bez znalezisk; sonda porównana bajtowo z JS (1465 B).

**Etap 4** (hash dopisuje następny etap). Biblioteki E2E bez okna i `measure`: w `src-gpui/xtask/src/` `seed/{mod,png,timeline,large}.rs` (wszystkie seedy, `plain_png` bajt w bajt, CRC-32 i Adler-32, czasy także przed epoką, `large:<n>` zapisywane kilkoma wątkami, odmowy), `fixtures.rs` (ikony posortowane bajtowo, ffmpeg z tymi samymi argumentami, szablon kodowany raz na proces i katalog, kopiowany z `create_new`), `display.rs` (`assert_private_display` z wstrzykiwanym `proc_root` i uid, `capture_display`), `session_files.rs` (`session_roots`, `media_path`, `copy/corrupt/touch_media`, `seed_session_media`, `thumbnail_file_count`, `process_alive`, `read_db`/`query_db` przez `rusqlite` `SQLITE_OPEN_READ_ONLY` bez `immutable`), `scenarios.rs` z `data/scenarios.json` (32 wpisy `{description, theme, seed}`, wygenerowane z `scenarios/*.js` i `scenarios.json`, `deny_unknown_fields`), `measure/{mod,fingerprint,frames,memory}.rs` (komenda `cargo xtask measure fingerprint|frames|memory`) i `fsx.rs` (leksykalne `normalize/resolve/relative` jak `path` Node, nazwy errno z komunikatami Node, `os.tmpdir()`, czasy przed epoką przez `File::set_times`, sortowanie po jednostkach UTF-16). `package.json`: `measure` → `cargo xtask measure --`. Usunięty `e2e/gpui/measure.js`; `e2e/gpui/measure-support.js` i jego test okrojone do statystyk logu klatek (zob. niżej). Z `media_tagger_client/src/scenario.rs` usunięte testy czytające `seed.js`, `scenarios/*.js` i `scenarios.json`, a test osi czasu przemianowany (`the_timeline_scenarios_start_on_the_timeline_seed_and_nothing_else`); komentarze wskazują xtask. `REPO_INPUTS` mutantów bez `e2e/gpui` (skan potwierdza, że core i klient nic z tego katalogu nie czytają), złoty wektor `bwrap` trybu `run` bez tej jednej pary `--ro-bind`. Odstępstwa i ustalenia:
- `e2e/gpui/measure-support.js` zostaje, ale tylko z `parseFrameLog`, `percentile`, `frameStats`: importuje je JS-owy spec `specs/scale.js` (statyczny import runnera `gpui-e2e.js` psułby także tier `core`). Fingerprint i pamięć (kod i testy) usunięte, bo ich nikt już nie woła; plik z jego trzema testami znika w 6b razem z `scale.js`.
- Seedy, fixtures, display i pliki sesji nie są wołane przez żadną komendę (sterownik JS ma własne kopie do 6b): moduły w `main.rs` mają `#[allow(dead_code)]` z komentarzem, a ich testy są jedyną drogą użycia. `profile_directory` (i stałe `SCRATCH_PREFIX`, `EXPECTED_IDENTIFIER`) mieszkają na razie w `session_files.rs`; etap 5a przenosi je do `gpui_control/scratch`.
- `measure`: błąd użycia (nieznana podkomenda, zła liczba argumentów, liczba niecałkowita) kończy się kodem 64 (konwencja xtask z etapów 1–2) zamiast 1 jak wyjątek w Node; błędy odczytu (`ENOENT: no such file or directory, realpath …`, zła linia logu klatek) dalej 1, z tym samym tekstem. Pomoc: `Usage: cargo xtask measure <command>`. JSON: liczby całkowite bez `.0` (własny `number()`), `toFixed` jako dokładna arytmetyka na rozwinięciu dziesiętnym (remisy w górę; 190 wartości z `toFixed` Node w `measure/to_fixed.golden.tsv`), klucze statusu procesu w kolejności pliku, odczyt logu przed walidacją liczb jak w JS.
- `startup-roots`: czasy plików to chwila kopiowania (JS też ich nie przypina), więc cyfra kontrolna seedu pomija mtime tego seedu; pozostałe seedy (`control`, `duplicates`, `timeline`, `broken`, `tags`, `large:12`) porównywane z mtime. Pliki z ffmpeg (`.gif`, `.mp4`) tylko po nazwie, kolejności i czasie.
- Testy, których nie da się wyrazić typami Rusta, odpadły: kolor spoza 0..255 w `plain_png` (typ `[u8; 3]`), ścieżka mediów niebędąca napisem, `truncate`/`offset` niecałkowite lub ujemne (typy `u64`, `f64` tylko dla czasu). `touch_media` zachowuje `Number.isFinite`. `process_alive` bierze `i64`.
- D7: nie portowane kroki `gpui` ani `timeline-steps.js`; test `the_hover_point_of_the_timeline_scenarios_names_a_month_no_rounding_can_change` (z `seed.test.js`) przeniesiony do `seed/timeline.rs` ze współrzędnymi z JS (szyna 4..896, 40%, +2 = 363). Zamiast `xtask::seed::SEEDS` = `Seed::name()` jest test zbiorów w `scenarios/tests.rs` z wyczerpującym `match` po wariantach `Seed` (nowy wariant = błąd kompilacji). Tymczasowy test „JSON = pliki JS” (`the_json_catalogue_says_what_the_javascript_files_say`) znika w 6b razem z `e2e/gpui/scenarios/`.
- Reguły `.claude/rules/testing-e2e.md` i `gpui-port.md` mówią teraz „cztery miejsca do 6b” (JS: plik i `scenarios.json`; Rust: `SCENARIOS` i `data/scenarios.json`) i dostały globy nowych plików; nowe pliki strażników (`display.rs`, `session_files.rs`) dopisane do listy chronionych w `CLAUDE.md` (D6). `.claude/agents/review-conventions.md`, `review-tooling.md`, `.claude/skills/audit/references/batches.json` (zdanie o „trzech miejscach”) zostają do 6b, jak w planie; `gpui-architecture.md` (opis pomiaru z `bun run measure`, które nadal działa przez `package.json`) do etapu 7.
- `Cargo.lock`: tylko wpis `xtask` (+6 linii: `crc32fast`, `image`, `media_tagger_client`, `rusqlite`, `serde`, `sha2`), dopisany przez `cargo update --workspace --offline` (bez zmiany wersji czegokolwiek); `sha2 = "0.10"` i `crc32fast = "1"` podane wprost (nie ma ich w `[workspace.dependencies]`), `media_tagger_client` tylko jako dev-zależność (D5, D7). `rusqlite` jest zwykłą zależnością, więc pierwszy `cargo xtask` po tej zmianie buduje też bundlowany SQLite w grafie xtask. `bun.lock` bez zmian; `cargo tree` core i klienta bez zmian (bez `gpui`, `wgpu`, `tauri`, `gtk`, `webkit`, `libmpv`).
- Zapisane przed usunięciem JS (złote wyniki z `node`, v26): sha256 `plainPng(64,[200,60,60])` = `5107217fb464b4a580f1622f37e38028ad30dacb3907e64af594cc2c0c534528`, `plainPng(8,[1,2,3])` = `f434fdcf42aeeae6b1bf8eb7f3279922e63721537b879a3a69bc3a128dcb2af2`, `plainPng(1,[1,2,3])` w całości (70 bajtów) w `seed/png.rs`; `timelineSeedFiles()` (120 wierszy: nazwa, sekundy, miesiąc, kolor) w `seed/timeline.golden.tsv`; cyfra kontrolna (sha256 listy `ścieżka, rozmiar, mtime, sha256 treści`) każdego seedu (`empty`, `control`, `duplicates`, `timeline`, `startup-roots`, `broken`, `tags`, `large:12`) w `seed/tests.rs`; fingerprint drzewa ASCII (`a/one.png` "1234", `a/b/two.png` "56", mtime 1600000000) = `d05afd00a2d4fbab0c3cf6a2bb46f5d6c09b5dfe5363ac5f6de617ddb448e115`, statystyki klatek (`measure/tests.rs`); wyjście `node e2e/gpui/gpui-e2e.js --list` (71 linii, sha256 `e8750939d3d91aa5668e65a55eede32fb8c5673574ec207760253ef1086da404`) w `src-gpui/xtask/tests/xtask/golden/e2e-list.txt` dla etapów 6a i 6b (nic jeszcze go nie czyta).
- Sprawdzone ręcznie: seedy `control`, `duplicates`, `timeline`, `startup-roots`, `broken`, `large:12` zapisane przez `node` (dwa świeże katalogi) i przez xtask (dwa świeże katalogi, tymczasowy test, usunięty): wszystkie 151 plików poza `.gif`/`.mp4` mają te same sha256 (`sha256sum`) w obu parach, a nazwy, rozmiary i mtime (z wyjątkiem `startup-roots`, gdzie porównane tylko nazwy i rozmiary) są równe; `cargo xtask measure fingerprint` = `node e2e/gpui/measure.js fingerprint` bajt w bajt na drzewie z linkiem do katalogu, nazwami nie-ASCII i spoza BMP (6 plików) i na drzewie ASCII; `frames` bajt w bajt dla pięciu kombinacji `[after] [upTo]` na logu z uciętą ostatnią linią; `memory` ma te same klucze i kolejność, a `bun run measure fingerprint <dir>` działa przez `package.json`; teksty błędów (brak pliku, brak katalogu, zła liczba) takie same, kody 64 zamiast 1 dla użycia; `node e2e/gpui/gpui-e2e.js --list` nie wymagał locka ani okna.
- Nie uruchomione: sesje okna (`gpui:control`, `test:e2e:gpui`; etap ich nie zmienia, lock `artifacts/gpui-control/active.lock` nie istniał), warstwa `scale`, `build:release`, `build:linux:docker`, mutanty (poza testami), `test:gpui` (adapter bez zmian).
- Bramki: `cargo xtask rust:fmt`, `cargo xtask rust:clippy`, `cargo nextest run … -p xtask` (177/177; seedy, fixtures i broken potrzebują ffmpeg i ffprobe), `cargo xtask test:client` (1765/1765), `cargo xtask lock:sources` (700 pakietów), `node --test e2e/gpui e2e/display.test.js e2e/fixtures.test.js` (136/136), `bun run quality` (exit 0), `python3 scripts/privacy-check.py`, `git diff --check`. `/review-changes`: do wykonania przez orkiestratora po tym etapie.
- `/review-changes`: runda 1 — 3 znaleziska P3 w dokumentacji (status ADR 0073 bez `e2e/gpui` w zmianie `REPO_INPUTS`; `measure` w zdaniu o prefiksie `error:` i bez niego na liście komend w `setup-and-build.md`; opis speca `scale` wskazywał `cargo xtask measure frames` zamiast `measure-support.js`), poprawione; gpui bez znalezisk.
