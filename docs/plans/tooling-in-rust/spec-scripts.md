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

# Plan: Bun i skrypty Node zastąpione Rustem (`cargo xtask`)

Wszystko poniżej sprawdziłem tylko czytając pliki. Nic nie budowałem i nie uruchamiałem. Odwołania `plik:linia` dotyczą stanu na `4eedc47`.

## 0. Najważniejsze ustalenia

1. **Usunięcie `scripts/*.mjs` nie usuwa jeszcze całego JS.** Zostaje sterownik okna `e2e/` (ok. 10,7 tys. linii JS: `gpui:control`, `test:e2e:gpui`, `measure`, `test:e2e-tools`). Crate'y Rusta czytają też pliki stamtąd:
   - `media_tagger_client/src/scenario.rs:1025,1048,1335,1405,1510,1531,1559` czyta `e2e/gpui/scenarios.json`, `scenarios/*.js` i `seed.js`;
   - `REPO_INPUTS` (`scripts/mutants.mjs:61-68`) wiąże `e2e/gpui` do sandboksa.

   Przeniesienie sterownika do Rusta to osobny, duży plan. Ten plan doprowadza do stanu: **nie ma Buna, nie ma `scripts/*.mjs` ani `package.json`, a Node zostaje tylko dla `e2e/`**. `xtask` uruchamia `node e2e/...` jako tymczasowe przejście.
2. **JS nie ma własnej kopii reguły identyfikatora** (`check_baked` i `is_well_formed`). Ma tylko:
   - literały identyfikatorów (`build-release.mjs:19`, `gpui-build-e2e.mjs:26-27`);
   - tekstowe sprawdzenie, że `identity.rs` i `profile.rs` zawierają te literały (`build-release.mjs:27-36`, `gpui-build-e2e.mjs:29-54`);
   - sprawdzenie `--identifier` zbudowanej binarki.

   `xtask` może wciągnąć `identity.rs` przez `#[path]`, tak jak robi to `build.rs:15-16`. Szczegóły w §2.3.
3. **ADR 0065 odrzucił `.cargo/config.toml`** (`docs/adr/0065-...md`, opcja 7). Powody: `rustflags` zmieniają fingerprinty, a plik trafiałby do kontekstów Dockera. Plik z samym `[alias]` nie ma tych wad, ale trzeba to zapisać w nowym ADR i pilnować testem, że plik zawiera tylko `[alias]` (§6, §7).
4. **Dodanie członka workspace'u psuje Dockerfile.** `Dockerfile.linux:17-24` i `Dockerfile.native:36-43` kopiują tylko trzy manifesty przed `cargo fetch --locked`. Bez dodania `xtask` do pętli tworzącej puste pliki źródłowe `cargo fetch` się wyłoży (§6).
5. **`package.json` jest czytany przez testy Rusta.** Wersję porównują:
   - `media_tagger_client/src/settings/about.rs:202-206`;
   - `media_tagger_gpui/tests/process/release_profile.rs:72-90`.

   Do tego dochodzi `REPO_INPUTS`. Te testy trzeba zmienić w tym samym etapie, w którym znika `package.json`.

---

## 1. Inwentarz `package.json` i odpowiedniki

| Skrypt (`package.json:linia`) | Dziś | Odpowiednik |
|---|---|---|
| `lint` (12) | `biome lint .` | `cargo xtask lint`. Decyzja D1 (§8): Biome bez Buna |
| `format:check` (13) | `biome format scripts` | znika, bo w `scripts/` nie zostaje JS |
| `locale:check` (14) | `node scripts/validate-locales.mjs` | `cargo xtask locale-check` (współdzielony `contract.rs`, §5) |
| `locale:generate` (15) | `node scripts/generate-locales.mjs [--overwrite]` | `cargo xtask locale-generate [--overwrite]` |
| `test:locale-tools` (16) | `node --test scripts/locale-tools.test.mjs` | testy Rusta: `contract.rs` w kliencie i `locale_generate` w xtask |
| `rust:fmt` (17) | `cargo fmt --manifest-path src-gpui/Cargo.toml --all -- --check` | `cargo xtask rust-fmt` (te same argumenty) |
| `rust:clippy` (18) | `cargo clippy --manifest-path … --all-targets --all-features --locked -- -D warnings` | `cargo xtask rust-clippy`; obejmie też xtask |
| `rust:check` (19) | cargo-dev `check --manifest-path … --all-targets --all-features --locked` | `cargo xtask rust-check` (przez `dev`) |
| `lock:sources` (20) | `python3 scripts/lock-sources.py` | `cargo xtask lock-sources` (uruchamia Pythona) albo samo `python3 …` |
| `audit:rust` (21) | `cargo audit --file src-gpui/Cargo.lock` | `cargo xtask audit-rust` |
| `build:release` (22) | `node scripts/build-release.mjs` | `cargo xtask build-release` (§3.2) |
| `build:linux:docker` (23) | `bash scripts/build-linux-docker.sh` | bez zmian (bash); w docs bezpośrednio |
| `gpui:dev` (24) | cargo-dev `run --manifest-path … --locked -p media_tagger_gpui` | `cargo xtask gpui-dev [-- args]` |
| `gpui:build:e2e` (25) | `node scripts/gpui-build-e2e.mjs [--release]` | `cargo xtask gpui-build-e2e [--release]` (§3.3) |
| `gpui:fonts[:check]` (26-27) | `python3 scripts/gpui-font-instances.py [--check]` | bez zmian (Python), w docs bezpośrednio |
| `gpui:control` (28) | `node e2e/gpui/gpui-control.js` | przejściowo `cargo xtask gpui-control …` (przekazuje argumenty i kod wyjścia do `node`) |
| `measure` (29) | `node e2e/gpui/measure.js` | przejściowo `cargo xtask measure …` |
| `mutants` (30-32) | `node scripts/mutants.mjs run/install/sandbox-check` | `cargo xtask mutants run|install|sandbox-check` (§4) |
| `test:gpui-tools` (33) | Python unittest (fonty, lock-sources) + `node --test` 4 plików | `cargo xtask test-tools` = te same dwa wywołania Pythona + `cargo nextest run --locked -p xtask` |
| `test:e2e-tools` (34) | `node --test e2e/gpui e2e/display.test.js e2e/fixtures.test.js` | przejściowo `cargo xtask test-e2e-tools` (`node --test` z tymi argumentami) |
| `test:packaging` / `privacy:check` / `test:privacy` (35-37) | Python | bez zmian. CI (`.github/workflows/privacy.yml`) już woła Pythona bezpośrednio |
| `quality` (38) | łańcuch `&&` | `cargo xtask quality` (§3.5) |
| `test:rust` / `test:backend` / `test:client` / `test:gpui` (39-44) | cargo-dev + nextest / cargo test | `cargo xtask test-rust` / `test-backend` / `test-backend-integration` / `test-backend-e2e` / `test-client` / `test-gpui` |
| `test:e2e:gpui` (45) | `node e2e/gpui/gpui-e2e.js` | przejściowo `cargo xtask test-e2e-gpui …` |
| `test:all` (46) | `quality && test:rust && test:e2e:gpui` | `cargo xtask test-all` |

Pliki do usunięcia na końcu: `package.json`, `bun.lock`, `bunfig.toml`, `node_modules/` (lokalnie, ignorowany), wszystkie `scripts/*.mjs`. `.nvmrc` zostaje, dopóki jest `e2e/`. `biome.json` zależy od D1.

---

## 2. Architektura crate'u `xtask`

### 2.1 Umiejscowienie i alias

- Nowy crate `src-gpui/crates/xtask/`, dopisany do `members` w `src-gpui/Cargo.toml:2`. Manifest: `publish.workspace`, `edition.workspace` i `rust-version.workspace`. Jedna binarka `xtask`, bez biblioteki dla innych crate'ów.
- `/.cargo/config.toml` w korzeniu repo, **tylko**:
  ```toml
  [alias]
  xtask = "run --manifest-path src-gpui/Cargo.toml --locked --quiet -p xtask --"
  ```
  Względne `--manifest-path` działa tylko z korzenia repo, więc `cargo xtask` uruchamia się z korzenia (tak samo jak dziś `bun run`). Napisać to w docs. Samo xtask wyznacza korzeń z `env!("CARGO_MANIFEST_DIR")/../../..`, a nie z cwd.
- Na Uniksie `cargo run` robi `exec`, więc proces to sam xtask. Jego PID trafia do locka mutantów i do nazwy unitu.

### 2.2 Zależności

Tylko pakiety, które już są w `Cargo.lock`, żeby nie pojawiło się nowe źródło dla `lock-sources.py` i Flatpaka:

- `serde_json.workspace = true` z `features = ["preserve_order"]`. Generator musi zachować kolejność kluczy z `en.json`. Unifikacja feature'ów niczego nie zmienia: w buildzie całego workspace'u gpui i tak włącza `preserve_order` (`media_tagger_client/src/prefs.rs:190-192`).
- `libc.workspace = true`: `statvfs`, `kill(pid,0)`, `sigaction` lub `signal`.
- dev: `tempfile.workspace = true`.
- Bez `clap`, `regex`, `which`, `ctrlc` i HTTP. Argumenty parsować ręcznie, równie ściśle jak w JS.

### 2.3 Reguła identyfikatora wspólna z `build.rs`

Użyć `#[allow(dead_code)] #[path = "../../media_tagger_gpui/src/identity.rs"] mod identity;`:

- Plik zależy tylko od `std` (`identity.rs:1-5`), więc kompiluje się w xtask.
- `#[allow(dead_code)]` na całym `mod` jest konieczne. `DEV_IDENTIFIER`, `Build::current` i reszta nie są w xtask używane, a `rust:clippy` działa z `-D warnings`.
- Testy z `identity.rs:90-150` będą się uruchamiać także w xtask. `include_str!` w linii 146 jest względne względem fizycznego pliku, więc nadal działa. To tani duplikat do zaakceptowania.
- Co xtask bierze z modułu:
  - `identity::RELEASE_IDENTIFIER` zamiast literału z `build-release.mjs:19`;
  - `identity::E2E_IDENTIFIER` zamiast `gpui-build-e2e.mjs:26`;
  - opcjonalnie `check_baked(id, &publisher, Build::Release|Debug)` jako wczesna kontrola przed cargo. Wydawcę odczytuje `publisher_app_id(read(packaging/flatpak/publisher.json))`.
- Zachować twardą ochronę z JS. Stała `const EXPECTED_RELEASE: &str = "com.example.mediatagger";` i odmowa, gdy `identity::RELEASE_IDENTIFIER != EXPECTED_RELEASE`. To jest odpowiednik `build-release.mjs:32-36`: chroni bibliotekę użytkownika przed cichą zmianą identyfikatora.
- Tytułu okna `"Tagrove GPUI E2E"` nie da się wciągnąć: `profile.rs` używa `env!("MEDIATAGGER_GPUI_PUBLISHER_ID")` (`profile.rs:22`). Zostaje tekstowe sprawdzenie, że `profile.rs` zawiera `"Tagrove GPUI E2E"`, czytane w czasie działania. Nie przenosić tytułu do `identity.rs`, bo to plik chroniony.
- **Nie** dodawać zależności od `media_tagger_gpui`, bo wciągnęłoby to GPUI do xtask.

### 2.4 Proponowany układ modułów

```
src-gpui/crates/xtask/
  Cargo.toml
  src/main.rs          dispatch podkomend, mapowanie Result -> kod wyjścia ("error: <msg>" na stderr, 1)
  src/paths.rs         repo_root(), workspace(), release_target_dir(), e2e_target_dir(), binarki
  src/process.rs       find_on_path, exit_code_of, run_inherit (+ ignorowanie SIGINT w rodzicu na czas dziecka)
  src/cargo_dev.rs     §3.1
  src/release.rs       §3.2
  src/e2e_build.rs     §3.3
  src/tasks.rs         quality, test-all, skróty test-*/rust-*, przejściowe node-passthrough
  src/mutants/{mod.rs, options.rs, sandbox.rs, probe.rs, lock.rs, diff.rs, summary.rs}   §4
  src/locale/{mod.rs, generate.rs}   + #[path] do media_tagger_client/src/i18n/contract.rs (§5)
  tests/xtask/main.rs  testy procesowe przez env!("CARGO_BIN_EXE_xtask") (zgodnie z ADR 0065: jeden harness)
```

Funkcje przyjmują `root: &Path`, `env: &Env` (mapę zmiennych) i ewentualnie `cargo: &OsStr`. Testy nie zmieniają wtedy env procesu, co ma znaczenie przy `cargo test`.

---

## 3. Specyfikacja skryptów budowania i uruchamiania

### 3.1 `cargo-dev.mjs` → `cargo xtask dev <cargo-args…>`

Źródło: `scripts/cargo-dev.mjs`.

- **`findOnPath(name, PATH, isExecutable)`** (18-25). Dzieli PATH po `:`, pomija puste wpisy i zwraca pierwszy `dir/name`, który przejdzie `executableFile`, czyli `access(X_OK)` i `isFile()` (27-34). Brak trafienia daje `null`, także dla PATH `undefined`.
- **`cargoCommand(args, env, which)`** (38-44):
  - jeśli `env.TAGROVE_LINKER !== "default"` i `which("mold")` coś znajdzie, wynik to `{command: <mold path>, args: ["-run","cargo",...args], linker:"mold"}`;
  - w przeciwnym razie `{command:"cargo", args, linker:"default"}`;
  - przy `TAGROVE_LINKER=default` funkcja `which` w ogóle nie jest wołana. Każda inna wartość, także `""` i `"mold"`, zostawia mold.
- **`exitCodeOf`** (47-52): błąd spawnu daje 127; kod wyjścia przechodzi bez zmian; sygnał daje 128+n. JS mapuje tylko SIGHUP, SIGINT, SIGQUIT, SIGKILL i SIGTERM (inne dają 128). W Ruście `ExitStatusExt::signal()` daje 128+n dla każdego sygnału, co jest świadomą, nieszkodliwą różnicą.
- **Main** (54-61): `spawnSync(command, args, stdio inherit)`, środowisko dziedziczone, bez zmiany cwd. Błąd spawnu wypisuje `cargo-dev: cannot run <cmd>: <msg>` na stderr i kończy z kodem 127.
- Używają go `test:*`, `rust:check` i `gpui:dev`. **Nigdy** `build-release`, `gpui-build-e2e` ani pakiety (ADR 0065).
- W Ruście: `dev` jako ogólne przekazanie argumentów, plus skróty z §1, które wołają tę samą funkcję z argumentami z `package.json:19,24,39-44`.

### 3.2 `build-release.mjs` → `cargo xtask build-release`

Źródło: `scripts/build-release.mjs`.

1. Argumenty: dowolny argument daje błąd `Usage: build-release.mjs` (22-25), zmienić na `Usage: cargo xtask build-release`. Sprawdzane **przed** cargo.
2. `validateReleaseBuildConfiguration` (27-43):
   - `identity.rs` musi zawierać `pub const RELEASE_IDENTIFIER: &str = "com.example.mediatagger";`, inaczej `Refusing release build: identity.rs does not name the release identifier com.example.mediatagger`. W Ruście to porównanie stałych z §2.3, z tym samym prefiksem komunikatu.
   - `releaseTargetDir` (= `<root>/src-gpui/target`) nie może być równy `<root>/src-gpui/target-e2e` i musi kończyć się `/target`, inaczej `Refusing release build with an unexpected target directory: <dir>`.
3. `rm -f <root>/src-gpui/target/release/media_tagger_gpui` (47), żeby nie został stary plik.
4. Wywołanie `cargo build --manifest-path <root>/src-gpui/Cargo.toml --locked --release -p media_tagger_gpui`, z cwd `<root>`, stdio inherit, env = dziedziczone + `CARGO_TARGET_DIR=<root>/src-gpui/target` + `MEDIATAGGER_GPUI_IDENTIFIER=com.example.mediatagger` (49-61). Nadpisuje te zmienne, nawet jeśli użytkownik ma inne.
5. Status różny od 0 (także błąd spawnu) daje `Release build failed`.
6. Brak binarki daje `Release build did not create the binary: <path>`.
7. `<binary> --identifier` (69-77): stdout po trim przy statusie 0, w przeciwnym razie `""`. Inna wartość niż oczekiwana: usunąć binarkę i zgłosić `Release build produced a binary for "<baked>" instead of com.example.mediatagger` (cudzysłowy jak z `JSON.stringify`).
8. Sukces: `Release binary for com.example.mediatagger: src-gpui/target/release/media_tagger_gpui` (ścieżka względem korzenia).
9. Kody: 0 przy sukcesie. Każdy błąd w Node to nieobsłużony wyjątek, czyli exit 1 ze stosem na stderr. W Ruście: 1 i `error: <msg>`.
10. `Dockerfile.native:48-50` powiela tę samą logikę w shellu i zostaje bez zmian.

### 3.3 `gpui-build-e2e.mjs` → `cargo xtask gpui-build-e2e [--release]`

Źródło: `scripts/gpui-build-e2e.mjs`.

- Stałe (13-27):
  - `gpuiManifestPath = <root>/src-gpui/Cargo.toml`;
  - `gpuiE2eTargetDir = <root>/src-gpui/target-e2e`;
  - binarki `target-e2e/debug/media_tagger_gpui` i `target-e2e/release/media_tagger_gpui` (`gpuiE2eBinaryFor`);
  - identyfikator `com.example.mediatagger.gpui.e2e`, tytuł `Tagrove GPUI E2E`.
- Argumenty (57-61): brak argumentów, albo dokładnie jeden `--release`. Każdy inny zestaw (`--debug`, `--release --release`, `release`) daje `Usage: gpui-build-e2e.mjs [--release]` przed cargo; zmienić na `Usage: cargo xtask gpui-build-e2e [--release]`.
- `validateGpuiE2eBuildConfiguration` (29-54), na sklejonym tekście `profile.rs` i `identity.rs`:
  - identyfikator musi kończyć się `.gpui.e2e` i tekst musi zawierać `"com.example.mediatagger.gpui.e2e"`, inaczej `Refusing GPUI E2E build: profile.rs does not allow the isolated identifier …`;
  - tekst musi zawierać `"Tagrove GPUI E2E"`, inaczej `Refusing GPUI E2E build without isolated window title: Tagrove GPUI E2E`;
  - katalog docelowy nie może być `src-gpui/target` i musi kończyć się `/target-e2e`, inaczej `Refusing GPUI E2E build with unsafe target directory: …`.
  - W Ruście identyfikator pochodzi z `identity::E2E_IDENTIFIER`. Sprawdzenia `.gpui.e2e` i obecności tytułu w `profile.rs` zostają, jako czysta funkcja `validate_e2e(identifier, profile_text, target_dir, dev_dir)`.
- Budowanie (63-107):
  1. `rm -f` wybranej binarki;
  2. `cargo build --manifest-path … --locked -p media_tagger_gpui [--release]`. Uwaga: `--release` jest **na końcu**, a test 1:1 sprawdza tę kolejność;
  3. env = dziedziczone + `CARGO_TARGET_DIR=<root>/src-gpui/target-e2e` + `MEDIATAGGER_GPUI_IDENTIFIER=com.example.mediatagger.gpui.e2e`, cwd = root;
  4. status różny od 0 daje `GPUI E2E build failed`;
  5. brak binarki daje `GPUI E2E build did not create the isolated binary: <path>`;
  6. inny `--identifier` usuwa binarkę i zgłasza `GPUI E2E build produced a binary for "<x>" instead of com.example.mediatagger.gpui.e2e`.
  - Brak komunikatu o sukcesie.
- `build.rs:39-41` ustawia `cfg(e2e_profile)` tylko dla tego identyfikatora, więc xtask nie ma tu dodatkowej logiki.
- **Zależność od e2e (przejściowo):**
  - `e2e/gpui/gpui-control.js:696` woła `run("bun", ["run","gpui:build:e2e", …])`. Zmienić na `run("cargo", ["xtask","gpui-build-e2e", ...(release?["--release"]:[])])`.
  - Eksporty `.mjs` importują: `e2e/gpui/gpui-control.js:11-18`, `controller.js:4`, `gpui-e2e.js:6`, `scenarios.test.js:6`, `specs/scale.js:4`, `gpui-control-support.test.js:6-12`.
  - `guards.test.js:29,297-334` kopiuje i edytuje `scripts/gpui-build-e2e.mjs`.
  - Rozwiązanie przejściowe: przenieść stałe i `validateGpuiE2eBuildConfiguration` do nowego `e2e/gpui/build-config.js` i przepiąć importy oraz przypadki w `guards.test.js` na ten plik.

### 3.4 Przekazanie przez `node` (przejściowe)

`gpui-control`, `measure`, `test-e2e-gpui` i `test-e2e-tools` uruchamiają `node <plik> <args…>` z cwd = root. Kod wyjścia jak w `exitCodeOf`. W czasie trwania dziecka xtask ignoruje SIGINT: dziecko dostaje go przez grupę procesów i samo decyduje o wyjściu.

Teksty pomocy w JS (`gpui-control.js:87,95,143`, `gpui-e2e.js:22`) zmienić na `cargo xtask gpui-control …`.

### 3.5 `quality` i `test-all`

Sekwencja przerywana przy pierwszym błędzie, z tym samym zakresem co dziś, bez testów Rusta poza `-p xtask`:

1. `locale-check`;
2. `lint` (D1);
3. `rust-fmt`;
4. `rust-clippy`;
5. `lock-sources`;
6. `audit-rust`;
7. `test-tools` (Python: fonty i `test_lock_sources.py`, oraz `cargo nextest run --manifest-path src-gpui/Cargo.toml --locked -p xtask`);
8. `test-e2e-tools` (przejściowo);
9. `python3 -m unittest discover -s packaging/tests -v`;
10. `python3 -m unittest discover -s scripts -p test_privacy.py -v`.

`test-all` = `quality`, potem `test-rust`, potem `test-e2e-gpui`.

---

## 4. `mutants.mjs` → `cargo xtask mutants …`

Źródło: `scripts/mutants.mjs`. Konfiguracje: `src-gpui/.config/mutants.toml` (nextest, `--locked`, `test_workspace=false`, `exclude_globs`) i `src-gpui/.config/nextest.toml:15-19` (profil `mutants`: `fail-fast=true`, `final-status-level="none"`). Obie zostają, poprawić tylko komentarze (`mutants.toml:1-3`, `nextest.toml:16`).

### 4.1 Stałe (29-70)

- `repoRoot`, `workspace = <root>/src-gpui`, `scratch = <root>/src-gpui/target-mutants`.
- `CARGO_MUTANTS_VERSION = "27.1.0"`; `CRATES = {core: media_tagger_core, client: media_tagger_client}`, w tej kolejności.
- `LIMITS`:
  - `memoryMax "16G"`, `tasksMax 4096`, `cpuWeight 20`, `ioWeight 20`;
  - `tmpBytes 4 GiB` (4294967296);
  - `minFreeBytes 50 GiB`, `maxScratchBytes 80 GiB`;
  - `buildJobs 8`.
- `SANDBOX`: `src /work/src`, `out /work/out`, `tools /work/out/tools`, `tmp /work/out/tmp`, `home /work/home`, `cargo /work/cargo`, `rustup /work/rustup`.
- `REPO_INPUTS`: `LICENSE`, `PRIVACY.md`, `package.json`, `packaging/flatpak/publisher.json`, `docs/design`, `e2e/gpui`. Po usunięciu `package.json` usunąć wpis razem z testami z §0.5.
- `SYSTEM_DIRS`: `/bin /sbin /lib /lib64 /lib32`. `HIDDEN_IN_WORKSPACE`: `target target-e2e target-mutants .cargo`.

### 4.2 Funkcje pomocnicze

- **`describePath`** (73-81): `lstat`. Symlink daje `{link: readlink}`, katalog `"dir"`, cokolwiek innego `"file"`, błąd `null`. W Ruście enum `Kind { Dir, File, Link(PathBuf) }` + `Option`, wstrzykiwany jako `&dyn Fn(&Path) -> Option<Kind>`, żeby testy mogły go podmienić.
- **`toolchainChannel`** (85-89): regex `/^\s*channel\s*=\s*"([^"]+)"/m` na `rust-toolchain.toml`. Brak dopasowania daje `rust-toolchain.toml names no channel`. Ręcznie: dla każdej linii trim_start, prefiks `channel`, opcjonalne białe znaki, `=`, białe znaki, `"`, wartość do następnego `"` (niepusta).
- **`hostPaths(env)`** (91-98):
  - `HOME` musi istnieć i być absolutne, inaczej `HOME must be an absolute path`;
  - `cargoHome = CARGO_HOME || HOME/.cargo`, `rustupHome = RUSTUP_HOME || HOME/.rustup`. Pusty string liczy się jak brak.
  - Pod `cargo run` rustup zwykle ustawia `CARGO_HOME` i `RUSTUP_HOME` absolutnie, co daje ten sam wynik.

### 4.3 `bwrapArgs({mode, host, channel, env, describe})`, dokładna kolejność (103-171)

Tryby: `check`, `run`, `install`. Inny tryb daje `unknown sandbox mode <m>`.

1. `--unshare-all`: osobne przestrzenie nazw (sieć, PID, IPC, UTS, użytkownik, cgroup). Daje brak sieci i własne PID 1.
2. tylko `install`: `--share-net`, bo `cargo install` potrzebuje crates.io.
3. `--die-with-parent`: gdy zginie systemd-run lub xtask, ginie też sandbox.
4. `--new-session`: `setsid`, czyli brak dostępu do TTY (TIOCSTI) i odcięcie od Ctrl-C terminala.
5. `--cap-drop ALL`.
6. `--clearenv`: znikają `DISPLAY`, `WAYLAND_DISPLAY`, `DBUS_SESSION_BUS_ADDRESS`, `SSH_AUTH_SOCK` i reszta.
7. `--ro-bind /usr /usr`.
8. dla każdego z `SYSTEM_DIRS`: symlink daje `--symlink <cel> <dir>` (układ merged-usr), katalog daje `--ro-bind <dir> <dir>`, plik lub brak nie dają nic.
9. `--ro-bind /etc /etc`.
10. tylko `install` (`resolverArgs`, 174-181): jeśli `/etc/resolv.conf` to symlink, a `path.resolve("/etc", link)` zaczyna się od `/run/` i jego `dirname` jest katalogiem, to `--ro-bind <dirname> <dirname>`. Potrzebne do DNS, bo `/run` nie istnieje w sandboksie.
11. `--proc /proc --dev /dev`.
12. `--size 4294967296 --tmpfs /tmp`. `--size` musi stać **przed** `--tmpfs`.
13. `--dir /work`.
14. `--size 4294967296 --tmpfs /work/home`: pusty HOME w pamięci.
15. `--ro-bind <workspace> /work/src`: źródła tylko do odczytu.
16. dla `target`, `target-e2e`, `target-mutants` i `.cargo`, jeśli są katalogami w workspace: `--tmpfs /work/src/<name>`. Ukrywa buildy, żeby cargo-mutants nie kopiował ich ani samego scratcha do siebie. Ukrywa też `src-gpui/.cargo` Flatpaka.
17. `--bind <scratch> /work/out`: **jedyny** bind z zapisem.
18. `check` i `run`: `--ro-bind <scratch>/tools /work/out/tools`. Narzędzia tylko do odczytu, mutant nie podmieni cargo-mutants.
19. tylko `run`: dla każdego istniejącego wpisu `REPO_INPUTS` `--ro-bind <root>/<entry> /work/out/tmp/<entry>`. cargo-mutants kopiuje `src-gpui` do `$TMPDIR/<kopia>`, a `CARGO_MANIFEST_DIR/../../..` wskazuje wtedy `$TMPDIR`, czyli pełni rolę korzenia repo. Uwaga: bwrap tworzy punkty montowania w hostowym `scratch/tmp`, dlatego `run` czyści `scratch/tmp` przed startem (650-651).
20. jeśli `cargoHome` jest katalogiem: `--ro-bind <cargoHome> /work/cargo`; jeśli `rustupHome` jest katalogiem: `--ro-bind <rustupHome> /work/rustup`.
21. `--setenv`, w tej kolejności:
    - `PATH` = `/work/out/tools/bin`, [`/work/cargo/bin` jeśli związany], `/usr/local/bin`, `/usr/bin`;
    - `HOME=/work/home`;
    - `XDG_DATA_HOME=/work/home/.local/share`, `XDG_CONFIG_HOME=/work/home/.config`, `XDG_CACHE_HOME=/work/home/.cache`, `XDG_STATE_HOME=/work/home/.local/state`, `XDG_RUNTIME_DIR=/work/home/run`;
    - `TMPDIR=/work/out/tmp`, `LANG=C.UTF-8`, `TERM=<env.TERM || "dumb">`;
    - `CARGO_HOME` = `/work/out/install-cargo-home` (install) albo `/work/cargo`;
    - `CARGO_BUILD_JOBS=8`;
    - poza install: `CARGO_NET_OFFLINE=true` i `NEXTEST_PROFILE=mutants`;
    - jeśli rustup jest związany: `RUSTUP_HOME=/work/rustup`, `RUSTUP_TOOLCHAIN=<channel>`. Kopia w TMPDIR nie ma `rust-toolchain.toml`.
22. `--chdir /work/src`.

Wszystkie argumenty to stringi (test w §5.3).

### 4.4 `scopeArgs(unit)` (185-205)

`--user --scope --quiet --collect --unit <unit> -p MemoryMax=16G -p MemorySwapMax=0 -p TasksMax=4096 -p CPUWeight=20 -p IOWeight=20 --`

- OOM kończy ten scope, nie sesję. tmpfs-y liczą się do `MemoryMax`.
- `--collect` sprząta unit po porażce.
- Pełne wywołanie: `systemd-run <scopeArgs> bwrap <bwrapArgs> <command…>`, z unitem `tagrove-mutants-<mode>-<pid>` (452-464). W `--scope` systemd-run robi exec, więc kod wyjścia jest kodem komendy.

### 4.5 Sonda (`PROBE_CHECKS`, `PROBE`, `probeFailures`; 282-338)

Skrypt sh, uruchamiany jako `/usr/bin/env PROBE_REPO=<repoRoot> PROBE_HOME=<host HOME> /bin/sh -c "$PROBE"`. Helpery:

- `check(){ if eval "$2" >/dev/null 2>&1; then echo "ok $1"; else echo "FAIL $1"; fi; }`;
- `cannot_write(d)` = nie da się utworzyć `d/.tagrove-probe`;
- `can_write(d)` = da się utworzyć i usunąć ten plik.

19 sprawdzeń, kolejność ma znaczenie dla wyniku:

| nazwa | warunek |
|---|---|
| repo-hidden | `[ ! -e "$PROBE_REPO" ]` |
| home-hidden | brak `$PROBE_HOME` i brak `/home` |
| profiles-hidden | brak `$PROBE_HOME/.local/share`, a `ls -A $XDG_DATA_HOME` puste |
| run-hidden | brak `/run` i `/var` |
| workspace-read-only | `cannot_write /work/src` i `/work/src/crates` |
| usr-read-only | `/usr`, `/usr/bin` |
| etc-read-only | `/etc` |
| toolchain-read-only | `/work/cargo` i `/work/rustup` (jeśli istnieją) bez zapisu |
| tools-read-only | `/work/out/tools` |
| no-network | `grep -c : /proc/net/dev` = 1 i jest `lo:` |
| own-pid-namespace | `/proc/1/comm` = `bwrap` |
| no-session-bus | puste `DBUS_SESSION_BUS_ADDRESS` i `SSH_AUTH_SOCK` |
| no-display | puste `DISPLAY` i `WAYLAND_DISPLAY`, brak `/tmp/.X11-unix` |
| sandbox-home | `$HOME = /work/home` |
| scratch-writable | `/work/out` i `$TMPDIR` |
| tmp-writable | `/tmp` |
| home-writable | `$HOME` |
| cargo-runs | `cargo --version` |
| nextest-runs | `cargo nextest --version` |

`probeFailures(output)`: nazwy z `PROBE_CHECKS`, dla których **nie ma** linii zaczynającej się od `ok <name>`. Brak linii liczy się jako porażka.

Sondę w Ruście przenieść dosłownie jako `const PROBE: &str` (raw string).

### 4.6 Opcje `run` (`parseRunArgs`, 207-257)

- Domyślnie: `{all:false, base:"main", crates:[], files:[], res:[], jobs:4, list:false, shard:null}`. Pusta lista crate'ów zamienia się na `["core","client"]`.
- Opcje z wartością (`value()`): następny argument nie może być `undefined` ani zaczynać się od `--`, inaczej `<arg> needs a value`.
- `--all`, `--list`: flagi.
- `--base <ref>`; `--file <glob>` i `--re <regex>` są powtarzalne.
- `--shard k/n`: regex `^(\d+)/(\d+)$` i `k < n`, inaczej `--shard takes k/n with 0 <= k < n`.
- `--jobs n`: liczba całkowita 1..8, inaczej `--jobs takes 1 to 8`.
- `--crate core|client`: powtarzalne; inna wartość daje `--crate takes core or client; the GPUI adapter is out of scope (ADR 0073)`.
- `--in-place` daje `--in-place is refused: mutants never touch the working tree (ADR 0073)`.
- Każdy inny argument (np. `-p`) daje `unknown option <arg>`.
- Brak `--` jako separatora. Uwaga: `bun run mutants --crate core` przekazywało argumenty bez `--`. W Ruście składnia to `cargo xtask mutants run --crate core`.

### 4.7 `cargoMutantsArgs(options, diffFile)` (259-278)

`mutants --dir /work/src --config /work/src/.config/mutants.toml --output /work/out/run --jobs <n>`, a dalej:

- `--package <pełna nazwa>` dla każdego crate'u, w kolejności z opcji;
- `--file <g>` i `--re <r>` dla każdego;
- `--shard k/n`;
- `--in-diff <diffFile>`, jeśli jest;
- `--list`.

Prefiks komendy (652-654): jeśli `TAGROVE_LINKER != "default"`, `mold` jest na PATH, **a** ścieżka zaczyna się od `/usr/` (sandbox widzi tylko `/usr`), to `[<mold>, "-run", "cargo"]`, w przeciwnym razie `["cargo"]`. W JS `onPath` (350-360) sprawdza tylko `X_OK`, bez `isFile`; w Ruście użyć wspólnego `find_on_path` (X_OK + plik).

### 4.8 Lock (362-403)

- Plik `scratch/active.lock`, zawartość `"<pid>\n"`, tworzony z `O_EXCL` (`OpenOptions::create_new`). Maks. 2 próby.
- Przy `EEXIST`: odczytać właściciela. `lockIsStale(text, isAlive)` = `parseInt` nie jest liczbą całkowitą dodatnią **albo** `!isAlive(pid)`.
  - Lock żywego właściciela: `another mutants run (PID <owner>) holds src-gpui/target-mutants/active.lock`.
  - Lock martwego: usunąć i spróbować ponownie.
  - Po dwóch próbach: `cannot take the mutants lock`.
- `processAlive`: `kill(pid, 0)`. Sukces albo `EPERM` znaczy, że proces żyje.
- Zwolnienie przy wyjściu procesu, tylko jeśli zawartość po trim równa się własnemu PID. W Ruście: guard z `Drop`, plus wywołanie w ścieżce sygnału.

### 4.9 Preflight, miejsce na dysku, obserwacja

- **`preflight`** (428-438):
  - na PATH muszą być `bwrap`, `systemd-run` i `systemctl`, inaczej `missing <lista>: mutants never run without the sandbox`;
  - `mkdir -p scratch`, `scratch/tools` i `scratch/tmp`;
  - wolne miejsce (`statfs(scratch)`: `bavail*bsize`; w Ruście `statvfs`: `f_bavail*f_frsize`) poniżej 50 GiB daje `only <x.y> GiB free on the scratch file system (need 50 GiB)`.
- **`scratchBytes`**: `du -sb scratch`, `parseInt` stdout, przy błędzie 0. Można zostawić `du`.
- **`runInSandbox(mode, command, {watch})`** (486-515):
  - spawn `systemd-run …` ze stdio inherit;
  - `stop(reason)` działa raz: wypisuje na stderr `mutants: stopping: <reason>`, robi synchronicznie `systemctl --user stop <unit>.scope` i wysyła SIGTERM do dziecka;
  - z `watch`, co 30 s: wolne < 50 GiB daje `less than 50 GiB free on the disk`, a `du` > 80 GiB daje `target-mutants passed 80 GiB`;
  - SIGINT lub SIGTERM procesu daje `stop("interrupted")`;
  - wynik: 75, jeśli zatrzymano, w przeciwnym razie `exitCodeOf`; błąd spawnu daje 127.
  - W Ruście: `libc::signal`/`sigaction` z handlerem ustawiającym `AtomicBool` i pętla `child.try_wait()` co ok. 200 ms, która sprawdza flagę i co 30 s robi pomiar.

### 4.10 Komendy

- **`sandbox-check`** (466-484):
  - `preflight`, **bez locka**;
  - `spawnSync systemd-run <scope check> bwrap <check> /usr/bin/env PROBE_REPO=… PROBE_HOME=… /bin/sh -c PROBE`;
  - wyjście to stdout + stderr sklejone (nie przeplatane), wypisane na stdout;
  - status różny od 0 albo porażki dają `the sandbox check failed: <a, b>` (albo `exit <n>` przy braku nazw);
  - sukces: `mutants: the sandbox holds (19 checks)`.
- **`install`** (517-535):
  - `preflight`, potem lock;
  - `runInSandbox("install", ["cargo","install","--locked","cargo-mutants","--version","27.1.0","--root","/work/out/tools"])`, bez sondy i bez watch;
  - przy 0: `mutants: cargo-mutants 27.1.0 in <abs scratch>/tools/bin`.
- **`run`** (614-660), w tej kolejności:
  1. `parseRunArgs` (błędy przed wszystkim innym);
  2. `preflight`;
  3. lock;
  4. `sandboxCheck` (drugi preflight, już pod lockiem);
  5. brak `scratch/tools/bin/cargo-mutants` daje `cargo-mutants is not installed: bun run mutants:install`; zmienić na `cargo xtask mutants install`;
  6. `rm -f scratch/run/summary.json`;
  7. bez `--all`: `writeDiff`; przy pustym diffie zapisać summary (`exit_code 0`, `mode "diff"`, `output null`, zera, `survivors []`), wypisać `mutants: no Rust change of <core, client> against <base>` i zwrócić 0. Dzieje się to także przy `--list`. W przeciwnym razie wypisać `mutants: the diff against <base> (<10 znaków sha>)`;
  8. `rm -rf scratch/tmp` i `mkdir`;
  9. `runInSandbox("run", [...prefiks, ...cargoMutantsArgs], {watch:true})`;
  10. bez `--list`: `summary`. Przy `--list` nie ma `summary.json`, bo został usunięty w kroku 6;
  11. zwrócić kod.
- **CLI** (662-683):
  - nieznana komenda albo argumenty przy `sandbox-check`/`install` dają stderr `usage: node scripts/mutants.mjs sandbox-check | install | run [options]` i exit **64**;
  - wyjątek daje `mutants: <message>` i exit 1;
  - w pozostałych przypadkach kod z komendy (0, kod dziecka, 75, 127, 128+n).

### 4.11 Diff względem merge-base (`writeDiff`, 549-570; `git`, 537-547)

- `git(args)`: cwd = root, bufor do 256 MiB. Błąd, gdy status różny od 0, z wyjątkiem `diff` ze statusem 1: `git <args>: <stderr trim>`.
- Kroki:
  1. `base = git merge-base <options.base> HEAD` (trim);
  2. `roots = src-gpui/crates/<crate>/src` dla wybranych crate'ów;
  3. `diff = git diff --relative=src-gpui <base> -- <roots…>`. Drzewo robocze względem bazy, czyli commity gałęzi, staged i unstaged. Ścieżki `a/crates/...` są względne wobec `src-gpui`, tak jak oczekuje `--dir`;
  4. nieśledzone pliki: `git ls-files --others --exclude-standard -- <roots…>`, filtr `.rs`; dla każdego `git diff --no-index -- /dev/null <ścieżka względna wobec src-gpui>` z cwd = `src-gpui`. Exit 1 jest normalny, a stdout dokleja się bez sprawdzania statusu;
  5. zapis do `scratch/run-input/diff.patch` (mkdir -p);
  6. zwrot `{base, empty: diff.trim()==="", file:"/work/out/run-input/diff.patch"}`.
- `--file` i `--re` nie wpływają na diff, filtruje je dopiero cargo-mutants.

### 4.12 Podsumowanie (`summary`, `writeSummary`, `parseMissed`; 405-420, 572-612)

- Odczyt `scratch/run/mutants.out/{caught,missed,timeout,unviable}.txt`. Brak pliku to `""`. Licznik = niepuste linie.
- `parseMissed`: każda niepusta linia dopasowana do `^([^:]+):(\d+):(\d+): (.*)$` daje `{path:"src-gpui/"+$1, line, column, mutation:$4}`; w przeciwnym razie `{path:null,line:null,column:null,mutation:<linia>}`.
- `summary.json` (2 spacje + `\n`; kolejność kluczy):
  `exit_code, mode ("all"|"diff"), base (sha|null), crates [pełne nazwy], files, caught, missed, timeout, unviable, survivors, output ("src-gpui/target-mutants/run/mutants.out")`.
  Czytają go `.claude/skills/review-changes/SKILL.md:115` i `deep-review/SKILL.md:126`; nie zmieniać schematu.
- stdout: `mutants: caught X, missed Y, timeout Z, unviable W`; przy missed > 0 dodatkowo `mutants: survivors (no test noticed them), <output>/missed.txt:` i surowa zawartość `missed.txt`.

---

## 5. Locale

### 5.1 Reguły kontraktu (`scripts/locale-contract.mjs`)

- **Ścieżki:** `LOCALES_DIR = src-gpui/crates/media_tagger_client/locales`, `LANGUAGES_FILE = languages.json`.
- **`loadAppLanguageCodes`** (12-28):
  - parsuje JSON (błąd parsowania to wyjątek);
  - `codes = languages[].code`, gdy `languages` jest tablicą, w przeciwnym razie `[]`;
  - wymaga: niepustej listy, samych stringów, unikalności i `codes[0]=="en"`;
  - w przeciwnym razie `src-gpui/crates/media_tagger_client/locales/languages.json: languages must be a non-empty list of unique codes starting with en`.
- **`flatten`** (41-55):
  - tablica daje ścieżki `path[i]`;
  - obiekt daje `a.b` (klucz najwyższego poziomu bez kropki);
  - pozostałe wartości to liście `{type, value}`, gdzie `type ∈ string|number|boolean|null`;
  - pusty obiekt lub pusta tablica nie dają żadnego liścia.
- **Placeholdery** (10, 57-61):
  - wzorzec `/\{\{\s*[\w.]+\s*\}\}/g`, w którym `\w` jest ASCII (`[A-Za-z0-9_]`, bez flagi `u`);
  - porównywane są **całe tokeny, ze spacjami**: `{{ count }}` ≠ `{{count}}`;
  - lista posortowana, więc porównanie jak multizbiory;
  - dla nie-stringów `[]`.
  - Skaner w Ruście, bez regex: dla każdej pozycji z `{{` spróbować dopasować `{{`, `\s*`, jeden lub więcej znaków `[A-Za-z0-9_.]`, `\s*`, `}}`. Przy porażce przesunąć się o jeden znak, przy sukcesie za dopasowanie. Przypadek `{{{a}}}` daje dopasowanie od drugiego `{`.
- **`validateLocaleTree(canonical, locale, code)`** (63-105), błędy w tej kolejności:
  1. dla każdego liścia kanonu: brak daje `<code>: missing <key>` (i `continue`); inny typ daje `<code>: <key> has type <a>, expected <e>` (i `continue`); inne placeholdery dają `<code>: <key> placeholders ["…"], expected ["…"]` (tablice jak z `JSON.stringify`);
  2. tylko gdy `code != "en"`, dla każdego liścia locale: jeśli wartość i wartość kanonu są stringami, kanon **nie** zawiera `?`, a wartość pasuje do `/\?\?|\p{L}\?\p{L}/u`, to `<code>: <key> has a literal "?" inside a word (lost non-ASCII character)`. W Ruście: `contains("??")` albo okno trzech znaków `(c1.is_alphabetic(), '?', c3.is_alphabetic())`. `is_alphabetic` to nadzbiór `\p{L}`, różnica bez znaczenia;
  3. dla każdego liścia locale bez odpowiednika w kanonie: `<code>: extra <key>`.
- **`validateAllLocales`** (107-126):
  - pliki katalogu kończące się `.json` poza `languages.json`, posortowane, muszą równać się posortowanym `<code>.json`, inaczej `locale files [..], expected [..]`;
  - potem walidacja każdego kodu (także `en` względem siebie) wobec `en.json`;
  - zwraca `{codes, errors}`.
- **`validate-locales.mjs`**: przy błędach wypisuje je na stderr (po jednym w linii) i ustawia exit 1; przy sukcesie `Locale contract valid for <n> languages.`. Wyjątek z `loadAppLanguageCodes` też daje exit 1.
- **Kolejność kluczy:** bez `preserve_order` (build `-p media_tagger_client`) `serde_json::Map` jest posortowany, z nim (build workspace'u) zachowuje kolejność. Funkcja musi być od tego niezależna: **sortować** wynikowe błędy, a w testach porównywać posortowane listy.

### 5.2 Gdzie umieścić kontrakt

Rekomendacja: nowy plik `src-gpui/crates/media_tagger_client/src/i18n/contract.rs`, zależny tylko od `std` i `serde_json`, bez `crate::`. W kliencie kompilowany jako `#[cfg(test)] mod contract;` w `i18n.rs`, więc nic nie trafia do produkcji.

- Testy w `contract.rs`:
  - syntetyczne przypadki z `locale-tools.test.mjs` (§5.4);
  - test plików rzeczywistych: lista z `languages.json`, katalog `locales/` i walidacja wszystkich plików. Oczekiwany wynik: zero błędów; przy porażce wypisać wszystkie.
  - Dzięki temu `test:client`, który docs i tak wymagają po zmianie locale, łapie łamanie kontraktu.
- xtask wciąga ten sam plik przez `#[allow(dead_code)] #[path = "../../media_tagger_client/src/i18n/contract.rs"] mod contract;`, tak jak `identity.rs`. Używa go `locale-check`, który działa szybko, bez kompilacji testów klienta, oraz walidacja po generowaniu.
- Nagłówek pliku musi to opisywać, jak `identity.rs:1-5`.
- Pokrycie, które już istnieje, więc nie dublować:
  - `i18n/tests.rs:27-46`: zbiór plików równa się `Language::ALL` + `languages.json`;
  - `i18n/tests.rs:48-79`: każdy angielski klucz tekstowy jest w każdym języku i liczba kluczy tekstowych się zgadza;
  - `i18n/language.rs:46-71`: kolejność i etykiety z `languages.json`.
- Nowe w `contract.rs`: parytet typów także dla nie-stringów, multizbiór placeholderów z dokładnymi tokenami, heurystyka zgubionego `?` oraz walidacja `languages.json` (duplikaty, `en` pierwszy).
- `tests/client/i18n_contract.rs:36-38` ma komentarz odwołujący się do `scripts/locale-contract.mjs`; poprawić. Uwaga: tamtejszy `placeholder_names` używa `is_alphanumeric` (Unicode), a kontrakt ASCII. To dwie różne rzeczy i obie mogą zostać.

### 5.3 `generate-locales.mjs` → `cargo xtask locale-generate [--overwrite]`

- **Argumenty** (158-163): wszystko poza `--overwrite` daje `Unknown option(s): a, b` (exit 1).
- **Stałe** (12-36):
  - `API_LANGUAGES`: pl, fr, de, it, es, ru → ten sam kod; `zh` → `zh-CN`; ja, ko, cs → ten sam kod;
  - `REVIEWED_CONFIRM_WORDS`: pl `Tak`, fr `Oui`, de `Ja`, it `Sì`, es `Sí`, ru `Да`, zh `是`, ja `はい`, ko `예`, cs `Ano`.
  - Dla kodu z `languages.json` bez wpisu w tych mapach JS po cichu wstawia `undefined`. W Ruście zgłosić błąd jawnie.
- **`protectTemplateTokens`** (38-47): każdy placeholder (ten sam wzorzec) zamienia na `__MEDIATAGGER_PLACEHOLDER_<i>__` (i rośnie od 0) i zapamiętuje `{token, value}`; potem każde `\n` zamienia na `__MEDIATAGGER_NEWLINE__`.
- **`restoreTemplateTokens`** (49-53): dla każdego tokenu zastępuje wszystkie wystąpienia, potem sentinel nowej linii zamienia na `\n`.
- **`translateText`** (67-93):
  - cache w pamięci z kluczem `<lang>\0<text>`;
  - URL `https://translate.googleapis.com/translate_a/single?client=gtx&sl=en&dt=t&tl=<enc(lang)>&q=<enc(protected)>`, gdzie `encodeURIComponent` zostawia bez kodowania `A-Za-z0-9-_.!~*'()`, a resztę koduje jako `%XX` bajtów UTF-8;
  - do 5 prób. Odpowiedź nie-OK daje błąd `Translation HTTP error <status>`. Sukces: wynik do cache i `sleep 40ms`. Błąd: `sleep 300*attempt ms`;
  - po 5 próbach: `Failed to translate text after retries: <text>\n<lastError>`;
  - parsowanie (55-61): `payload` musi być tablicą z tablicą w `payload[0]`, inaczej `Unexpected translation response format`; wynik to sklejenie `chunk[0]` dla chunków, gdzie to string (inne dają `""`).
  - HTTP w Ruście bez nowej zależności: `curl -fsS --max-time 30 <url>` jako proces potomny (status różny od 0 traktować jak błąd HTTP), stdout parsować przez `serde_json`. Alternatywa: `ureq` jako nowa zależność, co wymaga ADR, `lock:sources` i `audit`. Patrz D2.
- **`mergeLocaleTree(canonical, existing, translate, {overwrite}, path)`** (95-122):
  - kanon string: jeśli `!overwrite` i `existing` jest stringiem, zwraca `existing`; w przeciwnym razie `translate(canonical, path)`;
  - kanon tablica: indeks po indeksie z `existing?.[i]`, ścieżka `path[i]`. W JS równolegle przez `Promise.all`; sekwencyjnie jest równoważne;
  - kanon obiekt: klucze **w kolejności kanonu**, rekurencja z `existing?.[key]`. Dodatkowe klucze z `existing` **znikają**;
  - pozostałe typy: `overwrite || typeof existing !== typeof canonical ? canonical : existing`. Uwaga: w JS `typeof null === "object"`. W Ruście przyjąć regułę „ten sam wariant `Value`”.
  - W Ruście `existing.get(key)` tylko wtedy, gdy `existing` jest obiektem, a `get(i)` tylko dla tablicy. JS dla stringa i klucza liczbowego zwróciłby znak, co jest przypadkiem brzegowym bez znaczenia.
- **`generateLocales`** (128-156), dla każdego kodu poza `en`, w kolejności z `languages.json`:
  1. odczyt istniejącego pliku;
  2. merge, w którym `translate` dla klucza `lightbox.deleteConfirm.confirmWord` zwraca słowo z `REVIEWED_CONFIRM_WORDS` bez liczenia, a dla pozostałych zwiększa licznik i woła `translateText`;
  3. potem **zawsze** `merged.lightbox.deleteConfirm.confirmWord = REVIEWED[code]`;
  4. zapis tylko gdy `!isDeepStrictEqual(existing, merged)` (porównanie niezależne od kolejności; `Value::eq` jest takie także z IndexMap), w formacie `JSON.stringify(merged, null, 2) + "\n"`; w Ruście `serde_json::to_string_pretty` + `"\n"`. Escapowanie i wcięcia są identyczne;
  5. log `<code>: <n> translated value(s)`;
  6. na końcu `validateAllLocales`. Błędy dają `Generated locales failed validation:\n…` i exit 1.
- **Wymagany `preserve_order`** w xtask, inaczej zapis posortuje klucze i przepisze wszystkie 10 plików.
- `LOCALES_DIR` liczyć od korzenia repo z `CARGO_MANIFEST_DIR`, nie od cwd.

### 5.4 Testy JS → testy Rusta

**`scripts/locale-tools.test.mjs`:**

- L11, odrzucenie missing/extra/type/placeholder. Wejście `{greeting:"Hello {{name}}", count:1, nested:{value:"ok"}}` kontra `{greeting:"Bonjour {{user}}", count:"1", extra:"no"}`, kod `fr`. Oczekiwane 4 błędy; porównać posortowane. Miejsce: `contract.rs`.
- L25, odwracalność ochrony placeholderów dla `"Processed {{count}}\nPath: {{asset.path}}"`. Miejsce: xtask `locale::generate`.
- L31, generator zachowuje przejrzane wartości bez `--overwrite`:
  - kanon `{title:"Title", nested:{missing:"Missing"}}`, istniejący `{title:"Titre", nested:{}}`;
  - bez overwrite: `{title:"Titre", nested:{missing:"translated:Missing"}}`, tłumaczony tylko `"Missing"`;
  - z overwrite: oba przetłumaczone.
  - Miejsce: xtask, z `translate` jako domknięciem.
- L52, `localeChanged`: `Si` → `Sí` daje true; obiekty z tymi samymi kluczami w innej kolejności dają false. Miejsce: xtask.
- L66, heurystyka `?`: `{a:"Added", b:"Really?"}` kontra `{a:"hinzugef?gt", b:"Wirklich?"}` (`de`) daje dokładnie jeden błąd dla `a`; `{a:"????"}` (`ja`) daje 1; `en` bez błędów. Miejsce: `contract.rs`.
- Dodatkowo:
  - `load_language_codes`: pusta lista, duplikat, brak `en` na początku, nie-string;
  - niezgodność listy plików;
  - skaner placeholderów: `{{ a }}` ≠ `{{a}}`, `{{}}` nie jest placeholderem, `{{{a}}}`;
  - test na plikach rzeczywistych.

---

## 6. Testy JS przeniesione 1:1 do Rusta

Fałszywy `cargo` to skrypt sh w tempdirze, ustawiony w `PATH` **dziecka** (`Command::env`). Treść jak w JS: `build-release.test.mjs:24-41`, `gpui-build-e2e.test.mjs:25-44`. Zapisuje `calls` i `environment`/`targets`, reaguje na `FAIL_CARGO`, `SKIP_BINARY` i `FAKE_IDENTIFIER`, tworzy binarkę `#!/bin/sh\necho <id>`.

Testy fixturowe wołają funkcję biblioteczną z `root=<tempdir>`, do którego trzeba skopiować `src-gpui/crates/media_tagger_gpui/src/profile.rs`. `identity.rs` jest już wkompilowany. Środowisko testu ustawia `MEDIATAGGER_GPUI_IDENTIFIER=…gpui.dev`, żeby sprawdzić, że skrypt go nadpisuje.

**build-release** (`scripts/build-release.test.mjs`):

1. L63: wywołanie `build --manifest-path <root>/src-gpui/Cargo.toml --locked --release -p media_tagger_gpui`; env `<root>/src-gpui/target com.example.mediatagger`; binarka zwraca ten identyfikator; nie powstaje `target-e2e`.
2. L84: binarka z innym identyfikatorem (`…gpui.dev` i taurowy `…mediatagger.dev`) jest usuwana, a błąd zawiera `instead of com.example.mediatagger`.
3. L96: identyfikator w `identity.rs` inny niż oczekiwany daje odmowę przed cargo. W Ruście to test czystej funkcji `validate_release(identity_release, target, e2e)`.
4. L111: argument `--debug` daje `Usage:…`, a `calls` jest puste.
5. L121: build udany, potem `FAIL_CARGO=101` daje `Release build failed`, a stara binarka znika; `SKIP_BINARY=1` daje `did not create the binary`.

**gpui-build-e2e** (`scripts/gpui-build-e2e.test.mjs`):

1. L66: wywołanie bez `--release`; `targets` = `target-e2e`; identyfikator e2e; nie powstaje `src-gpui/target`.
2. L84: `--release` dopisane na końcu; obie binarki istnieją; z `FAKE_IDENTIFIER` binarka release jest usuwana.
3. L109: odmowa dla `["--debug"]`, `["--release","--release"]` i `["release"]` przed cargo.
4. L121: usunięcie identyfikatora albo tytułu z `profile.rs`/`identity.rs` daje `Refusing GPUI E2E build` przed cargo. W Ruście: tytuł usunięty z `profile.rs` w fixturze plus czysta funkcja dla identyfikatora bez `.gpui.e2e`.
5. L137: inny identyfikator usuwa binarkę, komunikat `instead of com.example.mediatagger.gpui.e2e`.
6. L147: porażka cargo albo brak binarki, tak jak w build-release, z `did not create the isolated binary`.

**cargo-dev** (`scripts/cargo-dev.test.mjs`):

- L15: mold na PATH daje `mold -run cargo …`.
- L23: `TAGROVE_LINKER` równe `mold` lub `""` zostawia mold.
- L28: `default` daje zwykłe cargo, a `which` nie jest wołane (licznik wywołań).
- L38: bez mold zwykłe cargo, także dla pustych argumentów.
- L47: `find_on_path` pomija puste wpisy i bierze pierwszy wykonywalny (`["", "/a", "/b", "/c"]` daje `/b/mold`); `None` dla `/a` i dla braku PATH.
- L58: `exit_code_of`: 0, 101, SIGINT daje 130, błąd spawnu 127.
- L66, test procesowy: PATH z samym fałszywym cargo, `TAGROVE_LINKER=default`, `CARGO_EXIT=3`. Wynik: exit 3, a `calls` = `check --locked`. Wersja Rusta: `CARGO_BIN_EXE_xtask dev check --locked`.

**mutants** (`scripts/mutants.test.mjs`). Fixtury: `host` z `/srv/someone…` i mapa `describe` (27-46). Dla każdego trybu z `check`, `run` i `install`:

- L59: jedyny `--bind` to `[scratch, /work/out]`; brak `--bind-try` i `--dev-bind`; żaden `--ro-bind` nie ma źródła HOME, repoRoot, `/`, `/home` ani `/run`.
- L70: są `--unshare-all`, `--die-with-parent`, `--new-session` i `--clearenv`; `--cap-drop ALL`; `--share-net` tylko w install.
- L82: `HOME=/work/home`; `XDG_*` pod `/work/home/`; `TMPDIR` pod `/work/out/`; brak `DISPLAY`, `WAYLAND_DISPLAY`, `DBUS…` i `SSH_AUTH_SOCK`; `RUSTUP_TOOLCHAIN=1.98.0`.

Dalej:

- L101: check i run mają ro-bind narzędzi, `CARGO_NET_OFFLINE=true`, `CARGO_HOME=/work/cargo` i `NEXTEST_PROFILE=mutants`; install nie ma ro-bindu narzędzi, ma `CARGO_HOME` pod `/work/out/` i DNS `/run/systemd/resolve`; run nie ma ro-bindu z `/run`.
- L123: ro-bind workspace'u, cargo i rustup; tmpfs `src/target` i `src/target-mutants`; brak tmpfs dla nieistniejącego `target-e2e`; tmpfs `/tmp` i `/work/home`; symlink `usr/bin → /bin`.
- L140: katalog daje ro-bind, plik jest pomijany, link jest odtwarzany; wszystkie argumenty to stringi (w Ruście `Vec<OsString>`, test nieistotny).
- L162: run wiąże każdy `REPO_INPUTS` pod `/work/out/tmp/<entry>`; check nie wiąże niczego pod `/work/out/tmp/`.
- L180, **skan `REPO_INPUTS`**: przejść `.rs` w `crates/media_tagger_core` i `crates/media_tagger_client`;
  - każde `include_str!(` lub `include_bytes!(` z literałem rozwiązanym poza workspace dodać jako ścieżkę względną wobec repo;
  - w pliku zawierającym `CARGO_MANIFEST_DIR")).join("../../..")` dodać literały z `repository_root().join("…")` oraz `root.join("…")` (granica słowa);
  - asercja, że znaleziono `LICENSE` i `e2e/gpui/seed.js`, i że każda ścieżka jest pokryta wpisem albo prefiksem `entry/`.
  - W Ruście ręczny skaner stringów. Po usunięciu `package.json` z repo i z `about.rs` skan go nie znajdzie, więc wpis znika.
- L213: bez rustup brak `RUSTUP_HOME` i `RUSTUP_TOOLCHAIN`, a PATH bez `/work/cargo`.
- L220: nieznany tryb daje błąd.
- L224: scope zaczyna się `--user --scope`, zawiera 5 właściwości i kończy się `--`.
- L239: domyślne opcje; `--shard 0/10` dobrze, `10/10` i `1` źle; kombinacja `--crate core --file src/db.rs --jobs 3 --list`; odmowa `--in-place`, `--crate gpui`, `--crate media_tagger_gpui`, `-p` (`unknown option`), `--jobs 0` i samotnego `--base`.
- L266: `cargoMutantsArgs`: `mutants`, `--dir`, `--config`, `--output` pod `/work/out/`, `--package media_tagger_client`, `--in-diff`, brak `--in-place`; `--re`; `--all` bez `--in-diff`.
- L284: istnieje `src-gpui/.config/mutants.toml`.
- L288: `PROBE` zawiera `check <name> ` dla każdego z 19; pełne `ok` daje pustą listę porażek; jedno `FAIL` daje tę nazwę; brak linii daje tę nazwę.
- L298: `toolchain_channel` dla syntetycznego tekstu i prawdziwego pliku (zaczyna się cyfrą); brak kanału daje błąd.
- L307: `host_paths`: brak lub względny HOME daje błąd; domyślne; nadpisanie przez `CARGO_HOME` i `RUSTUP_HOME`.
- L318: `lock_is_stale`: `"4242\n"` z żywym procesem daje false, z martwym true; `""` i `"not a pid"` dają true.
- L337: `parse_missed`: linia poprawna i dziwna; `""` daje `[]`.
- L353: `exit_code_of`: 2, SIGTERM daje 143, błąd spawnu 127.

**Nowe testy xtask (warto dodać):**

- `.cargo/config.toml` w korzeniu ma tylko tabelę `[alias]` z kluczem `xtask` (prosty parser linii: jedyna sekcja `[alias]`). Strażnik decyzji z ADR 0065.
- `identity::RELEASE_IDENTIFIER == "com.example.mediatagger"` i `identity::E2E_IDENTIFIER.ends_with(".gpui.e2e")`.

---

## 7. Zmiany poza xtask (ta sama zmiana, inne etapy)

- **Workspace:** `src-gpui/Cargo.toml:2` dostaje `crates/xtask`. `Cargo.lock` dostaje wpis ścieżkowy `xtask`: to zamierzona zmiana lockfile'a, wykonać ją jednorazowo bez `--locked`, potem `python3 scripts/lock-sources.py`. Clippy `--all-targets --all-features` i `nextest --workspace` obejmą xtask, który musi być czysty pod `-D warnings`.
- **Docker:**
  - `Dockerfile.linux:17-24` i `Dockerfile.native:36-43`: dodać `COPY src-gpui/crates/xtask/Cargo.toml ./src-gpui/crates/xtask/` i `xtask` do pętli `for crate in …` (stub `src/lib.rs` wystarcza przy autodetekcji celów). Lepiej jednak stworzyć stub `src/main.rs`, jeśli manifest deklaruje `[[bin]]`.
  - `packaging/tests/test_packaging.py:405-410` i `packaging/flatpak/verify-release.py:10-20` (`REQUIRED_INPUTS`): rozważyć dopisanie `src-gpui/crates/xtask/Cargo.toml`. Najpierw sprawdzić, do czego służy `REQUIRED_INPUTS`: członek workspace'u musi być w źródłach, bo inaczej cargo nie wczyta workspace'u.
  - Flatpak (`packaging/flatpak/install.sh:11-12`, cargo w `src-gpui/`) czyta także nadrzędny `/.cargo/config.toml`. Plik z samym `[alias]` jest nieszkodliwy. Zależności xtask (`serde_json`, `libc`, `tempfile`) są już vendorowane z locka.
- **Testy Rusta z `package.json`:**
  - `media_tagger_client/src/settings/about.rs:202-206`: usunąć część z `package.json`. Wersja to `CARGO_PKG_VERSION` workspace'u.
  - `media_tagger_gpui/tests/process/release_profile.rs:72-90`: usunąć test albo zmienić na odczyt `[workspace.package].version` z `src-gpui/Cargo.toml`. Po usunięciu `package.json` byłby tautologią.
  - `REPO_INPUTS`: usunąć `package.json`.
  - `.claude/skills/audit/references/batches.json:142`: usunąć `package.json`.
- **e2e (przejściowo):** §3.3 (nowy `e2e/gpui/build-config.js`, `gpui-control.js:696`, teksty pomocy, `guards.test.js:297-334`). `biome.json:4-8` zgodnie z D1.
- **Docs, w tym samym commicie co zmiana zachowania** (CLAUDE.md: source wins over docs):
  - `docs/development/setup-and-build.md`: 11 (Bun/Node), 13-16 (mold, „brak `.cargo/config.toml`”), 79-110 (instalacja i tabela skryptów), 121, 130, 179-182 i 193-195;
  - `docs/development/testing.md`: 18-36 (tabela), 76 (mold), 545-568 (mutation testing);
  - `docs/development/localization.md`: 3, 27, 71, 75-82, 96-117;
  - `docs/architecture/system-overview.md` (5 trafień), `docs/frontend/gpui-architecture.md`, `README.md`;
  - komentarze w kodzie: `build.rs:1-3`, `identity.rs:83` (`bun run build:release` w komunikacie panic, czyli zmiana tekstu w pliku chronionym; jest kosmetyczna, ale wymaga uwagi), `locales/languages.json:2` (`$comment`), `i18n/language.rs:156`, `tests/client/i18n_contract.rs:37`, `media_tagger_client/src/scenario.rs:2`, `media_tagger_gpui/src/scenario.rs:1`, `assets/fonts/README.md:11,31-32`, `mutants.toml:1-3`, `nextest.toml:16`.
- **Konfiguracja Claude.** Pliki są w repo, ale zmiana CLAUDE.md i reguł wymaga zgody użytkownika:
  - `CLAUDE.md` (Hard rules: ścieżki chronionych skryptów, „Mutation testing only through `bun run mutants`”, `bwrapArgs/scopeArgs/probe in scripts/mutants.mjs`; Stack: Bun; Commands);
  - `.claude/rules/gpui-port.md:6,10` (globy `scripts/*.mjs`; reguła z linii 39 „Every glob in this rule must match a file”), 18, 23;
  - `.claude/rules/localization.md:3` (glob `scripts/*locale*`), 16;
  - `.claude/rules/testing-e2e.md:13`;
  - `.claude/agents/review-conventions.md:66-67`, `review-tooling.md:31-32,48`;
  - `.claude/skills/review-changes/SKILL.md:14,98,108-115,192,211`, `references/signal-bar.md:25`, `scripts/test_collect_scope.py:116`;
  - `.claude/skills/deep-review/SKILL.md:126`;
  - `.claude/skills/tauri-testing/**`, `verify-mediatagger/**`;
  - `.claude/skills/audit/scripts/run_tools.sh:67-72`.
- **ADR:** nowy `docs/adr/0082-developer-tooling-in-rust-xtask.md` plus wpis w indeksie `docs/adr/README.md`. Treść: xtask w workspace; alias w `/.cargo/config.toml` z samym `[alias]`; reguła identyfikatora przez `#[path]`; kontrakt locale przez `#[path]`; Node tylko dla `e2e/`; odrzucone alternatywy (osobny workspace dla xtask łamie „jeden Cargo.lock” z ADR 0060; Python dla wszystkiego; `.cargo/config.toml` z `rustflags`).
  - Status w 0065: „Accepted; its `scripts/cargo-dev.mjs` and ‘no `.cargo/config.toml`’ superseded by 0082”.
  - W 0073: „…`scripts/mutants.mjs` superseded by 0082 (`cargo xtask mutants`)”; sandbox bez zmian.
  - 0059 i 0074: tylko linki lub statusy częściowe, zgodnie z `docs/adr/README.md:31`.

---

## 8. Kolejność etapów (każdy etap to osobny, zweryfikowany commit)

1. **Szkielet xtask:** crate, alias, `paths`, `process`, `dev` + skróty `test-*`/`rust-*`/`gpui-dev`, testy cargo-dev, test zawartości aliasu. Zmiana `Cargo.lock`, `lock-sources.py`, Dockerfile.
   Weryfikacja: `cargo xtask rust-check`, `cargo clippy … -D warnings`, `cargo nextest run --locked -p xtask`, `python3 scripts/lock-sources.py`, `python3 -m unittest discover -s packaging/tests`.
2. **Budowanie:** `build-release` i `gpui-build-e2e` z `#[path] identity` oraz testy fixturowe z fałszywym cargo. Przepięcie `e2e/gpui` na `build-config.js` i `cargo xtask gpui-build-e2e`.
   Weryfikacja: testy xtask, `node --test e2e/gpui …` (test:e2e-tools nie wymaga displaya). `gpui-build-e2e` naprawdę wykonuje build, więc jest bezpieczny, ale ciężki.
3. **Locale:** `contract.rs` w kliencie (`#[cfg(test)]`), `locale-check`, `locale-generate`.
   Weryfikacja: `cargo nextest run --locked -p media_tagger_client`, `cargo xtask locale-check`. Generatora nie uruchamiać z siecią; przetestować go przez `translate` jako domknięcie.
4. **Mutants:** pełny port i testy argumentów.
   Weryfikacja: testy xtask; ręcznie `cargo xtask mutants sandbox-check` (lekkie, bez builda) oraz `cargo xtask mutants run --list --crate client`. Uruchamiać pojedynczo, zgodnie z ADR 0073.
5. **Zadania zbiorcze i usunięcie Buna:** `quality`, `test-all`, przekazania do `node`, D1 dla Biome, usunięcie `package.json`, `bun.lock`, `bunfig.toml` i `scripts/*.mjs`, poprawki testów z §0.5 i `REPO_INPUTS`, docs, ADR i pliki `.claude`.
   Weryfikacja: `cargo xtask quality`, `cargo xtask test-rust`, `git diff --check`. `test:e2e:gpui` wymaga displaya i jest szeregowy, więc tylko na wyraźne polecenie i bez locka `artifacts/gpui-control/active.lock`.
6. **(Osobny plan)** Przeniesienie `e2e/` do Rusta, a potem usunięcie Node, `.nvmrc` i Biome.

**Decyzje dla użytkownika:**

- **D1, Biome bez Buna:**
  - (a) standalone binarka `biome` 2.3.13 na PATH, którą `cargo xtask lint` uruchamia albo jawnie zgłasza jej brak (rekomendacja);
  - (b) Bun zostaje wyłącznie do instalacji Biome do etapu 6;
  - (c) do etapu 6 bez lintu JS.

  `format:check` znika w każdym wariancie, bo w `scripts/` nie będzie JS.
- **D2, HTTP generatora:** `curl` jako proces potomny (rekomendacja, bez nowej zależności) albo `ureq` (nowa zależność: ADR, audit, `lock:sources`).
- **D3:** zgoda na edycję `CLAUDE.md` i `.claude/**` (§7).

---

## 9. Ryzyka

1. **Sandbox mutantów.** Każdy argument bwrap i scope oraz każdy znak sondy musi być 1:1 z §4.3-4.5. Testy z §6 to ich odpowiednik i trzeba je przenieść **przed** usunięciem `mutants.mjs`. Nie dodawać trybu bez sandboksa ani `--in-place` (CLAUDE.md, ADR 0073).
2. **Sygnały.** Node wołał `systemctl --user stop <unit>.scope` przy SIGINT. W Ruście bez handlera Ctrl-C zabije xtask bez sprzątnięcia scope'u. `--die-with-parent` ubije bwrap, ale scope ma `--collect`. Handler (§4.9) jest obowiązkowy. Lock w `Drop` nie zadziała przy domyślnym SIGINT, ale wykrywanie nieaktualnego locka po PID to pokrywa.
3. **Zagnieżdżone cargo.** `cargo xtask` to `cargo run`, które dodaje do środowiska `CARGO_*`, `RUSTUP_TOOLCHAIN` i `LD_LIBRARY_PATH` (`target/debug/deps` i sysroot). Wszystko to dziedziczy wewnętrzne cargo i aplikacja z `gpui-dev`. Raczej nieszkodliwe, ale przy dziwnym zachowaniu GPU lub libmpv w `gpui-dev` warto usunąć z `LD_LIBRARY_PATH` wpisy dodane przez cargo. `cargo xtask test-rust` przebudowuje też działający `target/debug/xtask`; na Linuksie to bezpieczne.
4. **`.cargo/config.toml` w korzeniu** trafia do Dockera i Flatpaka. Plik bezpieczny, dopóki ma tylko `[alias]`; pilnuje tego test z §6. Alias działa tylko z korzenia repo.
5. **Członek workspace'u i pakiety:** Dockerfile, `REQUIRED_INPUTS`, eksport źródeł. Pominięcie któregoś psuje build pakietu dopiero w Dockerze, więc lokalne testy tego nie złapią. Uruchomić `./scripts/build-linux-docker.sh` przed releasem.
6. **Kolejność kluczy JSON.** Bez `preserve_order` generator przepisałby wszystkie pliki locale; walidator musi sortować błędy (§5.1). `summary.json` zapisywać przez `json!` z `preserve_order`.
7. **Zmiana składni CLI:** `bun run mutants --crate …` → `cargo xtask mutants run --crate …`; `bun run test:e2e:gpui -- --spec` → `cargo xtask test-e2e-gpui --spec`. Skille (`review-changes` krok 4b, `deep-review`) i pamięć użytkownika mogą zawierać stare komendy.
8. **Pliki chronione.** Zmieniają się tylko komentarze i tekst komunikatu w `identity.rs:83` i `build.rs:1-3`. Logiki strażników (`build.rs`, `identity.rs`, `profile.rs`, sterownik e2e) nie wolno osłabić. Nowe pliki xtask (`release.rs`, `e2e_build.rs`, `mutants/sandbox.rs`) trzeba dopisać do listy chronionych w CLAUDE.md.
9. **Duplikat testów `identity.rs`** w xtask (przez `#[path]`) jest akceptowalny, ale `include_str!` w `identity.rs:146` musi pozostać względne wobec samego pliku. Tak działa Rust, więc wystarczy tego nie ruszać.
10. **Okres przejściowy.** Dopóki istnieje `e2e/`, Node 22 pozostaje wymagany (`node:sqlite` w testach sterownika). Docs muszą mówić wprost, że Bun zniknął, a Node jeszcze nie.
