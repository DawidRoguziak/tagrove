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

# Plan: runner sesyjnego testu E2E, seed, scenariusze i measure z JS do Rusta (`xtask`)

Ścieżki są względne do korzenia repo, numery linii odpowiadają stanowi gałęzi `feature/tags-v2` (HEAD `4eedc47`).

## 0. Zakres i zależności od innych części planu

**Pliki objęte tym planem.** Liczba linii według `wc -l`.

| Plik | Linie | Rola |
|---|---|---|
| `e2e/gpui/gpui-e2e.js` | 135 | `main` runnera (`bun run test:e2e:gpui`) |
| `e2e/gpui/gpui-e2e-support.js` | 334 | czysta logika: CLI, specy, tiery, bramki, TAP, `runSteps`/`runSpecs` |
| `e2e/gpui/controller.js` | 100 | strona launchera: proces `gpui-control start`, READY, komendy, stop (używa go tylko runner) |
| `e2e/gpui/controller-support.js` | 27 | `parseControllerLine`, `settlesWithin` |
| `e2e/gpui/session-files.js` | 214 | dysk i baza sesji dla speców (`mediaPath`, `copyMedia`, `corruptMedia`, `touchMedia`, `seedSessionMedia`, `thumbnailFileCount`, `readDb`/`queryDb`) |
| `e2e/gpui/seed.js` | 428 | seedy mediów (z ffmpeg i bez) |
| `e2e/fixtures.js` | 89 | `copyPngFixtures`, `createPlayableFixtures`, `encodePlayableFixtures` (ffmpeg) |
| `e2e/gpui/scenarios.js` | 111 | katalog scenariuszy z plików, walidacja, `KIT_BOARD`, `POINTER_HOME` |
| `e2e/gpui/scenarios/*.js` (32 pliki) | 278 | `{id, theme, seed, gpui?}` |
| `e2e/gpui/scenarios.json` | 34 | id → opis (po polsku) |
| `e2e/gpui/timeline-steps.js` | 66 | stałe i kroki `gpui` scenariuszy timeline |
| `e2e/gpui/measure.js` | 44 | CLI `bun run measure` |
| `e2e/gpui/measure-support.js` | 186 | fingerprint, frame log, pamięć z /proc |
| `e2e/gpui/specs/*.js` (11 plików) | 2527 | specy (sekcja 6) |

**Testy w zakresie.**

| Plik testu | Linie |
|---|---|
| `gpui-e2e-support.test.js` | 592 |
| `seed.test.js` | 458 |
| `scenarios.test.js` | 246 |
| `measure-support.test.js` | 201 |
| `session-files.test.js` | 183 |
| `controller-support.test.js` | 55 |
| `e2e/fixtures.test.js` | 75 |
| `guards.test.js`, tylko przypadki runnera: `:195-228` | — |

**Poza zakresem**, ale runner od tego zależy:
- `e2e/gpui/gpui-control.js` i `gpui-control-support.js`: kontroler, socket, xdotool, Xvfb.
- `e2e/display.js`: `assertPrivateDisplay`, używany przez kontroler.
- `scripts/gpui-build-e2e.mjs`.

Kontroler woła `seedMedia` z `seed.js` (`gpui-control.js:435-437`) oraz `loadCatalog`, `requireScenario` i `POINTER_HOME` z `scenarios.js` (`gpui-control.js:74`, `:216`, `:447`, `:574`, `:763`). Port seedu i katalogu musi więc dać API dla portu kontrolera.

**Migracja przyrostowa.** Launcher w Ruście powinien przyjmować polecenie kontrolera jako parametr (`ControlLauncher::Node { script }` albo `ControlLauncher::Xtask`). Wtedy runner w Ruście może jeździć na starym `node e2e/gpui/gpui-control.js`, dopóki kontroler nie zostanie przeniesiony.

## 1. Szkielet: crate `xtask` i alias

**Crate.** `src-gpui/crates/xtask/` (package `xtask`, `publish = false`, `edition`/`rust-version` z `[workspace.package]`) dopisany do `members` w `src-gpui/Cargo.toml:2`.

**Alias.** Nowy plik `.cargo/config.toml` w korzeniu repo (dziś nie ma ani `.cargo/`, ani `src-gpui/.cargo/`):
```toml
[alias]
xtask = "run --manifest-path src-gpui/Cargo.toml --locked -p xtask --"
```
Alias ma względny `--manifest-path`, więc działa tylko z korzenia repo. Trzeba to zapisać w docs albo w `main` sprawdzić, że cwd zawiera `src-gpui/Cargo.toml`.

**Zależności.** Wszystkie są już w `src-gpui/Cargo.lock`, więc `Cargo.lock` zmieni się tylko o wpis pakietu `xtask` (zmiana zamierzona):
- `anyhow`, `serde`, `serde_json`, `rusqlite` (workspace), `libc` (workspace);
- `sha2 = "0.10"`, tak jak w core;
- `image` (workspace), do porównania pikseli w specu video i do dekodowania PNG w testach seedu;
- `media_tagger_client` (path, bez `test-support`): jedno źródło `SCENARIOS`/`Seed`/`KIT` (sekcja 4);
- dev: `tempfile`.

`signal-hook-registry` jest w locku tylko tranzytywnie. Sygnały lepiej obsłużyć przez `libc` (sekcja 3.7). Nie dodawać `clap`: CLI jest malutkie i ma ścisłe komunikaty, które testy sprawdzają regexem.

**Proponowany układ.**
```
src-gpui/crates/xtask/src/
  main.rs            dispatch: e2e | measure | (gpui-control, build-e2e, ... z innych części planu)
  e2e/mod.rs         args, Tier, Spec, Step, select, gates, libmpv, list, run_steps, run_specs, TAP
  e2e/launcher.rs    port controller.js + controller-support.js
  e2e/client.rs      klient socketu sesji (albo spawn self), trait Control
  e2e/context.rs     Cx: command, manifest(), halt(), restart(), seed(), evidence, stan speca
  e2e/snap.rs        helpery JSON snapshotu + makra asercji
  e2e/session_files.rs
  e2e/specs/{mod.rs, smoke.rs, startup.rs, appearance.rs, groups.rs, selection.rs, timeline.rs,
             library_edits.rs, settings_ops.rs, tags_v2.rs, video.rs, scale.rs}
  seed.rs, png.rs (plain_png, crc32, adler32), fixtures.rs
  scenarios.rs       opisy, kroki gpui, KIT_BOARD, POINTER_HOME
  timeline_steps.rs
  measure.rs
```
Komendy: `cargo xtask e2e [--tier …|--spec …] [--list]` zastępuje `bun run test:e2e:gpui`, a `cargo xtask measure fingerprint|frames|memory` zastępuje `bun run measure`. Testy bez display zastępujące `bun run test:e2e-tools` to `cargo nextest run --manifest-path src-gpui/Cargo.toml --locked -p xtask`; wchodzą też do `test:rust --workspace`.

**Konsekwencje po stronie gatów.**
- `rust:clippy --all-targets --all-features` obejmie `xtask`.
- Testy seedu potrzebują `ffmpeg`. Dziś to samo dotyczy `test:e2e-tools`, ale po przeniesieniu ta zależność trafi do `test:rust`. Decyzja: wymagać ffmpeg (tak jak dziś) albo oznaczyć te testy `#[ignore]` z osobną komendą.
- `architecture_boundaries` czyta tylko manifesty core, client i gpui (`tests/core/architecture_boundaries.rs:878-905`), więc nowy crate go nie rusza.
- `tests/process/release_profile.rs:199-213` flaguje literały zawierające `e2e/specs` i `e2e/compare` jako usunięte pliki. Nie nazywać nowych ścieżek w ten sposób.

## 2. CLI runnera (`gpui-e2e.js` i `gpui-e2e-support.js`)

### 2.1 Argumenty (`gpui-e2e-support.js:25-58`)
- Usage: `Usage: bun run test:e2e:gpui [--tier core|video|scale|all | --spec <name> ...] [--list]`. W Ruście zamienić na `cargo xtask e2e …`. Testy łapią regex `/Unknown arguments .* Usage: /`.
- `--list`: co najwyżej raz.
- `--tier X`: co najwyżej raz. `X` należy do `core|video|scale|all`, inaczej błąd.
- `--spec N`: powtarzalne, deduplikowane z zachowaniem kolejności. Wartość nie może zaczynać się od `--`. `N` musi spełniać `^[a-z0-9]+(-[a-z0-9]+)*$` i mieć ≤64 znaki, inaczej błąd `Invalid spec name "…": lower-case words joined by hyphens.`
- Każdy inny argument kończy się błędem `Unknown arguments ${JSON.stringify(args)}. ${usage}`. JSON całej tablicy argv po escapowaniu ma ten sam kształt co `serde_json::to_string(&args)`.
- `--tier` razem z `--spec` daje `--tier and --spec do not go together. ${usage}`.
- Wynik: `{list: bool, tier: Option<TierChoice>, specs: Vec<String>}`.

### 2.2 Spec, walidacja, kolejność
- Stałe: `TIERS = [core, video, scale]`, `DEFAULT_TIERS = [core, video]`, `SCALE_VARIABLE = MEDIATAGGER_E2E_SCALE`, `FIRST_SPEC = "smoke"` (`:15-22`).
- `validateSpec` (`:61-83`):
  - `name` musi równać się nazwie pliku;
  - `tier` należy do `TIERS`;
  - `scenario` przechodzi `validateScenarioId` (`gpui-control-support.js:81-85`, regex jak dla speców, ≤64 znaki);
  - `steps` jest niepustą tablicą, każdy krok ma niepuste `name` i funkcję `run`, nazwy kroków są unikalne w specu.
- W Ruście większość z tego sprawdza kompilator. Test na rejestrze musi jeszcze pilnować:
  - unikalnych nazw kroków;
  - zgodności `scenario` z `media_tagger_client::scenario::find` (dziś robi to test JS `gpui-e2e-support.test.js:356-366`);
  - unikalnych nazw speców i regexu nazw.
- `orderSpecs` (`:86-94`): najpierw indeks tieru, potem `smoke` przed resztą, potem `localeCompare` po nazwie (nazwy są w ASCII, więc wystarczy zwykłe porównanie bajtowe).
- `loadSpecs` w Ruście to statyczny rejestr `pub static SPECS: &[&Spec]`, posortowany funkcją `order_specs`.

### 2.3 Wybór i bramki (`:109-174`)
- `selectSpecs(specs, opts, gates)`:
  - z `--spec`: specy w podanej kolejności, a potem `orderSpecs`. Nieznana nazwa daje `Unknown spec "x"; the specs are a, b, …`;
  - bez `--spec`: tiery z `--tier` (`all` = wszystkie), domyślnie `core` i `video`;
  - z bramkami: spec z `gateReason` ląduje w `skipped`;
  - `refused`, gdy wybór był jawny (`--tier` albo `--spec`), a `run` jest puste przy niepustym `skipped`. Komunikat: `nothing of the chosen specs can run here: <unikalne powody, "; ">`.
- `gateReason`:
  - `video` bez libmpv: `libmpv was not found (ldconfig -p, /usr/lib*)`;
  - `scale` bez `MEDIATAGGER_E2E_SCALE=1`: `MEDIATAGGER_E2E_SCALE=1 is not set`.
- `findLibmpv`:
  - pierwsza z komend `ldconfig`, `/sbin/ldconfig`, `/usr/sbin/ldconfig`, która się uruchomi (`-p`, timeout 10 s), rozstrzyga sprawę regexem `^\s*libmpv\.so(\.\d+)*\s` (multiline);
  - jeśli żadna się nie uruchomi, fallback: istnieje któryś z `{/usr/lib,/usr/lib64,/usr/lib/x86_64-linux-gnu,/usr/local/lib}/libmpv.so.{2,1}`.
  - Uwaga: jeśli `ldconfig` się uruchomi, ale nie znajdzie libmpv, pętla robi `break` i pliki są sprawdzane mimo to. To ta sama ścieżka, zachować.

### 2.4 Kolejność w `main` (`gpui-e2e.js:35-130`)
1. `parse` i `load`.
2. Przy `--list`: wypisać `listLines(selectSpecs(specs, opts).run)` **bez bramek i bez sprawdzania locka**, potem exit 0.
3. Jeśli istnieje `artifacts/gpui-control/active.lock`, błąd `Refusing to run the GPUI session test: artifacts/gpui-control/active.lock exists: a gpui:control session owns this checkout. Stop it first; never delete a live lock.` (`:42-45`). Test `guards.test.js:195-209` sprawdza status 1, ten tekst na stderr i brak `^ok |BUILD|READY` na stdout.
4. `gates = {libmpv: findLibmpv(), env}`.
5. Dla każdego pominiętego speca: `# skipped spec <name> (<tier>): <reason>`.
6. Przy `refused` błąd `Refusing to run the GPUI session test: <refused>`.
7. Przy pustym `run`: `# no spec to run`, exit 0.
8. Start sesji z `sessionStartArguments(run)` (`:181-192`), czyli `["--scenario", run[0].scenario]` plus `["--release","--frame-log","--launch-timeout","120000"]`, gdy **wszystkie** specy są tieru `scale`.
9. `runSpecs` i podsumowanie.
10. `finally`: `controller.stop()`, chyba że przerwał sygnał.
11. Exit 1, gdy `!outcome.ok`. Błędy idą na stderr jako `String(error.message)`.

`listLines` (`:195-200`): `<name> <tier> <scenario>`, a pod nim dla każdego kroku `  <i+1> <step name>` (dwie spacje wcięcia). Test `guards.test.js:211-227` sprawdza `^smoke core gallery-default$`, `^  1 the gallery shows the seeded tiles$` oraz to, że `--list --spec smoke` daje 7 linii.

### 2.5 Format wyjścia (TAP i reszta)
Wszystko leci na stdout (`console.log`), chyba że zaznaczono inaczej.
- `# spec <name> (<tier>, scenario <scenario>)`: przed każdym spec (`gpui-e2e.js:115-116`).
- `formatResult` (`gpui-e2e-support.js:324-334`):
  - linia `ok N - <spec>: <step> (<ms> ms)` albo `not ok N - …`;
  - przy porażce każda linia błędu jako `  # <line>`, potem `  # evidence: <rel>` albo `  # no evidence: <err>`;
  - `N` jest numerowane przez cały przebieg (offset liczy się z liczby kroków poprzednich speców, także pominiętych).
- Po wszystkich specach: `# skipped: <spec>: <step>` dla kroków po porażce.
- Ostatnia linia: `# <passed>/<total> steps of <nSpecs> specs passed in <ms> ms[; failed specs: a, b]; session <rel evidence dir>`.
- Linie launchera: `[gpui] <line>` dla stdout kontrolera (bez READY) i dla każdej linii stderr, oraz `[gpui] READY <id>`.
- Spec scale: `# scale: <case> -> <rel path>` oraz `# skipped: scale: VID-18 needs libmpv, which was not found`.
- Na stderr: `test:e2e:gpui interrupted by SIGINT; stopping the session`.

### 2.6 `runSteps` i `runSpecs` (`gpui-e2e-support.js:217-321`)
**`runSteps`.** Kroki idą kolejno. Pierwsza porażka kończy spec, bo późniejsze kroki budują na stanie wcześniejszych.
- Wynik kroku: `{name, ok, ms, error?, evidence?, evidenceError?}`.
- Przy porażce **najpierw** `evidence(index, step, error)`. Błąd samego evidence trafia do `evidenceError` i nie przykrywa błędu kroku. Potem `report`.
- Zwraca `{ok: wszystkie przeszły i wszystkie się wykonały, results, skipped: nazwy niewykonanych}`.

**`runSpecs`.**
- Spec na pozycji > 0, albo ze scenariuszem innym niż `startedScenario`, zaczyna się komendą `scenario <id>`, czyli świeżym profilem i seedem.
- Porażka przełączenia:
  - pseudo-krok `scenario <id>`, evidence z `index = -1`, więc stem ma numer `00`;
  - report z numerem pierwszego kroku speca;
  - outcome `{ok:false, results:[r], skipped: wszystkie kroki}`;
  - przebieg idzie dalej, `continue`.
- Wynik: `{ok, outcomes, passed, total: suma kroków wszystkich speców, failed: nazwy}`.

**Domyślna kolejność:**
1. `smoke`
2. `appearance`
3. `groups`
4. `library-edits`
5. `selection`
6. `settings-ops`
7. `startup`
8. `tags-v2`
9. `timeline`
10. `video`

Sesja startuje w `gallery-default`. Każdy spec poza `smoke` przełącza scenariusz, także `appearance`, mimo że ma ten sam scenariusz.

### 2.7 Evidence po porażce (`gpui-e2e.js:78-96`, `evidenceStem` `gpui-e2e-support.js:203-211`)
**Stem.**
- Slug: nazwa kroku małymi literami, `[^a-z0-9]+` zamienione na `-`, bez `-` na brzegach, ucięty do 60 znaków; pusty daje `step`.
- Format: `failed-<spec>-<NN>-<slug>`, gdzie `NN = index+1` dopełnione do 2 cyfr.
- Katalog: `ready.evidence`, czyli absolutne `artifacts/gpui-control/<id>/`.

**Pliki.**
- `.png`: kopia `screenshot().file`.
- `.log`: `logs().process`, ostatnie 24 000 znaków.
- `.json`: `{spec, step, error: stack, screenshotError?, logsError?, snapshot: probe().snapshot | null}`, pretty JSON i `\n`.

Zwracana wartość: ścieżka względna do korzenia repo `…/failed-…-NN-slug.{png,log,json}`.

### 2.8 Kontekst kroku (`gpui-e2e.js:97-109`) i odpowiedzi komend
Model kroku: `run(command, context)`, gdzie `command(name, ...args)` zwraca `value` kontrolera.

**`context`:**
- `spec`;
- `evidence` (katalog);
- `manifest()`: `session.json` czytany **za każdym razem od nowa**, bo po `halt`/`restart` zmienia się `appPid`;
- `seed("large:<n>")` wywołuje `seedSessionMedia(manifest, seed)`;
- `halt()` to `command("halt")`;
- `restart(timeoutMs?)` to `command("restart", String(ms))`.

**Kształty odpowiedzi** (`gpui-control.js:563-646`, `gpui-control-support.js:1128-1199`):
- Komendy wejścia (`move`, `click`, `dblclick`, `modclick`, `press`, `release`, `drag`, `wheel`, `keys`, `type`): `{command, targets?, idle:true, waitedMs, snapshot}`. Jeśli aplikacja nie wróci do idle w 20 s, błąd `The application was not idle after <cmd> (waited N ms); busy: …`. Spec scale łapie to regexem `/not idle/`.
- `probe`: `{idle, busy, snapshot}`.
- `wait idle [ms≤120000]`: `{idle, waitedMs, snapshot}`.
- `wait <fact> <value> [ms≤90000, domyślnie 15000]`: `{path, value, waitedMs, snapshot}`. Polling co 50 ms. Porównanie przez `JSON.stringify(actual) === JSON.stringify(expected)`, a `expected` jest parsowane jako JSON, gdy się da.
- `locate <name>`: `{command, name, bounds:{x,y,width,height}, center:{x,y}}`. Błąd, gdy cel nie był narysowany.
- `dialog …`: `{command, queued}`.
- `screenshot`: `{file, …, scenario, state}`.
- `logs`: `{process, evidence}`.
- `scenario` i `restart`: `{command, status:"ok", id, display, pid, displayPid, scenario, evidence, state, control, launch, appPid, title, windowClass, dataDir}`.
- `halt`: `{command, status:"halted", dataDir}`.

Arności komend: `gpui-control-support.js:32-54`.

## 3. Jak runner rozmawia z sesją (launcher, `controller.js`)

### 3.1 Dziś
- **Start.** `spawn(node, [gpui-control.js, "start", ...startArgs], {cwd: projectRoot, stdio: ["ignore","pipe","pipe","ipc"]})` (`controller.js:43-46`).
- **Każda komenda to osobny proces.** `execFile(node, [gpui-control.js, name, id, ...args])` z timeoutem 200 s i `maxBuffer` 16 MiB; `JSON.parse(stdout)` (`:26-37`).
  - Klient w `gpui-control.js:148-201` waliduje komendę (`validateRequest`), czyta `artifacts/gpui-control/<id>/session.json` i dla komend wejścia robi `assertInputDisplay`.
  - Potem łączy się z unix socketem `manifest.socket` (`<scratch>/control.sock`), wysyła `JSON {command,args}\n` i czyta do EOF `{ok, value | error}`. Timeout socketu wynosi 180 s.
  - Przy `ok:false` kończy z exit 1, `error` trafia na stderr. Launcher zamienia to na błąd `gpui <name> <args> failed: <stderr>`.
- **READY** (`controller-support.js:14-27`):
  - linia `READY {json}` z `value.id` pasującym do `^[a-f0-9]{32}$` to ready, a `value` to wynik `doctor()` zawierający `evidence`;
  - linia `BUILD <id>;` ustawia `id` wcześniej.
  - Timeout READY: 45 min (zimny build). Jeśli proces skończy się przed READY, błąd `gpui start ended before READY (<code|signal|error>): <ostatnie 5 linii stderr połączone " | ">`.
- **IPC.** Kanał IPC nie przenosi żadnych wiadomości. Służy tylko do tego, żeby kontroler zatrzymał się sam, gdy runner zniknie (`gpui-control.js:659-663`: `process.once("disconnect")` wywołuje `exitAfterCleanup(1)`).
- **`stop()`** (`controller.js:84-98`), idempotentny:
  1. jeśli proces żyje i było READY, komenda `stop` (błąd tylko logowany);
  2. jeśli proces nie skończy się w 5000 ms (0 ms przy braku READY), `SIGTERM` **tylko do tego PID**;
  3. jeśli nie skończy się w 90 s, błąd `gpui controller <pid> did not stop within 90000 ms; inspect its lock and session before any manual recovery.`

### 3.2 Propozycja w Ruście
- **`trait Control { fn command(&mut self, name: &str, args: &[String]) -> anyhow::Result<serde_json::Value>; }`.** Implementacja produkcyjna `SocketControl` rozmawia **w procesie** z unix socketem tym samym protokołem (linia JSON, czytanie do EOF), z timeoutem 180 s.
  - Klient powinien użyć tej samej walidacji co klient kontrolera (`validate_request`, a dla komend wejścia `assert_input_display`) z modułu portu kontrolera.
  - Druga opcja: spawn `current_exe() gpui-control <name> <id> …` dla wierności 1:1. Działa, ale kosztuje proces na komendę.
  - Komendy wykonywać ściśle sekwencyjnie.
- **`FakeControl`** do testów: port `standIn(faults)` z `gpui-e2e-support.test.js:40-160`, czyli udawane okno smoke'a z tooltipami, wyszukiwaniem, lightboxem, ustawieniami i scrollbarem, plus błędy wstrzykiwane przez `faults`.
- **Zastępstwo IPC.** Spawn kontrolera ze `stdin: piped`. Kontroler (port) traktuje EOF na stdin jako zniknięcie rodzica: osobny wątek czyta stdin do EOF i wtedy robi cleanup z exit 1. Opcjonalnie dodatkowo `prctl(PR_SET_PDEATHSIG, SIGTERM)` w `pre_exec`.
- **Root projektu.** Dziś `projectRoot` jest wyliczany ze ścieżki skryptu (`scripts/gpui-build-e2e.mjs:13`). W Ruście funkcje biblioteczne przyjmują jawny `root: &Path`, a `main` wylicza go z cwd z weryfikacją (`src-gpui/Cargo.toml`, `rust-toolchain.toml`). Testy guardów („kopia checkoutu z fałszywym `bun`", `guards.test.js:18-96`) wołają wtedy funkcję z rootem w tempdirze zamiast uruchamiać binarkę.

### 3.3 Sygnały
- Dziś: SIGHUP/SIGINT/SIGTERM powodują `controller.stop()`, potem `exit(129/130/143)` (`gpui-e2e.js:61-70`, `controller.js:15`).
- W Ruście:
  - `pthread_sigmask(SIG_BLOCK, {INT,TERM,HUP})` w `main` przed startem wątków, potem wątek z `sigwait`, który ustawia flagę, robi `stop` przez osobne połączenie z socketem lub `SIGTERM` do PID dziecka i `std::process::exit(code)`;
  - **pułapka:** maska sygnałów dziedziczy się przez `exec`, więc w `Command::pre_exec` dziecka trzeba ją odblokować (`SIG_UNBLOCK`), inaczej kontroler nie dostanie SIGTERM.

## 4. Scenariusze: trzy źródła dziś i jedno po porcie

### 4.1 Dziś (testing.md:278, `.claude/rules/gpui-port.md`, `testing-e2e.md`)
1. **`e2e/gpui/scenarios/<id>.js`:** `export default {id, theme: "dark"|"light", seed, gpui?}` (`scenarios.js:12-25`, walidacja `:46-68`: tylko te pola, `id` równe nazwie pliku).
   - `gpui` to lista `[command, ...args]` stringów z `GPUI_STEP_COMMANDS = INPUT_COMMANDS + "wait"` (`:32-44`).
   - Kroki `gpui` mają tylko `gallery-timeline*` (6, z `timeline-steps.js`) i `lightbox-video` (`[["wait","lightbox.video.firstFrame","true"]]`).
2. **`SCENARIOS: [Scenario; 32]`** w `src-gpui/crates/media_tagger_client/src/scenario.rs:531`. Pola struktury `:457-481`, `find` `:964`, `KIT = "kit"` `:973`, `Seed` z `name()` `:27-102`, `SCENARIO_MEDIA_VARIABLE` `:197`, `TIMELINE_GROUP` `:190-193`, `CONTROL_GIF_TILE=0`, `CONTROL_IMAGE_TILE=1`, `CONTROL_VIDEO_TILE=5` `:361-363`.
3. **`e2e/gpui/scenarios.json`:** id → opis (32 wpisy, po polsku).

`KIT_BOARD = {id:"kit", theme:"dark", seed:"empty", gpui:[]}` (`scenarios.js:97-111`) nie jest w katalogu. `requireScenario("kit")` go zwraca. `POINTER_HOME = ["720","450"]` (`:78`).

**Czy Rust czyta pliki `.js`/`.json` z `e2e/`? Tak, ale tylko w `#[cfg(test)]` w `media_tagger_client/src/scenario.rs`** (`repository_root()` `:985-987`):
- `:1023-1031` `catalogue()` parsuje `e2e/gpui/scenarios.json` przez `serde_json`; używa go `the_kit_board_is_no_comparison_scenario` (`:1556-1562`), który sprawdza też brak `e2e/gpui/scenarios/kit.js`.
- `:1033-1072`: `js_string_field` i `every_scenario_file_has_the_id_theme_and_seed_of_its_start_state` czytają każdy `e2e/gpui/scenarios/<id>.js` linia po linii (`id: "…"`, `theme`, `seed`).
- `:1335-1343` szuka w `e2e/gpui/seed.js` tekstu `CONTROL_SEED_ORDER = Object.freeze([` i kolejności `.gif` < `.png` < `.mp4`.
- `:1405-1407` sprawdza tekst ``CONTROL_DUPLICATE_NAME = `${CONTROL_PNG_PREFIX}-1.png` ``.
- `:1510-1520` sprawdza tekst `export const TIMELINE_GROUP_KEY = "trip";` i `TIMELINE_GROUP_TILES = Object.freeze([1, 2]);`.
- `:1529-1554` sprawdza `exportconstSEEDS=Object.freeze([...])` po usunięciu białych znaków.

`media_tagger_gpui/src/scenario.rs` (936 linii) **nie czyta** niczego z `e2e/`. Zna tylko zmienną `MEDIATAGGER_GPUI_SCENARIO_MEDIA`: `seed_library` `:200`, `seed_media` `:311`, test `:914`.

Strona JS: `scenarios.test.js:39-78` czyta **tekst** `scenario.rs` (wycinek od `pub const SCENARIOS` do `pub fn find`, regex `id: "([^"]+)",\s*theme: ThemeName::(Dark|Light),`) i sprawdza w obie strony zgodność id, motywu i obecności w JSON.

### 4.2 Ustalenie: kroki `gpui` scenariuszy nie mają dziś konsumenta
`git grep gpuiSteps` pokazuje tylko definicję i test. `gpui-control.js` importuje wyłącznie `loadCatalog`, `POINTER_HOME` i `requireScenario`, a `launch()` (`:431-537`) kroków `gpui` nie wykonuje. Po usunięciu harnessu porównawczego (E22) hover i focus scenariuszy `gallery-timeline-*-hover/-focus` ani czekanie `lightbox-video` nie są więc wysyłane. Tymczasem doc (testing.md:278, test Rusta `the_timeline_scenarios_start_on_the_timeline_seed_and_get_their_input_from_the_harness` `:1470`) sugeruje, że harness je wysyła.

Decyzja dla użytkownika:
- **(a)** port uruchamia je w `scenario` i `start --scenario` kontrolera, co zmienia zachowanie;
- **(b)** usunąć je i poprawić docs. Wymaga to ADR albo przynajmniej poprawki strony docs.

### 4.3 Propozycja: jedno źródło w Ruście
- **Katalog** = `media_tagger_client::scenario::SCENARIOS`, z którego `xtask` korzysta bezpośrednio.
- **`xtask::scenarios`:**
  - `DESCRIPTIONS: &[(&str, &str)]`, przeniesione 1:1 z `scenarios.json` (opisy nie trafiają do binarki aplikacji);
  - `GPUI_STEPS: &[(&str, &[&[&str]])]`, tylko jeśli wybrano wariant 4.2 (a);
  - `KIT_BOARD`, `POINTER_HOME`, `require_scenario(id)` (walidacja id, `kit`, błąd `Unknown scenario <id>; known: a, b, …`).
- **Testy w `xtask`** zastępują tekstowe testy z 4.1 (`scenario.rs:1023-1072`, `:1335-1343`, `:1405-1407`, `:1510-1520`, `:1529-1562` oraz `scenarios.test.js`):
  - każdy `SCENARIOS.id` ma opis i odwrotnie;
  - `KIT` nie występuje w katalogu;
  - `Seed::name()` dla wszystkich wariantów równa się zbiorowi `xtask::seed::SEEDS`;
  - `CONTROL_SEED_ORDER[CONTROL_GIF_TILE]` kończy się na `.gif`, `[CONTROL_IMAGE_TILE]` na `.png`, `[CONTROL_VIDEO_TILE]` na `.mp4`;
  - `CONTROL_DUPLICATE_NAME == "control-1.png"`;
  - `TIMELINE_GROUP.key == "trip"`, `tiles == [1,2]`;
  - stałe `STARTUP_ROOT_*` są wzięte wprost z crate'a klienta.
- Pliki `e2e/gpui/scenarios/*.js`, `scenarios.json` i `timeline-steps.js` znikają.
- Zasada „trzy miejsca” w `.claude/rules/gpui-port.md:24`, `.claude/rules/testing-e2e.md:17`, `.claude/agents/review-conventions.md:49-50`, `.claude/agents/review-tooling.md:41-42` i `.claude/skills/audit/references/batches.json:121-122` zmienia się na „dwa miejsca: `SCENARIOS` i `xtask::scenarios::DESCRIPTIONS`”.

### 4.4 `timeline-steps.js` (potrzebne tylko w wariancie 4.2 (a) oraz w testach seedu)
- `TIMELINE_RAIL = {left:1406, width:10, top:4, height:892}`.
- `TIMELINE_HOVER_FRACTION = 0.4`; `TIMELINE_HOVER_POINT = ["1411", "363"]` (`round(4+892*0.4)+2 = 363`).
- `TIMELINE_HOVER_MONTH = "August 2022"`, `TIMELINE_FIRST_MONTH = "December 2023"`.
- `TIMELINE_PARK_POINT = ["247","460"]`; `GPUI_PARK = [move 130 460, move 247 460]`.
- `GPUI_TIMELINE_REST = PARK + [wait gallery.timeline.focused false]`.
- `GPUI_TIMELINE_HOVER = [move HOVER_POINT, wait gallery.timeline.label "August 2022"]`.
- `GPUI_TIMELINE_FOCUS` = 14× `keys Tab`, `wait focused true`, `PARK`, `wait focused true`, `wait label "December 2023"`.

Test `seed.test.js:312` sprawdza, że punkt hover trafia w 49. plik (sierpień 2022).

## 5. Seed i fixtures (`seed.js`, `fixtures.js`)

### 5.1 API
- `seed_media(root, seed, template: Option<&Path>) -> Vec<String>`. Odpowiada `seedMedia` `:404-428`.
  - Odmawia, gdy `root` nie jest pusty (`Refusing to seed a directory that is not empty: <root>`).
  - Zwraca posortowane nazwy z najwyższego poziomu.
- `SEEDS = ["empty","control","duplicates","timeline","startup-roots","broken","tags"]` (`:23-31`). `large:<n>` to generator spoza listy, ale `validateSeed` go przyjmuje (`:392-398`). Błąd: `Unknown seed "x"; expected one of … or large:<n>`.

### 5.2 Seedy: pliki, rozmiary, czasy, determinizm

| Seed | Zawartość |
|---|---|
| `empty` | nic |
| `control` | `copyPngFixtures(root,"control",4)`, potem `createPlayableFixtures(root,"control-playable",{template})`, potem `pinControlSeedOrder` |
| `tags` | to samo co `control`; definicje tagów robi aplikacja (`Seed::Tags`, `TAG_DEFINITIONS`) |
| `duplicates` | `control` plus `copy/control-1.png` (kopia), mtime `1577881800 - 7*60 = 1577881380` (`:60-63`, `:94-105`) |
| `broken` | `control` plus `broken-image.png` = 8 bajtów sygnatury PNG i `"this is not a picture "`×8 (latin1), mtime 1577881320; plus `broken-later.mp4` z ffmpeg `-f lavfi -i testsrc2=size=64x48:rate=8 -t 1 -c:v mpeg4 -q:v 8 -an -y`, mtime 1577881260 (`:303-344`) |
| `startup-roots` | `root-a/` z `root-a-1..3.png` i `root-b/` z `root-b-1..2.png`, oba z `copyPngFixtures` (`:282-299`) |
| `timeline` | 120 PNG z `plain_png(64, color)` (`:256-264`, `:111-191`) |
| `large:<n>` | n ≤ 100 000 (`^large:([1-9][0-9]{0,5})$`, ponad 100 000 to błąd) (`:350-390`) |

**`control`: szczegóły.**
- PNG pochodzą z `packaging/linux/icons/*.png`, filtrowane po `.png` (case-insensitive) i brane cyklicznie w kolejności `readdir`. libuv sortuje wyniki `scandir` po `strcmp`, więc w Ruście trzeba jawnie posortować bajtowo. Wychodzi:
  - `control-1` = `128x128.png`
  - `control-2` = `16x16.png`
  - `control-3` = `256x256.png`
  - `control-4` = `32x32.png`
  - Analogicznie `root-a-1..3` = 128, 16, 256, a `root-b-1..2` = 128, 16.
- Media z ffmpeg (`encodePlayableFixtures`, `fixtures.js:50-89`):
  - `control-playable.gif`: `-f lavfi -i testsrc=size=96x64:rate=8 -t 1`;
  - `control-playable-1.mp4`: `testsrc2=size=160x90:rate=24 -t 8 -c:v mpeg4 -q:v 5 -an`;
  - `control-playable-2.mp4`: to samo plus `-movflags +faststart`;
  - zawsze `-hide_banner -loglevel error … -y`. Binarka to `$FFMPEG_PATH`, domyślnie `ffmpeg`.
- Template: przy `template` trzy pliki enkodowane są raz na proces do `<template>/playable.gif`, `playable-1.mp4`, `playable-2.mp4` (mapa `templateBuilds`, `fixtures.js:24-48`), a potem **kopiowane** z `COPYFILE_EXCL`, nigdy linkowane, bo spec może psuć swoją kopię. Kontroler podaje `<scratch>/seed-template`. W Ruście: `OnceLock<Mutex<HashSet<PathBuf>>>` albo „trzy pliki istnieją → użyj”, z enkodowaniem do pliku tymczasowego i `rename` dla atomowości.
- Kolejność: `CONTROL_SEED_ORDER = [control-playable.gif, control-1.png … control-4.png, control-playable-1.mp4, control-playable-2.mp4]` (`:43-51`). `pinControlSeedOrder` ustawia atime i mtime na `1577881800 - rank*60` (`:55-56`, `:65-88`) i odmawia, jeśli katalog nie zawiera dokładnie tych 7 plików (`holdsExactlyTheControlSeed` `:71-75`).

**`timeline`: generowanie.**
- Lata 2023, 2022, 2021; miesiące od 12 w dół.
- Pomija 2023-08, 2023-03, 2022-10, 2022-05, 2021-12, 2021-07.
- Liczba plików w miesiącu cyklicznie `[2,3,4,5,6,3]` po indeksie miesiąca. Daje to 115 plików w 30 miesiącach.
- Nazwa: `timeline-YYYY-MM-<rank+1>.png`.
- Czas: `Date.UTC(y, m-1, 20-rank, 12)/1000` (w Ruście własne `days_from_civil`).
- `month = y*100+m`.
- Kolor `timelineColor(monthIndex, rank)` (`:145-161`):
  - `hue = (mi*137)%360`, `s = 0.6`, `l = 0.3 + rank*0.08`;
  - `c = (1-|2l-1|)*s`, `x = c*(1-|((hue/60)%2)-1|)`, `m = l-c/2`;
  - sekstant `floor(hue/60)` wybiera `[c,x,0]`, `[x,c,0]`, `[0,c,x]`, `[0,x,c]`, `[x,0,c]` albo `[c,0,x]`;
  - kanał = `round((v+m)*255)`. Wartości są dodatnie, więc `f64::round` daje to samo co `Math.round`.
- Bez daty: 5 plików `timeline-undated-<k>.png`, czas `-31*86400 + 12*3600 - rank*86400` (przed epoką), kolor `[128,128,128]`.
- `fs.utimes` dostaje `Date`, bo liczba ujemna dałaby czas bieżący. W Ruście: `File::set_times` z `SystemTime::UNIX_EPOCH - Duration` albo `libc::utimensat`.
- `replaceControlSeedWithTimeline` (`:270-278`): zamienia seed control na timeline. Przed portem sprawdzić callerów przez `git grep`.

**`large:<n>`.**
- Indeks i daje plik `part-<floor(i/5000):02>/large-<i+1:06>.png`.
- Mtime `1577881800 - i`, kolor `[i&0xff, (i>>8)&0xff, (i>>16)&0xff]`, `plain_png(8, color)`.
- JS zapisuje w paczkach po 64 równolegle. W Ruście wystarczy `thread::scope` z kilkoma workerami albo zapis sekwencyjny (~1–2 s dla 100 000 plików).

**`plain_png(size 1..=128, [r,g,b] 0..=255)`** (`:193-254`), bajt w bajt:
- sygnatura PNG;
- `IHDR` (w, h big-endian, `[8,2,0,0,0]`);
- `IDAT` = `78 01` plus jeden stored block: `01`, len LE16, ~len LE16, wiersze (bajt filtra 0 i RGB×size), Adler-32 BE;
- `IEND`.
- CRC-32 (poly `0xEDB88320`) liczone po `type+data`.
- Determinizm: te same argumenty dają te same bajty. Dla `size*(1+3*size)` > 65535 stored block się przepełni. Limit 128 daje 128*385 = 49 280, więc jest OK.

**Determinizm i ryzyka.**
- Wszystko poza enkodami ffmpeg jest bajtowo deterministyczne.
- MP4 i GIF zależą od wersji ffmpeg. Specy polegają tylko na ich długości (8 s), liczbie klatek GIF (8 fps × 1 s) i kodekach.

### 5.3 Testy do przeniesienia (`seed.test.js`, `fixtures.test.js`)
Nazwy testów w `seed.test.js:61-443`:
- znane seedy;
- `empty`;
- `control`: nazwy i `galleryOrder` bez remisów sekund (`:93-120`);
- `duplicates` i odmowy;
- reguła kolejności;
- pin w dowolnej kolejności zapisu;
- odmowa niepustego katalogu i nieznanego seedu;
- `timeline`: 120 plików, 30 miesięcy, unikalne sekundy, pliki bez daty, grupa na granicy miesięcy, punkt hover;
- `plain_png` jako poprawny obraz o stałych bajtach: w JS dekodowany przez zlib inflate i CRC. W Ruście dekodować przez `image` albo `flate2` i porównać z goldenem sha256;
- dwa przebiegi `timeline` dają te same bajty i czasy;
- `replace` tylko dla control;
- `startup-roots`;
- `broken`;
- `large:12`.

**Przed usunięciem JS** wygenerować goldeny (sha256 bajtów `plainPng(64,[200,60,60])`, `plainPng(8,[1,2,3])` i listę `timelineSeedFiles()`) i wpisać je do testów w Ruście.

## 6. Specy: kroki i asercje

### 6.1 Wspólne pomocniki speców (warto je wydzielić w Ruście)
- **`open_settings(cx, section)`:** `click @settings-button`, assert `view == "settings"`, `click @settings-nav:<section>`.
- **`back_to_gallery`:** `keys Escape`, assert `view == "gallery"`.
- **`clear_search_field`:** `click @search-field`, potem do 32× (`keys Control a`, `keys BackSpace`), aż `search.text == ""`. Przyczyna: chip wraca jako tekst, ADR 0072. Używają go `library-edits.js:44-52`, `tags-v2.js:105-113` i `settings-ops.js:59-65`.
- **`search(text)`:** wyczyść pole, `type text` (gdy niepusty), `click @button:workspace.search`, assert `search.text == text` (`library-edits.js:54-62`, `tags-v2.js:115-121`).
- **`open_tile(i, file)`:** `click @tile:i`, assert `dialogs == ["lightbox"]` i `lightbox.fileName == file`.
- **`close_lightbox`:** Escape. Jeśli `lightbox != null`, drugi Escape, bo pole tagu zabiera pierwszy. Assert `lightbox == null`. Wariant z video robi tylko jeden Escape.
- **`add_tag(field, tag)`:** `click @field:<field>`, assert, że `focus` zawiera `"TextInput"`, `type`, `keys Enter`, zwraca snapshot.
- **`group_rows` i `readDefinitions`:** `halt`, zapytania do `media.db`, `restart`. W groups `restart` jest w `finally`.

### 6.2 Tabela speców

| Spec | Plik | Linie | Tier | Scenariusz | Kroki |
|---|---|---|---|---|---|
| smoke | `specs/smoke.js` | 169 | core | gallery-default | 6 |
| appearance | `specs/appearance.js` | 73 | core | gallery-default | 3 |
| groups | `specs/groups.js` | 94 | core | bulk-dock-group | 5 |
| library-edits | `specs/library-edits.js` | 214 | core | gallery-default | 6 |
| selection | `specs/selection.js` | 126 | core | gallery-default | 6 |
| settings-ops | `specs/settings-ops.js` | 219 | core | gallery-default | 5 |
| startup | `specs/startup.js` | 146 | core | startup-roots | 5 |
| tags-v2 | `specs/tags-v2.js` | 475 | core | settings-tags | 12 |
| timeline | `specs/timeline.js` | 97 | core | gallery-timeline | 7 |
| video | `specs/video.js` | 354 | video | broken | 6 |
| scale | `specs/scale.js` | 560 | scale | shell-empty | 6 |
| **razem** | | **2527** | | | **67** (core 55, video 6, scale 6) |

Spec `scale` wymaga `MEDIATAGGER_E2E_SCALE=1`.

### 6.3 smoke (`smoke.js:45-163`)
Stałe:
- `SEEDED_FILES = 7`;
- `TARGETS`: `@search-field`, `@settings-button`, `@button:window.minimize`, `@bulk-toggle`, `@tile:1`;
- `PLACES`: `blankGallery (720,680)`, `settingsPage (1400,500)`;
- tooltipy: `"Open settings"`, `"Minimize window"`.

Kroki:
1. **the gallery shows the seeded tiles.** `probe`: `idle == true`, `view == gallery`, `window` ma 1440×900 (`SCREEN`), `library.results == 7`, `library.scanRoots == 1`, `gallery.tiles == 7`, `thumbnailsPending == 0`, `dialogs == []`, `lightbox == null`.
2. **tooltip.** `move @settings-button` daje `window.active == true` i `tooltip == "Open settings"`. `move @button:window.minimize` daje `"Minimize window"`. `move 720 680` daje `tooltip == null`.
3. **search.** `click @search-field`: `focus` zawiera `TextInput`. `type zzz`: `search.text == "zzz"`, `results == 7`. `keys Enter`: `results == 0`, `tiles == 0`. Potem `keys Control a`, `keys Backspace` (`text == ""`), `keys Enter`: `results == 7`, `thumbnailsPending == 0`.
4. **lightbox.** `click @tile:1`: `dialogs == ["lightbox"]`, `lightbox.fileName == "control-1.png"`, `index == 1`, `media == "ready"`, `layers.modal == true`, któryś wpis `focus` zawiera `"Lightbox"`. `Escape`: `lightbox == null`, `dialogs == []`, `layers.open == 0`.
5. **Ctrl+A.** `click @bulk-toggle` daje `{mode:true, count:0}`. `keys Control a` daje `{true,7}`. `click @bulk-toggle` daje `{false,0}`.
6. **settings i scrollbar.** `click @settings-button`: `view == settings`, `gallery == null`, `settings.section == "scan"`, `scrollbars[name=settings-page].visible == false`. `click @settings-nav:about` (`section == about`), `click @button:settings.about.fullLicense`, `click @button:settings.about.privacy`: `settings.scrollTop == 0`, `maxOffset > 0`. `wheel 1400 500 3`: `scrollTop > 0`, `bar.visible == true`, `bar.offset == scrollTop`. `Escape`: `view == gallery`, `settings == null`, `results == 7`.

### 6.4 appearance (`appearance.js:18-72`)
1. `probe`: `[theme, language] == [dark, en]`. Settings, potem `@settings-nav:appearance`, `@theme-card:light` (`theme == light`), `@settings-nav:language`, `@language-field` (`language == "en"`). `keys Down`, `keys Enter`: `language == "pl"`, `theme == "light"`.
2. `context.restart()`, `probe`: `view == gallery`, `theme == light`, `language == pl`, `results == 7`.
3. Settings, potem `@settings-nav:danger`, `@button:settings.danger.clearLibrary`: `dialogs == ["clear-library"]`, `layers.modal == true`. Escape: `dialogs == []`, `view == settings`. `@settings-nav:scan`, `@button:settings.scan.remove.0`: `dialogs == ["remove-root"]`. Escape: `dialogs == []`, `view == settings`, `results == 7`, `scanRoots == 1`. Escape: `view == gallery`, `theme == light`.

Uwaga: po kroku 1 i restarcie UI jest po polsku, a selektory używają kluczy i18n, więc to bez znaczenia.

### 6.5 groups (`groups.js:31-93`)
- `MEMBERS = [control-playable.gif, control-1.png, control-2.png]`.
- `REORDERED = [control-1.png, control-playable.gif, control-2.png]`.
- SQL `GROUP_SQL` (`:12-13`): `SELECT path, media_group_key AS key, media_group_order AS position FROM assets WHERE … IS NOT NULL OR … ORDER BY media_group_order`. Wynik mapowany na `{file: basename(path), key, position}`.

Kroki:
1. `probe`: `selection.count == 3`, `dock.tab == "group"`, `dock.groupKey == "trip"`, `dock.board == MEMBERS`.
2. `click @button:bulk.order.grip.0`: `focus` zawiera `GroupOrderHandle`. `Right` daje `board == REORDERED`. `Right` daje `[c1, c2, gif]`. `Left` daje `REORDERED`, a focus zostaje na uchwycie.
3. `click @button:bulk.groupModal.applyGroup`: `board == REORDERED`, `notices == []`. DB: `[{control-1.png,trip,1},{control-playable.gif,trip,2},{control-2.png,trip,3}]`.
4. Po restarcie: `@bulk-toggle`, `@tile:0..2`, `@button:bulk.dock.tabGroup`: `count == 3`, `groupKey == "trip"`, `board == REORDERED`.
5. `@field:group-key`, `Control a`, `Backspace`: `groupKey == ""`. `click @button:bulk.panel.removeGroups`. DB: `[]`.

### 6.6 library-edits (`library-edits.js:79-213`)
1. `open_tile(1, control-1.png)`, `@button:lightbox.favorite.add` daje `asset.favorite == true`. `add_tag("lightbox-tag", "lightbox-e2e")` daje `asset.tags == ["lightbox-e2e"]`. Zamknięcie.
2. `@bulk-toggle` (`mode == true`). Dla tile 2 i 4: `locate tile:i`, potem `modclick Control cx cy`. `probe`: `count == 2`, `dock.tab == tags`. `add_tag("dock-tag", "dock-e2e")` daje `dock.tagDraft == ""`. `@bulk-toggle` daje `mode == false`. `search("dock-e2e")`: `results == 2`, `search.applied.include == ["dock-e2e"]`. `open_tile(0, control-2.png)`, `Right`: `fileName == control-4.png`, `tags == ["dock-e2e"]`. Zamknięcie.
3. Wyszukiwania: `lightbox-e2e` daje 1. `-dock-e2e` daje 5. `-dock-e2e ` (ze spacją, robi się chip) daje 5. `click @button:search.removeToken.0`: `text == ""`, `applied.exclude == []`, `results == 7`. `search("")` daje 7. `@button:search.favoritesOnly.enable`: `favoritesOnly == true`, `results == 1`. `.disable` daje 7. `chooseKind` (`:67-77`): `locate button:search.mediaKind`, `click (bounds.x+16, center.y)`, potem strzałki Left/Right według kolejności `[all, image, gif, video]`, aż `search.kind == kind`. Wyniki: video 2, gif 1, image 4, all 7.
4. `halt`. SQL (`:149-152`): `assets ⟕ asset_tags ⟕ tags`, `GROUP BY a.id HAVING favorite=1 OR tags IS NOT NULL ORDER BY a.file_name`. Oczekiwane `[{control-1.png,1,"lightbox-e2e"},{control-2.png,0,"dock-e2e"},{control-4.png,0,"dock-e2e"}]`. Potem `restart`, `open_tile(1, control-1.png)`: `tags == [lightbox-e2e]`, `favorite == true`.
5. `favoritesOnly.enable` daje 1. `open_tile(0, control-1.png)`. `@button:lightbox.favorite.remove` daje `favorite == false`. Lightbox może sam zniknąć: jeśli jest, zamknąć. Potem `results == 0`. `.disable` daje 7.
6. `mediaPath("control-3.png")` istnieje. `open_tile(3, control-3.png)`, favorite add, `add_tag(lightbox-tag, "doomed")`. `@field:lightbox-group-key` + `type e2e-group`, `@field:lightbox-group-order` + `type 2`, `@button:common.apply`: `asset.group == {key:"e2e-group", order:2}`. `@button:lightbox.deleteMedia`: `confirm.open == true`, `dialogs` zawiera `delete-asset`. `type Yes`: `confirm.typedOk == true`. `@button:lightbox.deleteConfirm.confirm`: brak `delete-asset`. Zamknięcie, jeśli trzeba. `wait library.results 6`: `lightbox == null`. Plik nie istnieje (ENOENT), w katalogu media zostaje 6 wpisów, bez `control-3.png`.

### 6.7 selection (`selection.js:34-125`)
Pomocniki (`:11-29`):
- `gapStart = locate tile:0` minus 8 px na x i y;
- `rectangleTo(tile, mods?)`: `drag x y cx cy`, a z modyfikatorami `[left, 200, mods]`.

Kroki:
1. `@bulk-toggle`: `{true,0}`, `rectangle == null`.
2. `@tile:1` daje 1. `@tile:0` daje 2. `@tile:0` daje 1. `click @tile:3 left 1 Control` daje 2. `Escape` daje `{true,0}`.
3. Prostokąt do 1 daje 2. Do 3 daje 4 (zastępuje), `rectangle == null`. Do 0 daje 1.
4. `Escape`, `@tile:5` daje 1. Prostokąt do 1 z `Control` daje 3. `Escape`.
5. **Escape w trakcie przeciągania.** `@tile:5` daje 1. `move gap`, `press gap`. `move` na środek tile 1, potem do 10 prób z `sleep 50` i `move ±1 px`, aż `selection.rectangle != null` (`DRAG_HOLD_DELAY` 150 ms). `Escape`: `rectangle == null`, `count == 0`. `release` w `try/finally`, żeby przycisk zawsze został puszczony. Na koniec `{true,0}`.
6. Prostokąt do 1 daje 2. `@bulk-toggle` daje `{false,0}`. `@tile:2`: `dialogs == [lightbox]`, `fileName == control-2.png`. `Escape`: `dialogs == []`.

### 6.8 timeline (`timeline.js:30-96`)
Etykiety liczone z seedu: `Intl en-US {month:long, year:numeric, UTC}`. W Ruście wystarczy tabela nazw miesięcy. Wychodzi `datedMonths` (30 sztuk): first = `December 2023`, last = `January 2021`, `nextYear` = `December 2022`, `afterNextYear` = `November 2022`. `NO_DATE = "No date"`.
1. `probe`: `results == 120`, `gallery.timeline.months == 31`, `focused == false`, `scrollTop == 0`.
2. `click @timeline-rail`: `focused == true`, `scrollTop > 0`. `move 247 460`: `focused == true`, a `label` należy do miesięcy z seedu albo „No date”.
3. `End`: `label == "No date"`, `scrollTop == maxScroll`.
4. `ArrowUp`: `label == "January 2021"`.
5. `Home`: `label == "December 2023"`, `scrollTop <= 40`.
6. `PageDown`: `label == "December 2022"`, `scrollTop > 0`.
7. `ArrowDown`: `label == "November 2022"`. `PageUp`: `label == "December 2022"`.

### 6.9 settings-ops (`settings-ops.js:93-218`)
Pomocniki:
- `mediaFiles` (`:17-24`): rekurencyjny `readdir` katalogu media, tylko pliki, ścieżki względne, posortowane.
- `scratchFile(rel)`: `mediaPath("../"+rel)` i `mkdir -p` katalogu nadrzędnego.
- `clearLibrary` (`:36-43`).
- `tagOneTile` (`:46-54`): `@bulk-toggle`, `@tile:2`, `@field:dock-tag`, `type csv-tag`, `Enter`, `tagDraft == ""`, `notices == []`.
- `searchTag` (`:59-72`): czyszczenie pola, `type csv-tag`, do 3× `Enter`, aż `applied.include` zawiera tag.
- `indexMediaFolder` (`:81-88`): `dialog media`, `@button:settings.scan.chooseFolder` (`scanRoots == 1`), `@button:settings.scan.rescanAll` (`results == 7`).

Kroki:
1. Settings scan: `roots.length == 1`. `@button:settings.scan.remove.0` daje `dialogs == [remove-root]`. `@button:common.cancel`: `dialogs == []`, `results == 7`, `scanRoots == 1`. Ponownie remove, potem `@button:common.remove`: `operation.name == "remove-root"`, `errorKey == null`, `results == 0`, `scanRoots == 0`, `settings.roots == []`. Na dysku nadal 7 plików.
2. `command("scenario","gallery-default")` **wewnątrz kroku**. Settings danger, `clearLibrary`: `dialogs == [clear-library]`. `@button:common.no`: `dialogs == []`, `results == 7`. Ponownie, potem `@button:common.yes`: `operation.name == "clear-library"`, `errorKey == null`, `results == 0`, `scanRoots == 0`. Pliki zostają, 7 sztuk.
3. `scenario gallery-default`, `tagOneTile`, `scratchFile("exports/tags.csv")`. Settings import-export, `dialog exports/tags.csv`, `@button:settings.importExport.exportCsv`: `operation.name == "export-csv"`, `errorKey == null`. Plik pasuje do `^control-2.png,csv-tag,0,,` (multiline). `clearLibrary`, `indexMediaFolder`, import-export, `dialog exports/tags.csv`, `@button:settings.importExport.importCsv`: `import-csv`, bez błędu. `Escape`, `searchTag` daje `results == 1`.
4. `scenario gallery-default`, `tagOneTile`, `scratchFile("exports/backup.zip")`. Import-export, `dialog exports/backup.zip`, `@button:settings.importExport.exportDbBundle`: `export-backup`, bez błędu. `clearLibrary`, import-export, `dialog exports/backup.zip media` (archiwum i folder roota), `@button:settings.importExport.importDbBundle`: `dialogs == [restore-confirm]`, `results == 0`. `@button:common.confirm`: `restore-backup`, bez błędu, `results == 7`, `scanRoots == 1`. `Escape`, `searchTag` daje 1.
5. `scenario duplicates-resolver`, `probe`: `dialogs == [duplicates]`, `results == 8`. Na dysku 2× `control-1.png`. `@field:duplicate-rename-0`, `Control a`, `type renamed.png`. `@button:settings.duplicates.queueRename.0`, `@button:settings.duplicates.queueDelete.1`. `@button:settings.duplicates.saveAll` daje `dialogs == [duplicates, duplicate-delete]`. `common.cancel` daje `[duplicates]`, dysk bez zmian. `saveAll`, `common.confirm`: `apply-duplicates`, bez błędu, `results == 7`. Na dysku 7 plików, zero `control-1.png`, jeden `renamed.png`.

### 6.10 startup (`startup.js:39-145`)
`SEEDED = 5`. `roots(snapshot)` sortuje `settings.roots` po nazwie. `ROOT_A = "media/root-a"`.
1. `probe`: `idle`, `results == 5`, `scanRoots == 2`. Settings scan: `roots == [{media/root-a, autoScan:true}, {media/root-b, false}]`. Powrót.
2. `copyMedia root-a/root-a-1.png → root-a/later.png` i `root-b/root-b-1.png → root-b/later.png`. `mkdir ../stash`, `createPlayableFixtures(stash, "new")` **bez templatu**, czyli 3 enkody ffmpeg. `copyMedia ../stash/new-1.mp4 → root-a/new.mp4`. `probe`: `results == 5`. `restart`, `wait library.results 7 30000`: `view == gallery`, `operation.name == "startup-scan"`, `running == false`, `errorKey == null`.
3. Settings scan, `@button:settings.scan.rescanAll`, `wait library.results 8 30000`: `operation.name == "rescan"`, bez błędu. `wait operation.running false 30000`. Powrót.
4. Settings, `@button:settings.scan.autoScan.<indeks wiersza root-a w niesortowanej liście>`: oba roota `autoScan:false`. `copyMedia root-a-1.png → root-a/after-off.png`, `restart`, `probe`: `results == 8`. Settings: oba `false`. Powrót.
5. `halt`. `SELECT path, kind FROM assets ORDER BY path`, ścieżki ucięte do względnych wobec media. Oczekiwane:
   - `root-a/later.png`, image
   - `root-a/new.mp4`, video
   - `root-a/root-a-1.png` … `root-a-3.png`, image
   - `root-b/later.png`, image
   - `root-b/root-b-1.png`, `root-b-2.png`, image

   `SELECT path, auto_scan_on_startup AS auto FROM scan_roots ORDER BY path` daje `[[root-a,0],[root-b,0]]`. `restart`.

### 6.11 tags-v2 (`tags-v2.js:162-474`)
Stałe:
- `PEOPLE = 1`, `TRAITS = 2`;
- `ICON_FILE = "icons/dana.png"`;
- `TEXT_COLOR = 0xff0000ff`, `BACKGROUND_COLOR = 0x112233cc`, wpisywane jako `#ff0000ff` i `#112233cc`.

Pomocniki:
- `reveal(target)` (`:31-43`): do 12× `locate`; przy błędzie `wheel 720 450 4`.
- `clickIn` = `reveal`, potem `click @target`.
- `typeInto` = `clickIn`, `Control a`, `type`.
- `openRow(tag)`: `clickIn control:tags-row-<tag>`, `layers.modal == true`.
- `closeModal`: Escape, `modal == false`.
- `readDefinitions` (`:70-97`): `halt` i 6 zapytań, potem `restart`:
  - `categories`: `SELECT id, name FROM tag_categories ORDER BY position, id`;
  - `meta`: `tag_meta ⨝ tags` daje `{tag, category, text, bg}` po nazwie;
  - `icons`: `hex(substr(png,1,8)) magic`, `hex(substr(png,17,8)) size`, `version`;
  - `links`: `tag_links` daje `{tag, meta}`;
  - `tagged`: `group_concat` tagów per plik (kolejność nieokreślona, więc test sortuje);
  - `names`: `SELECT name FROM tags ORDER BY name`.
- `bucketTags(snap, cat)`: `lightbox.asset.buckets[category==cat].tags`, posortowane.
- `leaveSettings`: Escape, a jeśli dalej settings, drugi Escape.

Kroki:
1. `probe`: `view == settings`, `section == tags`. `locate control:tags-row-{dana,eli,blond,cat}`. `openRow dana`: `notices == []`, `locate field:tag-name`. `closeModal`.
2. Zapis `plain_png(64,[200,60,60])` do `<scratch>/icons/dana.png`. `openRow dana`, `dialog icons/dana.png`, `probe`: `dialogAnswers == 1`. `clickIn button:settings.tags.editor.chooseIcon`: `dialogAnswers == 0`, `notices == []`. `typeInto control:tag-text-hex "#ff0000ff"`, `Enter`. `clickIn control:tag-color-slot-background`, `typeInto control:tag-background-hex "#112233cc"`, `Enter`: `notices == []`. `closeModal`.
3. `openRow cat`, `clickIn control:tag-category-1`: `notices == []`. `clickIn field:lightbox-tag`, `type eli`, `Enter`: `notices == []`. `closeModal`.
4. DB:
   - `categories == [{1,People},{2,Traits}]`;
   - `meta`: blond (2, null, null), cat (1, null, null), dana (1, 4278190335, 287454156), eli (1, null, null);
   - `icons`: jeden wpis dla dana, `magic == "89504E470D0A1A0A"`, `size == "0000002000000020"` (32×32), `version >= 1`;
   - `links == [{cat,eli},{dana,blond}]`.
5. `probe`: `view == gallery`. Wyszukiwania: `blond` daje 3, `eli` daje 2, `-blond` daje 4, `""` daje 7.
6. `open_tile(1, control-1.png)`: bucket null `[]`, People `[cat,dana]`, Traits `[]`, nazwy bucketów `[null,"People","Traits"]`.
   - `add_tag(lightbox-tag-1, gus)`: People `[cat,dana,gus]`.
   - `add_tag(lightbox-tag, plain)`: null `[plain]`.
   - `add_tag(lightbox-tag, eli)`: People `[cat,dana,eli,gus]`, null `[plain]`.
   - `add_tag(lightbox-tag-1, blond)`: People bez zmian, Traits `[]`, w `notices` jest wpis z `source == "lightbox"`.
   - Zamknięcie.
7. `search blond` daje 3. `open_tile(0, control-1.png)`. Indeks `dana` w `bucket(People).tags`. `click @control:lightbox-tag-1-remove-<i>`: dana znika, plik nadal control-1. `Right` daje control-3 albo control-4. `Right` daje inny plik. `Left` wraca do pliku z pierwszego `Right`. Zamknięcie. `probe`: `results == 2`. `search ""` daje 7.
8. `@bulk-toggle`, `modclick Control` na tile 2 i 4, `probe`: `count == 2`, `dock.tab == tags`, `tagCategory == null`. `locate control:bulk-category-switch`, `click (x+16, cy)`, `Right`: `tagCategory == 1`. `@field:dock-tag`, `type hank`, `Enter`: `tagDraft == ""`, `notices == []`.
9. `@settings-button`, `@settings-nav:tags`. Dla `Places`, `Things` i `Moods`: `clickIn field:tags-new-category`, `type`, `Enter`, `notices == []`. `leaveSettings`. Jeśli `dock == null`, ponowne zaznaczenie tile 2 i 4. `dock.tab == tags`. `locate control:bulk-category-button`, `click @control:bulk-category-button`: `tagCategory` bez zmian. `locate control:bulk-category-option-none`. `Tab`, `Enter`: `picked.dock.tagCategory == 1`.
10. `leaveSettingsIfOpen`, settings tags.
    - `openRow cat`, `typeInto field:tag-name kit`, `clickIn button:settings.tags.editor.rename`: `operation.name == "rename-tag"`, bez błędu. Zamknięcie modala, jeśli jest. `reveal control:tags-row-kit`. `locate control:tags-row-cat` **musi się nie udać**.
    - `openRow kit`, `typeInto field:tag-name eli`, rename. `locate button:settings.tags.operations.merge`. `Escape`: `modal == true`, `locate …merge` się nie udaje, `locate tags-row-kit` się udaje. Rename, `clickIn …merge`: `rename-tag`, bez błędu. Zamknięcie, jeśli modal. `locate tags-row-kit` się nie udaje.
    - `openRow blond`, `clickIn button:settings.tags.editor.deleteTag`, `locate button:settings.tags.operations.delete`, `Escape`: `locate …delete` się nie udaje, `locate tags-row-blond` się udaje. Ponownie, potem `clickIn …delete`: `delete-tag`, bez błędu, `modal == false`. `locate tags-row-blond` się nie udaje.
11. Settings tags. `clickIn control:tags-row-dana-edit`: `modal == true`. `closeModal`. `clickIn control:tags-row-dana-gallery`: `view == gallery`, `modal == false`, `search.text.trim() == "dana"`.
12. DB:
    - `names == [dana,eli,gus,hank,plain]`;
    - `meta` jako `[tag, category]` == `[[dana,1],[eli,1],[gus,1],[hank,1]]`;
    - `links == []`;
    - `tagsOf == {control-1.png:[eli,gus,plain], control-2.png:[eli,hank], control-4.png:[dana,hank]}`;
    - `icons`: jeden wpis, dana;
    - nazwy kategorii połączone przecinkami: `"People,Traits,Places,Things,Moods"`.

### 6.12 video (`video.js:104-348`), tier video, scenariusz `broken`
Kafelki: GIF 0, MP4 5 i 6, broken MP4 8, `long-audio.mp4` 9. `RESULTS = 10`, `SEEK_STEP = 5`, długość MP4 8 s. Limity: `PROBE_BOUND_MS = 2000`, `INPUT_BOUND_MS = 5000`. `DIALOG = "UiModal Lightbox"`.

Pomocniki:
- `tabTo(ctx, nth, max=30)`: Tab, aż `focus.at(-1) == ctx` po raz `nth`.
- `picturePoint`: `locate button:<playKey>` i `button:lightbox.fullscreen`; `x` to środek między lewą krawędzią play a prawą krawędzią fullscreen, `y = play.y - 160`.
- `pixels(rect)`: `screenshot`, potem `magick <file> -crop WxH+X+Y -depth 8 rgba:-`. **W Ruście:** `image::open(file).crop_imm(...)` i porównanie bajtów, bez `magick`.
- `withDuration`: polling `probe` co 100 ms do 10 s, aż `video.duration > 0`.

Kroki:
1. ffmpeg `testsrc2=size=160x90:rate=24` i `sine=frequency=440:sample_rate=48000`, `-t 60 -c:v mpeg4 -q:v 8 -c:a aac -b:a 64k -shortest`, wynik do `media/long-audio.mp4`. `ffprobe -v error -show_entries stream=codec_type -of csv=p=0` daje `[audio, video]`. `touchMedia(…, 1577881260-60)`. `restart` (animacje startują dopiero po restarcie). Settings scan, `rescanAll`: `operation.name == rescan`, `running == false`, bez błędu. `Escape`: `view == gallery`, `results == 10`, `thumbnailsPending == 0`.
2. **ANIM-1.** `animations >= 1`. `locate tile:0`, piksele. Do 6 prób z `sleep 170+43a`, aż piksele się zmienią. `click @tile:0`: `lightbox.kind == "gif"`, `media == "ready"`, `notices == []`. Polling `probe` co 150 ms do 10×, aż `lightbox.frame` przyjmie ≥3 różne wartości. Zamknięcie.
3. **VID-4.** `@tile:5`: `fileName == control-playable-1.mp4`, `state == playing`, `firstFrame == true`, `focus.at(-1) == "UiModal Lightbox"`. `keys Right Left` (akord): ten sam plik, `index == 5`, `session` większe, `playing`, `firstFrame`. `Right` daje `control-playable-2.mp4`. `keys Left Right`: plik 2, `index == 6`, `session` większe, `playing`, `firstFrame`, `notices == []`. Zamknięcie.
4. **VID-2.**
   - `withDuration(@tile:5)`, `session` zapamiętane, `playing`.
   - Klik w obraz daje `paused` i `focus == DIALOG`. `keys space` daje `playing`. Klik daje `paused`.
   - `tabTo("VideoPlayer")`, `Left`, `Left`: `time ≈ 0 (±0.15)`. `Right`: `≈5`, `paused`. `Right`: `≈8`. `Left`: `≈3`.
   - `@button:lightbox.videoControls.mute`: `muted == true`, focus na DIALOG.
   - `tabTo("UiSlider", 2)`, 6× `keys Next`: `volume ≈ 0.4 (±0.001)`, `muted == false`. Mute: `[true, 0.4]`.
   - `@button:lightbox.videoControls.playbackRate`: `speedMenu == true`. `Tab`, `Tab`, `Return`: `rate == 1.5`, `speedMenu == false`, `paused`.
   - `f`: `[fullscreen true, ta sama session, paused]`. `Escape`: `[false, session, paused]`, `dialogs == [lightbox]`. Zamknięcie.
   - Ponownie `@tile:5`: `[muted, volume, rate] == [true, 0.4, 1.5]`, `playing`. `f`: `fullscreen`. `Right`: plik 2, nowa `session`, `[playing, false, true, 0.4, 1.5]`, `window.width == 1440`. Zamknięcie.
5. **VID-3.** `withDuration(@tile:9)`: `fileName == long-audio.mp4`, `playing`, `duration ≈ 60 (±0.5)`. 10× `probe`, każdy ≤ 2000 ms. Mute i unmute (kolejność zależy od `started.muted`), każdy ≤ 5000 ms i zmienia `muted`. `probe`: `time` większe, `playing`, ta sama `session`. Zamknięcie.
6. **VID-17.**
   - `copyMedia broken-later.mp4 → ../stash/broken-later.mp4` z nadpisaniem.
   - `try`: `corruptMedia(broken-later.mp4, {length: 1<<30})`, czyli zera od offsetu 0 przez cały plik. `@tile:8`: `fileName` ok, `state == "error"`, `firstFrame == false`, `locate button:gallery.retry`.
   - `finally`: przywrócenie kopii.
   - `@button:gallery.retry`: `dialogs == [lightbox]`, `playing`, `firstFrame`. `sleep 400`, `time` większe. Zamknięcie.

### 6.13 scale (`scale.js:44-560`), tier scale, scenariusz `shell-empty`
Zmienne środowiskowe:
- `MEDIATAGGER_E2E_SCALE_FILES`: domyślnie 100 000, zakres 50 000–100 000, regex `^\d+$`. Inaczej błąd z tekstem `:48-51`.
- `MEDIATAGGER_E2E_PERF_STRICT=1`: bramka PERF-1 (Shift-click poniżej 200 ms).

Stałe: `RANGE = 10000`, `SOAK_CYCLES = 30`, `RATES = [0.5,0.75,1,1.25,1.5,2]`, `ROUTE_FRACTIONS` 0.05–0.4 (8 przystanków), `FLINGS = [50,-50]×3`, `DEEP_FRACTIONS = [0.6,0.75,0.9]`, `WHEEL_POINT = (720,520)`, `POLL_MS = 1000`, `INDEX_TIMEOUT = 30 min`, `SOAK_TILES = [5,6]`.

Stan współdzielony między krokami: obiekt modułowy `run = {directory, files, geometry}` (`:58`). W Ruście to stan speca w `Cx` (sekcja 7).

`record(name, value)` zapisuje `artifacts/gpui-e2e/scale/<ISO z ":" i "." zamienionymi na "-">/<case>.json` z `{case, files, ...value}` i wypisuje linię `# scale:`.

Pomocniki:
- `timed`: zwraca `value` i `ms` mierzone `performance.now()`.
- `until(pred, timeout)`: `probe` co 1 s.
- `spread`: `n`, `mean` (zaokrąglony), `p50`, `p95`, `max` z `percentile`.
- `framesBetween(after, upTo)`: `manifest.launch.frameLog`, potem `parseFrameLog`, potem `frameStats`. Bez frame logu zwraca null.
- `measureGrid` (`:132-154`): liczba kolumn przez `locate tile:k` do 64 sztuk, aż `y` się zmieni; `stride`; `wheel 3` i `-3` dają `stepPx`; `firstRowY`.
- `firstWholeIndex = ceil(scrollTop/stride - 1e-6) * columns`.
- `railJump(f)`: `locate timeline-rail`, klik w `(środek x, clamp(y + f*h))`, mierzony przez `timed`.
- `railTop`: `railJump(0)`, `Home`, `wheel -10`, `scrollTop == 0`.
- `bringIntoView(geometry, index)` (`:189-206`): do 60 rund wheel ograniczonych do ±50 kroków, potem `locate tile:index` i wysokość zgodna z kafelkiem.
- `startLongWork`: komenda, a błąd zawierający `/not idle/` zamienia na `{idle:false, error: pierwsza linia}`.
- `playing`: polling 100 ms do 15 s, aż `state == playing` i `firstFrame`.
- `advancing`: `sleep 400`, ta sama session, `frames` rosną, a `time` rośnie albo zawinął się o więcej niż 1 s.

Kroki:
1. **index.**
   - `files = scaleFiles()`. Jeśli `scanRoots != 0` albo `results != 0`, `scenario shell-empty`. Assert `{0,0}`.
   - `context.seed("large:<n>")` (`seedMs`).
   - Settings scan, `dialog media`, `startLongWork(click @button:settings.scan.chooseFolder)`. `until(operation.name == "add-folder" && !running)`: `errorKey == null`, nazwy rootów `["media"]`.
   - `startLongWork(click @button:settings.scan.rescanAll)`, `until(rescan && !running)` (`scanMs`): bez błędu, `results == n`.
   - `wait idle 120000`. `Escape`: `view == gallery`. `until(results == n && thumbnailsPending == 0, 120 s)`. `gallery.timeline` jest prawdziwe.
   - `record("index", {seedMs, scanMs, addClickIdle, scanClickIdle, operation, thumbnailFiles, release})`.
2. **PERF-7.** `restart(120000)`. `results == n`, `pending == 0`. `geometry = measureGrid`. Dla `DEEP_FRACTIONS`: liczba miniatur przed, `frames` przed, `railJump`: `thumbnailsPending == 0`. Zapis `{fraction, firstIndex, roundTripMs, waitedMs, newThumbnailFiles, tiles, frames}`. `record("perf-7", {measurement, launch, geometry, jumps, waitedMs})`.
3. **PERF-4.** Przebiegi `first` i `revisit` po `ROUTE_FRACTIONS` (jak wyżej, plus `pictures`). Asserty: te same `firstIndex` w obu przebiegach, w `first` każdy przystanek ma `newThumbnailFiles > 0`, w `revisit` każdy ma 0. `record("perf-4")`.
4. **PERF-6.** `railTop`. Rundy `warm-up` i `measured`: dla każdego z `FLINGS` `timed wheel 720 520 ±50` i zapis `{steps, settleMs: waitedMs, roundTripMs, scrollTop, newThumbnailFiles, frames}`. W rundzie measured każdy fling ma 0 nowych miniatur. `record("perf-6", {release, frameLog (względny), flings, settleMs, worstIntervalMs})`.
5. **PERF-1.** `@bulk-toggle`: `{true,0}`. `railJump(0.4)`, `anchor = firstWholeIndex`, który musi być większy niż `0.3*n`. `bringIntoView(anchor)`, `timed click @tile:anchor`: `count == 1`. `end = anchor + 9999 < n`. `railJump((end - 4*cols)/n)`, `bringIntoView(end)`, `timed click @tile:end left 1 Shift`: `count == 10000`. `record("perf-1", {anchor, end, singleClick, shiftClick, gateMs: 200, strict})`. `Escape`: `count == 0`. `@bulk-toggle`. W trybie strict: `shift.waitedMs < 200`.
6. **VID-18.** Bez libmpv: `# skipped …` i `record("vid-18", {skipped})`, return. W przeciwnym razie `scenario gallery-default`; potem 30 cykli:
   - `tile = SOAK_TILES[floor(c/2)%2]`;
   - `playing(click @tile)`: `openMs`, rosnąca `session`, `rate` przeniesiony z poprzedniego cyklu;
   - `wanted = RATES[c%6]`; menu szybkości, potem `|Δ|` razy `Tab` albo `Shift Tab`, potem `Return`: `[rate, speedMenu, session] == [wanted, false, session]`;
   - `advancing(playing(...))`;
   - co trzeci cykl ponownie otwarte menu i `Escape` zamyka najpierw menu;
   - `Escape`: `lightbox == null`, `notices == []`.

   `record("vid-18", {measurement, cycles, openMs: spread})`.

## 7. `session-files.js` w Ruście (dysk i baza dla speców)

**`session_roots(manifest)`** (`:34-61`). Odmowy (wszystkie komunikaty zaczynają się od `Refusing a session file: `):
- `status == "stopped"`;
- `scratch` nie jest absolutnym stringiem;
- `dirname(scratch) != realpath(temp_dir())` (Node `os.tmpdir()` respektuje `TMPDIR`, `std::env::temp_dir()` też);
- basename nie zaczyna się od `media-tagger-gpui-control-`;
- `scratch` jest symlinkiem;
- brak pliku `owner` albo jego zawartość różna od `manifest.id`.

Wynik: `media = scratch/media`, `appData = scratch/data/com.example.mediatagger.gpui.e2e`. Jeśli manifest podaje `media` albo `appData`, muszą być równe tym wartościom.

**`media_path(manifest, rel)`** (`:83-95`):
- `rel` musi być niepusty, bez `\0`, nieabsolutny;
- `target = normalize(media.join(rel))`, z rozwiązaniem `..` jak `path.resolve`;
- `target` i `real_location(target)` (realpath najbliższego istniejącego przodka plus reszta, `:64-78`) muszą leżeć **ściśle** wewnątrz `scratch`;
- odmowa, gdy `parent == scratch` i nazwa należy do `{owner, control.sock, Xauthority}`;
- `"."` zwraca katalog media, a `../stash/x` jest dozwolone.

**Operacje na plikach.**
- `copy_media(from, to, overwrite)`: źródło musi być zwykłym plikiem (`lstat`); `mkdir -p` celu; bez nadpisywania, gdy `overwrite == false` (`create_new`).
- `corrupt_media(rel, {offset=0, length=64, fill=0, truncate})`: `truncate` musi być liczbą całkowitą z zakresu 0..size, inaczej nadpisanie `min(length, size-offset)` bajtów wartością `fill`.
- `touch_media(rel, secs)`: atime i mtime.
- `seed_session_media(manifest, "large:<n>")`: każdy inny seed jest odrzucany; `media` musi być katalogiem i musi być pusty (sprawdza to `seed_media`); zwraca `n`.
- `thumbnail_file_count`: `appData/thumbs/*.jpg` bez `*.tmp.jpg`, bez rekursji; brak katalogu daje 0.
- `process_alive(pid)`: `kill(pid, 0) == 0` albo `EPERM`.

**`read_db`** (`:192-202`) odmawia, gdy `manifest.appPid` jest liczbą i proces żyje. `media.db` musi być zwykłym plikiem. Otwarcie: `rusqlite::Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NO_MUTEX)`. To ta sama semantyka co `node:sqlite {readOnly:true}`, więc **nie** używać `immutable=1`, bo baza jest w trybie WAL.

**`query_db(sql) -> Vec<serde_json::Map>`.** Mapowanie typów: `Null` → `null`, `Integer` → number (i64), `Real` → f64, `Text` → string, `Blob` → array. Dzięki temu asercje przepisuje się 1:1 przez `json!`.

**Kontrakt `halt`/`restart`.** Zawsze najpierw `halt`, potem `manifest()` czytany od nowa, potem baza. Nigdy obok działającej aplikacji.

**Testy** (`session-files.test.js:46-174`) potrzebują fałszywego scratcha: katalog `media-tagger-gpui-control-*` w `temp_dir` z plikiem `owner`.

## 8. Model specu w Ruście

```rust
pub enum Tier { Core, Video, Scale }               // kolejność = ranking
pub struct Spec { pub name: &'static str, pub tier: Tier, pub scenario: &'static str,
                  pub steps: &'static [Step] }
pub struct Step { pub name: &'static str, pub run: fn(&mut Cx) -> anyhow::Result<()> }

pub struct Cx<'a> {
    control: &'a mut dyn Control,
    pub spec: &'static str,
    pub evidence: PathBuf,
    root: PathBuf,
    state: Option<Box<dyn Any>>,                   // stan speca (scale: ScaleRun), zerowany na starcie speca
}
impl Cx<'_> {
    pub fn cmd(&mut self, name: &str, args: &[&str]) -> Result<Snapshot-or-Value>;   // value
    pub fn input(&mut self, name: &str, args: &[&str]) -> Result<Snap>;  // value["snapshot"]
    pub fn probe(&mut self) -> Result<Snap>;
    pub fn locate(&mut self, name: &str) -> Result<Bounds>;   // + center
    pub fn manifest(&self) -> Result<Manifest>;               // zawsze od nowa
    pub fn halt(&mut self) -> Result<()>; pub fn restart(&mut self, ms: Option<u32>) -> Result<Value>;
    pub fn seed(&mut self, seed: &str) -> Result<u32>;
    pub fn state<T: Default + 'static>(&mut self) -> &mut T;
}
```

**Snapshot.** `Snap(serde_json::Value)` z metodami:
- `at("lightbox.video.state")`: dotted path, brak klucza daje `&Value::Null`, czyli to samo co `undefined` lub `null` w JS;
- `i64()`, `f64()`, `str()`, `bool()`, `is_null()`.

**Makra asercji.** Zwracają `Err` zamiast panikować:
- `check_eq!(actual, json!(expected), "msg")`;
- `check!(cond, "msg {}", x)`;
- `check_close!(a, b, margin, what)`.

Komunikat błędu powinien zawierać oba JSON-y, tak jak `assert.deepEqual`.

Dodatkowo `run_step` opakowuje wywołanie w `std::panic::catch_unwind`, żeby przypadkowy `unwrap` dał „not ok” z evidence, a nie zabił runnera bez `stop`.

**Rejestr.** Kroki są nazwanymi `fn`, a nie closure'ami w `static`:
```rust
pub static SMOKE: Spec = Spec { name: "smoke", tier: Tier::Core, scenario: "gallery-default",
  steps: &[ Step { name: "the gallery shows the seeded tiles", run: gallery_shows_seeded_tiles }, … ] };
```
Opcjonalnie makro `spec!{ smoke, Core, "gallery-default", [ "…" => fn_a, … ] }`.

Rejestr: `pub static SPECS: &[&Spec] = &[&SMOKE, &STARTUP, …]`.

## 9. measure (`measure.js`, `measure-support.js`)

### 9.1 CLI
`cargo xtask measure <cmd>`, wynik jako pretty JSON na stdout. Przy błędzie komunikat na stderr i exit 1. Tekst `help` jest w `measure.js:9-16`.
- `fingerprint <dir>`: dokładnie 1 argument.
- `frames <log> [after] [upTo]`: od 1 do 3 argumentów; liczby muszą pasować do `^\d{1,15}$`, inaczej `"<name> must be a whole number\n<help>"`; domyślnie `after = 0`, `upTo = ∞`.
- `memory <pid>`: liczba jak wyżej.
- Cokolwiek innego wypisuje help jako błąd.

### 9.2 fingerprint (`:14-55`)
- `base = realpath(root)`. DFS po katalogu bez wchodzenia w symlinki: `Dirent.isDirectory()` jest fałszywe dla linku, więc link do katalogu trafia na listę jako link.
- Dla każdego nie-katalogu: `lstat` daje `{relative, size, mtimeNs = mtime*1e9 + mtime_nsec, link}`.
- Linia: `${link?"l":"f"}\t${relative}\t${size}\t${mtimeNs}`.
- Linie sortowane i hashowane SHA-256 jako `line + "\n"`.
- Wynik: `{files, bytes: string z sumy BigInt, sha256: hex}`.

Pułapki parzystości:
- JS sortuje po jednostkach UTF-16. Kolejność różni się od bajtowej w UTF-8 tylko przy znakach spoza BMP w zestawieniu ze znakami U+E000–FFFF.
- Nazwy, które nie są poprawnym UTF-8, Node dekoduje z U+FFFD; w Ruście `to_string_lossy` da ten sam wynik.
- Odcisk „przed” i „po” musi pochodzić z tej samej implementacji. To zapisać w docs (testing.md:465-480).

### 9.3 frames (`:62-116`)
- **Parsowanie.** Linia `^(\d+) (\d+) (\d+)$` daje `{frame, startUs, tookUs}`. Puste linie są pomijane. Uszkodzona ostatnia linia jest pomijana tylko wtedy, gdy tekst nie kończy się `\n`. Każda inna uszkodzona linia to błąd `Line N of the frame log is not a frame: "…"`.
- **`percentile` (nearest rank).** `rank = ceil(share/100 * n)`, ograniczony do zakresu `[1, n]`, wynik `sorted[rank-1]`.
- **`spread`** (sekcja w JS `:87-97`): `{mean, p50, p95, p99, max}`, każde zaokrąglone do 2 miejsc; przy pustym wejściu wszystkie `null`.
- **`frameStats`:**
  - wybrane klatki spełniają `after < frame <= upTo`;
  - `took = tookUs/1000`;
  - `intervals` to różnice kolejnych `startUs/1000`;
  - `spanMs = (last.start + last.took - first.start)/1000`, zaokrąglone do 1 miejsca, albo 0;
  - `over` to liczba `took > 16.7`;
  - wynik `{frames, spanMs, tookMs, over, intervalMs}`.
- W Ruście użyć structów z `Serialize`, żeby zachować kolejność kluczy. JS wypisuje `3`, a serde `3.0`. Nie przeszkadza to parserom, ale nie jest bajtowo identyczne.

### 9.4 memory (`:120-186`)
- **Rodzice.** Dla każdego numerycznego katalogu w `/proc`: `stat` → `parent = tokens(after last ")"+2)[1]`.
- **Potomkowie.** BFS od `pid`, rodzice przed dziećmi.
- **Dla każdego procesu:**
  - `status`: `Name` oraz pola w kB `VmRSS`, `VmHWM`, `RssAnon`, `RssFile`, `RssShmem`, `VmSwap` (brak pola oznacza brak klucza, nie `null`);
  - `Pss` ze `smaps_rollup` regexem `^Pss:\s+(\d+) kB$` (multiline), albo `null`.
- **Wynik:** `{processes:[{pid, name, …pola, Pss}], totalRssKb, totalPssKb}`.

### 9.5 Testy
`measure-support.test.js:31-191` (fałszywy `procRoot` w tempdirze). `procRoot` warto parametryzować także w Ruście.

## 10. Testy do przeniesienia, wszystkie bez display

| Źródło JS | Co przenieść |
|---|---|
| `gpui-e2e-support.test.js:164-592` | argumenty; smoke na `FakeControl` (`standIn`, `:47-160`: brak tooltipa, tooltip za wcześnie, zła odpowiedź robi jedno evidence i pomija resztę, błąd evidence nie przykrywa błędu kroku); TAP; stem; walidacja i kolejność speców (smoke pierwszy); domyślne tiery, bramki i odmowa jawnego wyboru; libmpv z wstrzykniętymi `list`/`exists`; `run_specs` (przełączanie scenariuszy, porażka kończy tylko spec, numeracja, `ok`); `session_start_arguments` dla samego `scale` |
| `seed.test.js`, `fixtures.test.js` | sekcja 5.3 |
| `scenarios.test.js` | sekcja 4.3; plus (wariant a) walidacja kroków `gpui` i ograniczenie do `INPUT_COMMANDS` + `wait` |
| `session-files.test.js` | sekcja 7 |
| `measure-support.test.js` | sekcja 9.5 |
| `controller-support.test.js` | `parse_controller_line`, `settles_within` |
| `guards.test.js:195-228` | runner odmawia przy locku (status 1, komunikat, nic nie zbudowane ani zablokowane); `--list` (7 linii dla smoke); `--headed` daje `Unknown arguments ["--headed"]`. W Ruście przez funkcję z rootem w tempdirze |

**Kryterium akceptacji przed usunięciem JS:**
- `cargo xtask e2e --list` musi być bajtowo równe zachowanemu wyjściu `node e2e/gpui/gpui-e2e.js --list`;
- `cargo xtask measure fingerprint <dir>` musi dać to samo co wersja JS dla katalogu z nazwami ASCII;
- goldeny PNG z sekcji 5.3 muszą się zgadzać.

## 11. Ryzyka (timingi, kolejność, idle, typy)

1. **Idle jako jedyna synchronizacja.** Każda komenda wejścia wraca dopiero przy idle (20 s). Klient w procesie odpada z ~50–100 ms narzutu na spawn `node` na każdą komendę, więc sekwencje są szybsze.
   - selection, krok 5: pętla do 10× (50 ms + RTT) nadal daje ≥500 ms > `DRAG_HOLD_DELAY` 150 ms. Pętli nie usuwać.
   - tags-v2 `reveal`: `locate` czyta „ostatnią klatkę”, a `wheel` wraca po idle. OK.
   - Limity VID-3 (2 s i 5 s) staną się łatwiejsze do spełnienia.
   - `roundTripMs` w scale spadną. Wyniki nie są porównywalne ze starymi, co trzeba zapisać w testing.md:437.
2. **Teksty błędów są kontraktem.**
   - `not idle` łapie scale (`:214`);
   - `Refusing to run the GPUI session test: …`, `Unknown arguments [...]` i `Usage:` sprawdzają testy guardów;
   - `locate` musi zwracać `Err`, bo tags-v2 polega na `assert.rejects(command("locate", …))`.
3. **Liczby w JSON.** serde rozróżnia `7` (u64) i `7.0` (f64), JS nie. Dotyczy:
   - porównań `rate`, `volume`, `time`, `duration` w video i scale;
   - VID-18 `current.rate == rate` przy `rate = 1`;
   - `[true, 0.4, 1.5]`;
   - porównania `factEquals` w porcie kontrolera (`JSON.stringify(7.0) == "7"`).

   Porównywać liczby przez `as_f64()` (helper `num_eq`), nigdy przez `Value == json!(1)`.
4. **`null` kontra brak klucza.** JS `?.` daje `undefined` i spece z tego korzystają (`lightbox?.fileName`, `removed.lightbox?.asset.favorite ?? false`). `Snap::at` musi zwracać `Null` dla brakującej ścieżki.
5. **Kolejność i stan.**
   - Specy są sortowane, a każdy poza pierwszym przełącza scenariusz. `settings-ops` przełącza scenariusz również **wewnątrz** kroków 2–5.
   - Stan modułowy JS: `run` w scale, `templateBuilds` w fixtures (cache na proces). W Ruście stan speca jest jawny i zerowany na starcie speca.
   - `startup`, krok 2, enkoduje media bez templatu (3× ffmpeg, kilka sekund).
6. **`group_concat`** ma nieokreśloną kolejność. library-edits ma po jednym tagu na plik, tags-v2 sortuje. Zachować.
7. **WAL i `readDb`.** Tylko po `halt`, tryb tylko do odczytu. `node:sqlite` dziś działa przy tych samych flagach, więc rusqlite zadziała tak samo. Nie dodawać `immutable`.
8. **Sygnały.** Maska sygnałów dziedziczy się przez `exec` (sekcja 3.3). `stop()` musi być idempotentny i wołany na każdej ścieżce: po ostatnim kroku, po błędzie startu, po panice w kroku (`catch_unwind`).
9. **Zastępstwo IPC (sekcja 3.2)** wymaga zmiany w porcie kontrolera, czyli zgrania z tamtą częścią planu.
10. **Root i cwd.** Alias działa tylko z korzenia, a ścieżki lock/evidence liczą się względem roota. Nie używać `CARGO_MANIFEST_DIR` w kodzie produkcyjnym tam, gdzie testy guardów potrzebują roota w tempdirze.
11. **Strefy czasowe.** Seedy i etykiety są w UTC, z dniami 15–20 w południe. Formatowanie etykiet nie może zależeć od lokalnej strefy.
12. **ffmpeg w `test:rust`** (sekcja 1): nowa zależność gate'u. Do decyzji.
13. **Kroki `gpui` scenariuszy** nie są dziś wykonywane (sekcja 4.2). To decyzja i poprawka docs, a nie cichy port.
14. **Pierwsze `cargo xtask`** kompiluje crate i jego zależności (client, core, bundled SQLite). To dochodzi do `READY_TIMEOUT` 45 min, który i tak dotyczy tylko kontrolera. W tym czasie nie trzyma się żaden lock.

## 12. Kolejność wdrożenia (etapy do osobnych commitów)

1. **Szkielet** `xtask`, alias w `.cargo/config.toml`, `main` z dispatch. `cargo check` i clippy.
2. **`measure`** z testami. Zamiana `bun run measure` w `CLAUDE.md:122`, `docs/development/setup-and-build.md:97,144` i `docs/development/testing.md:465-478`. Usunięcie `measure*.js`.
3. **`png` i `seed` i `fixtures`, potem `scenarios`** (opisy; decyzja z 4.2) z testami. Przepisanie testów `media_tagger_client/src/scenario.rs:1023-1072,1335-1343,1405-1407,1510-1520,1529-1562` na testy w `xtask`. API `seed_media` i `require_scenario` przekazać portowi kontrolera. Do czasu tego portu JS-owy `gpui-control.js` dalej używa `seed.js` i nic jeszcze nie jest usuwane.
4. **`session_files`** z testami.
5. **Rdzeń runnera:** args, rejestr, select, bramki, libmpv, list, `run_steps`/`run_specs`, TAP, evidence, `FakeControl` i testy. Porównać `--list` z JS.
6. **Launcher i klient** (sekcja 3) z wariantem `ControlLauncher::Node`. Sygnały.
7. **Specy po kolei:** smoke, appearance, selection, timeline, groups, startup, library-edits, settings-ops, tags-v2, video, scale. Każdy uruchamiany przez `cargo xtask e2e --spec <name>`. To komenda display-bound i seryjna: tylko przez użytkownika albo w osobnym, świadomym kroku, nigdy obok locka.
8. **Po porcie kontrolera:** przełączenie na `ControlLauncher::Xtask` i usunięcie `e2e/gpui/{gpui-e2e*,controller*,session-files*,seed*,scenarios*,timeline-steps,specs/,scenarios/,scenarios.json}` oraz `e2e/fixtures*`.
9. **Dokumentacja w tej samej zmianie:**
   - `docs/development/testing.md`: 276-278, 280-308, 409-445, 459-481;
   - `docs/development/setup-and-build.md`: 96-97, 108, 132, 144;
   - `CLAUDE.md`: 57, 91, 121-122 i zasada scenariuszy;
   - `.claude/rules/gpui-port.md:23-24`, `.claude/rules/testing-e2e.md:14,17`;
   - `.claude/skills/verify-mediatagger/SKILL.md:151-153` i `features/README.md:3,15`;
   - `.claude/agents/review-conventions.md:49-50`, `review-tooling.md:41-42`;
   - `.claude/skills/audit/references/batches.json:121-122`;
   - `docs/architecture/system-overview.md:225`;
   - `docs/frontend/gpui-architecture.md:337`;
   - `docs/subsystems/database.md:295`, `data-safety-and-portability.md:216`, `search-tags-and-media-groups.md:448`;
   - nowy ADR (narzędzia w Rust `xtask`, usunięcie Bun i Node, scenariusze w jednym źródle) dopisany do indeksu w `docs/adr/README.md`.
