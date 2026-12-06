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

# Port sterownika okna E2E (`gpui:control`) z JS do Rusta (`cargo xtask`): specyfikacja

## 0. Zakres i mapa plików

**W zakresie (kod produkcyjny):**

| Plik JS | Rola | Importuje |
|---|---|---|
| `e2e/gpui/gpui-control.js` (825 linii) | CLI: klient i demon `start` | `scripts/gpui-build-e2e.mjs`, `e2e/display.js`, `gpui-control-support.js`, `scenarios.js`, `seed.js` |
| `e2e/gpui/gpui-control-support.js` (1310) | czyste funkcje, strażniki, parsery, kanał probe, kolejka, grupy procesów | tylko `node:*` |
| `e2e/gpui/controller.js` + `controller-support.js` | strona launchera (używa jej `gpui-e2e.js`) | `gpui-build-e2e.mjs` (`projectRoot`) |
| `e2e/gpui/session-files.js` | dysk i DB sesji dla specs | `gpui-control-support.js`, `seed.js` |
| `e2e/display.js` | `assertPrivateDisplay` (dowód prywatnego Xvfb) | — |
| `e2e/fixtures.js` | PNG z `packaging/linux/icons`, GIF/MP4 z ffmpeg | — |
| `e2e/gpui/seed.js` (428) | seedy scenariuszy | `fixtures.js` |
| `e2e/gpui/scenarios.js` + `scenarios/*.js` (32 pliki) + `timeline-steps.js` + `scenarios.json` | katalog scenariuszy | `gpui-control-support.js`, `seed.js` |
| `scripts/gpui-build-e2e.mjs` (111) | build E2E i stałe tożsamości | — |
| `e2e/gpui/index.js` | loader `node --test e2e/gpui` | — |

Osobne moduły wejścia, `gpui-launch` czy `session-support` nie istnieją. Testy `gpui-input.test.js`, `gpui-launch.test.js` i `session-support.test.js` sprawdzają funkcje z `gpui-control-support.js`.

**Poza zakresem, ale używają portowanego API:**
- `gpui-e2e.js` i `gpui-e2e-support.js` (runner `test:e2e:gpui`) oraz `specs/*.js`. Specs importują `session-files.js` (`mediaPath`, `copyMedia`, `corruptMedia`, `touchMedia`, `queryDb`, `thumbnailFileCount`), `seed.js` (`BROKEN_MP4_*`, `LARGE_SEED_MAX`, `timelineSeedFiles`, `plainPng`) i `SCREEN`.
- `measure.js` i `measure-support.js` (`bun run measure`).

Port drivera musi wystawić te same funkcje jako bibliotekę crate'a xtask.

**Rust, który czyta dziś pliki JS (trzeba go zmienić razem z portem):**
- `src-gpui/crates/media_tagger_client/src/scenario.rs:1023-1072`: `catalogue()` czyta `e2e/gpui/scenarios.json`. `js_string_field` parsuje `id:`, `theme:` i `seed:` z `scenarios/<id>.js`.
- `scenario.rs:1335-1343`, `:1405-1407`, `:1510-1520`, `:1531-1553`: tekstowo przeszukują `e2e/gpui/seed.js` (`CONTROL_SEED_ORDER = Object.freeze([`, `CONTROL_DUPLICATE_NAME = ...`, `export const TIMELINE_GROUP_KEY = "trip";`, `TIMELINE_GROUP_TILES = Object.freeze([1, 2]);`, `exportconstSEEDS=Object.freeze([...]);`).
- `scenario.rs:1557-1561`: sprawdza, że `scenarios/kit.js` nie istnieje.
- `scenarios.test.js:39-54` (JS) robi to samo w drugą stronę: regexem `id: "…",\s*theme: ThemeName::(Dark|Light),` czyta `SCENARIOS` ze `scenario.rs`.

---

## 1. Architektura procesów

```
terminal A: gpui-control start [...]  ──► DEMON D (długożyjący; pid w lock i manifeście)
   D: własne grupy procesów (spawn detached=true → setsid/pgid):
       • krótkie: prerequisites (Xvfb -help …), build (bun run gpui:build:e2e), xauth add
       • długie: Xvfb :N, aplikacja media_tagger_gpui --control [--scenario id]
   D: krótkie narzędzia X przez execFile (BEZ własnej grupy, nieśledzone):
       xdotool, xprop, import (przez xTool z env 4 zmiennych), magick identify,
       xdotool version (doctor), <binary> --identifier
   D ⇄ aplikacja: stdin (JSON per linia) / stdout (linie "@tagrove-e2e {json}";
       reszta stdout → process.log; stderr aplikacji → bezpośrednio fd process.log)
   D nasłuchuje: Unix socket <scratch>/control.sock (chmod 600)

terminal B: gpui-control <cmd> <session> [args] ──► KLIENT C (krótki)
   C: waliduje id i komendę → czyta artifacts/gpui-control/<id>/session.json
      → (komendy input: assertInputDisplay) → connect(manifest.socket)
      → zapis 1 linii JSON → czyta do EOF → JSON → stdout (pretty) / stderr+exit 1
```

**Launcher** (`controller.js:18-100`, używa go `gpui-e2e.js:56`):
- spawn `node gpui-control.js start ...startArguments` ze stdio `[ignore, pipe, pipe, ipc]`.
- Czyta linie stdout `BUILD <id>; …` i `READY {json}` (`controller-support.js:14-27`). Czeka maksymalnie `READY_TIMEOUT_MS = 45 min`.
- Komendy klienta wywołuje przez `execFile(node, [script, name, id, ...args])` z `timeout 200_000`, `maxBuffer 16 MiB`. Stdout parsuje jako JSON. Błąd ma postać `${label} ${name} ${args} failed: ${stderr||message}`.
- `stop()` (`controller.js:84-98`):
  1. Jeśli dziecko żyje i był READY, wysyła komendę `stop`.
  2. Jeśli dziecko nie skończy się w 5 s (gdy był READY) albo w 0 s (gdy nie był), wysyła mu `SIGTERM`.
  3. Czeka `STOP_TIMEOUT_MS = 90_000`, inaczej rzuca `…did not stop within 90000 ms; inspect its lock and session before any manual recovery.`
- Kanał IPC: demon w `gpui-control.js:661-664` robi `process.once("disconnect")`, a potem cleanup i exit 1.

---

## 2. Ścieżki i układ katalogów

- `projectRoot` to katalog nad `scripts/` (`gpui-build-e2e.mjs:13`). W JS zależy od położenia skryptu, więc testy guard kopiują checkout.
- `evidenceRoot = <root>/artifacts/gpui-control` (`gpui-control.js:78`), tworzony z `mkdir -p`.
- `lockPath = <root>/artifacts/gpui-control/active.lock` (`GPUI_CONTROL_LOCK`, support:23).
- Katalog dowodów sesji: `<evidenceRoot>/<id>/` (mode 0700, `mkdir` bez `recursive`, więc błąd, gdy istnieje). `id` to 32 znaki hex z `randomBytes(16)`.
  - `session.json`: manifest, nadpisywany całością, pretty z wcięciem 2.
  - `process.log`: append. Trafia tu wyjście wszystkich `ownedSpawn`, stderr Xvfb, linie stdout aplikacji spoza protokołu i stderr aplikacji (fd).
  - `actions.jsonl`: jedna linia na zdarzenie (sekcja 3).
  - `screen-NNNN.png`: `screenshot`, licznik 4-cyfrowy od 0001 per demon.
  - `frames-NN.log`: tylko `--frame-log`, jeden plik na launch, NN od 01.
  - `failed-<spec>-NN-<step>.{png,log,json}`: pisze runner `gpui-e2e`, nie driver.
- Scratch: `mkdtemp(realpath(os.tmpdir()) + "/media-tagger-gpui-control-")` (`gpui-control.js:668`). `os.tmpdir()` respektuje `TMPDIR`.
  - `owner`: zawartość = id, mode 0600, bez nowej linii.
  - `data/`, `config/`, `cache/`, `media/`, `runtime/` (mode 0700).
  - `data/com.example.mediatagger.gpui.e2e/`: profil (`media.db`, `thumbs/`, `instance.lock`, ...), tworzy go aplikacja.
  - `Xauthority`: pusty plik 0600, potem `xauth add`.
  - `control.sock`: socket, chmod 0600.
  - `settle.png`: tymczasowy, usuwany po settle.
  - `seed-template/`: `playable.gif`, `playable-1.mp4`, `playable-2.mp4`, kodowane raz na demon.
  - `runtime/bus` nie istnieje (celowo).

---

## 3. Manifest, `actions.jsonl` i lock

**`session.json`** (`gpui-control.js:670-680` oraz późniejsze przypisania):
```json
{ "id": "<32hex>", "pid": <pid demona>, "status": "starting|ready|stopped",
  "evidence": "<abs>", "scratch": "<abs>", "socket": "<scratch>/control.sock",
  "appData": "<scratch>/data/com.example.mediatagger.gpui.e2e",
  "media": "<scratch>/media", "scenario": null|"<id>",
  "display": ":N", "displayPid": <pid Xvfb>, "appPid": <pid>|null,
  "launch": { "windowMs","helloMs","idleMs","settledMs","spawnedAt","frames","frameLog","release" },
  "failure": "<String(error)>" }
```
- `display` i `displayPid` dochodzą w :759-760, `appPid` w :482. `appPid` dostaje `null` po `halt` (:584).
- `launch` dochodzi w :529-535. `spawnedAt` to epoch ms, `frames` pochodzi z `idle.snapshot.frames` albo jest `null`.
- `failure` pojawia się tylko przy błędzie startu (:815).
- `status`: `starting` przy pierwszym zapisie, `ready` w :764, `stopped` w cleanup (:555).

**`actions.jsonl`** (`record`, :241-245). Każda linia to `{"time": ISO, ...}`:
- przed komendą: `{phase:"before", command, args}`;
- po sukcesie: `{phase:"after", command, args, value}`;
- po błędzie: `{command, args, error:String(error)}` (bez `phase`; przy błędzie parsowania nie ma też `command`);
- przy błędzie startu: `{phase:"startup", error}`.

**Lock `artifacts/gpui-control/active.lock`:**
- Format: `JSON.stringify({id, pid})`, kompaktowy, bez nowej linii. `pid` to pid demona.
- Tworzenie: `acquireLock` (support:365-377) robi `open(lockPath,"wx")` (O_CREAT|O_EXCL). Przy EEXIST rzuca `A GPUI controller may already own this checkout. Inspect ${lockPath}; do not delete a live lock.`
- Kolejność w `start`: lock powstaje PO walidacji tożsamości, wczytaniu katalogu scenariuszy i `requireScenario`, ale PRZED `mkdir` dowodów (:216-220).
- Zwolnienie: `releaseLock` (support:381-392):
  1. zamyka uchwyt;
  2. czyta plik i parsuje JSON (każdy błąd, w tym ENOENT, daje `false`);
  3. usuwa plik tylko wtedy, gdy `owner.id === id` (inaczej `false`).
- Zwolnienie jest ostatnim krokiem `cleanup` (:558). Gdy któraś grupa procesów się nie zatrzyma, cleanup rzuca wcześniej, więc lock i scratch zostają do inspekcji.
- Reguła stale: **brak**. Nikt nie wykrywa ani nie usuwa martwych locków. Klient przy ENOENT/ECONNREFUSED socketu mówi wprost „Never delete a lock because a client cannot connect.” Rust nie może dodać automatycznego usuwania stale lock (to zasada z CLAUDE.md).
- `gpui-e2e.js:42-45` sprawdza `existsSync(lock)` przed czymkolwiek: `Refusing to run the GPUI session test: artifacts/gpui-control/active.lock exists: a gpui:control session owns this checkout. Stop it first; never delete a live lock.`

---

## 4. Protokół klient ↔ demon (Unix socket)

- Ścieżka: `manifest.socket = <scratch>/control.sock`. `validateSocketPath` (support:1263-1272) liczy bajty UTF-8 i dopuszcza ≤ 107 (`SOCKET_PATH_LIMIT`). Inaczej: `The control socket path is ${bytes} bytes; Linux allows 107. Start with a shorter TMPDIR.`
- Klient (`gpui-control.js:148-201`):
  1. `command` puste albo `help` → wypisuje help na stdout, exit 0.
  2. `start` → `parseStartArguments`.
  3. Pozostałe: `validateSessionId(id)` (regex `^[a-f0-9]{32}$`, błąd `Expected a session ID from start.`) → `validateRequest({command,args})` → odczyt `session.json`. Brak pliku daje błąd ENOENT z Node, a test oczekuje `/ENOENT/` w stderr.
  4. Jeśli `manifest.status==="stopped"` i komenda to `stop`: wypisuje kompaktowo `{"status":"stopped","evidence":…}`, exit 0, bez łączenia.
  5. Dla `INPUT_COMMANDS`: `assertInputDisplay(manifest, process.env)` przed połączeniem.
  6. `connect`, timeout gniazda 180 000 ms (`Control command timed out`). Błąd ENOENT/ECONNREFUSED daje: `The controller for ${id} is not reachable (${code}); it may have exited. Inspect ${evidence}/session.json and the checkout lock. Never delete a lock because a client cannot connect.`
  7. Wysyła `JSON.stringify({command,args}) + "\n"`, czyta do `end` i parsuje JSON. Gdy parsowanie się nie uda: `Controller closed without a response`.
  8. Jeśli `ok` → `console.log(JSON.stringify(value, null, 2))`, exit 0. Inaczej `throw new Error(result.error)` → stderr `String(error)` (efekt: `Error: Error: …`), exit 1.
- Serwer (:766-807):
  - timeout gniazda 180 s (destroy), błędy gniazda ignorowane;
  - bufor > 16 000 znaków → destroy;
  - po pierwszym `\n`: `JSON.parse(całość)` → `validateRequest` → `commands.dispatch(request, job, () => socket.destroyed)`;
  - odpowiedź: `{"ok":true,"value":…}\n` albo `{"ok":false,"error":"Error: …"}\n`, potem `socket.end`;
  - nieoczekiwany wyjątek → `console.error` i destroy.
- Kolejka (`createCommandQueue`, support:1231-1261):
  - komendy wykonują się szeregowo;
  - `stop` omija kolejkę i rusza od razu;
  - zadanie, które startuje, gdy `stopping` jest ustawione, rzuca `SESSION_STOPPING` („The session is stopping or stopped; the command was not run.”);
  - zadanie, którego klient się rozłączył, rzuca `CLIENT_GONE` („The client disconnected before the command started; it was not run.”);
  - błąd jednego zadania nie blokuje następnych.
  - `poll()` nie ma wywołań w `gpui-control.js` (relikt konsoli Tauri), ale ma test. W Ruście można go pominąć razem z tym testem.

---

## 5. Protokół demon ↔ aplikacja (ADR 0053/0063)

**Uruchomienie:** `<binary> --control [--scenario <id>]`, cwd = projectRoot, env aplikacji (sekcja 11), stdio `[pipe, pipe, fd process.log]`, własna grupa procesów (:451-463).

**Stdout:**
- `createLineSplitter` (support:917-934) tnie po `\n`, zdejmuje końcowe `\r`, a przy końcu strumienia oddaje ostatnią niepełną linię.
- `parseProbeLine` (:905-913): linia musi zaczynać się od `"@tagrove-e2e "`, reszta to obiekt JSON (nie tablica, nie null). Każda inna linia trafia do `process.log`.

**Hello:**
- Pierwsza linia aplikacji: `{"hello":1,"identifier":"com.example.mediatagger.gpui.e2e"}`.
- Inna wersja: `Unsupported control surface version ${json}; expected 1.`
- Inny identyfikator: `Refusing the control surface of ${json}; the session runs ${identifier}.`
- Brak w ciągu `PROBE_HELLO_TIMEOUT_MS = 30_000` licząc od utworzenia kanału (nie od `await`): `The application did not announce its control surface within 30000 ms.`

**Żądania** (`request`, :1022-1076):
- id rośnie od 1 osobno dla każdego kanału, czyli dla każdego launchu.
- Linie (dokładne bajty, test :450-453):
  - `{"id":N,"request":"probe"}`
  - `{"id":N,"request":"idle","timeoutMs":T}` (T całkowite, 1..120000, domyślnie 20000)
  - `{"id":N,"request":"dialog","paths":[abs...]}` (1..8 ścieżek absolutnych)
  - `{"id":N,"request":"dialog","cancel":true}`
  - `{"id":N,"request":"locate","name":"<bez @>"}`
- Kolejność kluczy: `id`, `request`, potem pozostałe.
- Walidacja po stronie demona zwraca `invalid(...)` dla: nieznanego `kind`, nazwy locate z `@`, złego dialogu i złego timeoutu.
- Budżet oczekiwania: dla `idle` `timeoutMs + PROBE_MARGIN_MS(5000)`, dla reszty 5000. Po przekroczeniu: `The application did not answer the ${kind} request within ${budget} ms.`
- Błąd zapisu do stdin od razu odrzuca żądanie.

**Odpowiedzi:**
- `{"id","ok":true,...}` rozwiązuje oczekujące żądanie po id; kolejność odpowiedzi może być dowolna.
- `ok` różne od `true` daje `The application refused the request: ${error ?? "no reason given"}`.
- Odpowiedź z nieznanym id jest pomijana, ale `handleLine` zwraca `true`.
- Kształty odpowiedzi:
  - idle/probe: `{id, ok, idle, busy:[...], waitedMs, snapshot}`;
  - dialog: `{id, ok, queued}`;
  - locate: `{id, ok, name, bounds:{x,y,width,height}}`.

**Zamknięcie:**
- Na wyjście aplikacji: `close("The application exited (${code ?? signal}); see ${evidence}/process.log")`.
- `stopApplication` woła `close("The application was stopped.")`.
- `close` odrzuca hello i wszystkie oczekujące żądania. Każde kolejne `request` od razu zwraca błąd z tym powodem.

**Reguła idle:** decyduje aplikacja (`media_tagger_client::probe::IdleWatch`, już w Ruście). Driver tylko:
- `requireIdle(reply, what)` (:1128-1134): gdy `idle!==true`, rzuca `The application was not idle ${what} (waited ${waitedMs} ms); busy: ${busy.join(", ") || "unknown"}.`, inaczej zwraca `{idle:true, waitedMs, snapshot}`;
- po każdej komendzie wejścia czeka `idle` z 20 000 ms;
- launch czeka `idle` z `launchTimeoutMs`;
- `wait idle` używa podanego timeoutu.

Lista `busy` jest w testing.md:356-370. Stałe po stronie aplikacji: `REPLY_PREFIX`, `PROTOCOL_VERSION`, `MAX_REQUEST_BYTES = 4096`, `MAX_DIALOG_PATHS = 8`, `DIALOG_ROOT_VARIABLE`, `FRAME_LOG_VARIABLE`, `MAX_IDLE_TIMEOUT = 120 s`, `Target::parse` (`media_tagger_client/src/probe.rs:37-65, 242-350`).

---

## 6. Komendy CLI

Składnia: `gpui-control <command> <session> [args]` (w Ruście `cargo xtask gpui-control …`). Arności (`COMMAND_ARITIES`, support:32-54):

| komenda | arność | serwer (`handle`, :563-646) | wynik `value` |
|---|---|---|---|
| `start` | — | sekcja 7 | stdout: `BUILD <id>; output: <evidence>/process.log`, potem `READY {doctor json}` (kompakt) |
| `stop` | 0 | `cleanup()` poza kolejką | `{status:"stopped", evidence}` |
| `logs` | 0 | bez doctora | `{process: ostatnie 24000 znaków process.log, evidence}` |
| `scenario <id>` | 1 | `requireScenario` → `doctor({application:false})` → `launch(scenario)` → `doctor()` | `{command, status:"ok", ...doctor}` |
| `halt` | 0 | `doctor({application:false})` → `stopApplication` → `appPid=null`, zapis | `{command, status:"halted", dataDir}` |
| `restart [ms]` | 0–1 | `doctor({application:false})` → `launch(null,{keep:true, idleTimeoutMs: restartTimeout(arg, launchTimeoutMs)})` → `doctor()` | jak `scenario` |
| `doctor` | 0 | `doctor()` + `xdotool version` (execFile z env procesu, 15 s). Błąd: `xdotool is not available (${code ?? message}); input commands cannot run.` | `{...health, xdotool:"<ver>"}` |
| `probe` | 0 | `doctor()`, potem request `probe` | `{idle, busy, snapshot}` |
| `wait idle [ms≤120000]` / `wait <fact> <value> [ms≤90000]` | 1–3 | `doctor()`, potem `requireIdle(idle)` albo `waitForFact` (poll co 50 ms) | idle: `{idle, waitedMs, snapshot}`; fact: `{path, value, waitedMs, snapshot}` |
| `dialog cancel` / `dialog <rel>...` | 1–8 | `doctor()` → `dialogAnswer(manifest.scratch, parseDialog)` → request `dialog` | `{command, queued}` |
| `locate <name>` | 1 | `doctor()` → `parseTargetName` → request `locate` | `{command, name, bounds, center}` |
| `screenshot` | 0 | `doctor()` → `capture(evidence/screen-NNNN.png)` | `{file, signature, width, height, scenario, state}` |
| `move/click/dblclick/modclick/press/release/drag/wheel/keys/type` | sekcja 9 | `doctor()` → locate dla każdego `@name` → `parseInput(expandTargets)` → `input()` | `{command, targets?: {name:{x,y}}, idle, waitedMs, snapshot}` |
| `help` / brak | — | — | tekst help (:87-146), exit 0 |

**`doctor(application=true)`** (:378-411):
1. Gdy Xvfb nie żyje: `The owned Xvfb exited`. „Żyje” znaczy: `exitCode===null && signalCode===null && liveGroupMembers(pid).length>0`.
2. Wynik bazowy: `{id, display, pid, displayPid, scenario, evidence}`. Przy `application:false` na tym koniec.
3. Gdy aplikacja nie żyje: `The application is not running; see ${evidence}/process.log. restart or scenario <id> starts it again.`
4. `windowProperties()`. Gdy zwraca `null`: `No window titled Tagrove GPUI E2E on :N`.
5. `assertWindowIdentity(props, {pid: app.pid})`.
6. Wymaga istnienia `<profil>/instance.lock`, inaczej `The application did not open its profile in ${dataDir}`.
7. Wynik pełny: `{...base, state:"ok", control:1, launch, appPid, title, windowClass: wmClass[0], dataDir}`.

**Kody wyjścia:**
- klient: 0 przy sukcesie, 1 przy każdym błędzie;
- `start` po READY trwa, dopóki nie dostanie `stop`. Wtedy w JS kończy się naturalnie z kodem 0 (zamknięty serwer i interwał, IPC odpięty przez `unref`). W Ruście trzeba jawnie wywołać `exit(0)` po wysłaniu odpowiedzi na `stop`;
- `start` przerwany sygnałem: SIGHUP daje 129, SIGINT 130, SIGTERM 143 (`signalExitCodes`, :86, :657-658), zawsze po cleanup;
- zniknięcie launchera (IPC disconnect) daje 1;
- śmierć Xvfb (monitor co 1 s, :809-811) daje 1;
- błąd cleanup przy wyjściu sygnałowym: `console.error` i 1;
- błąd startu: stderr `Startup failed: ${error}`, potem `String(error)` z `main`, exit 1.

---

## 7. `start` krok po kroku (`gpui-control.js:203-820`)

1. `parseStartArguments(rest)` (support:135-158):
   - flagi: `--release`, `--frame-log`, `--scenario <id>`, `--launch-timeout <ms>`;
   - każda flaga najwyżej raz;
   - wartość timeoutu przez `integer(text,"timeoutMs",20000,120000)`; nic innego nie jest dozwolone;
   - błąd: `Invalid control command or arguments (start takes --scenario <id>, --release, --frame-log and --launch-timeout <ms>). Run gpui:control help.`
2. `binary = target-e2e/{debug|release}/media_tagger_gpui`.
3. `validateGpuiE2eBuildConfiguration()` (`gpui-build-e2e.mjs:29-54`):
   - czyta `src-gpui/crates/media_tagger_gpui/src/profile.rs` i `identity.rs`;
   - wymaga, żeby zawierały `"com.example.mediatagger.gpui.e2e"` i `"Tagrove GPUI E2E"` (w cudzysłowach);
   - wymaga `targetDir != src-gpui/target`, kończącego się na `/target-e2e`.
4. `validateGpuiIdentity({identifier, windowTitle, targetDir, binaryPath}, root, {release})` (sekcja 11).
5. `loadCatalog()` i, jeśli podano `--scenario`, `requireScenario`. Nieznany scenariusz zatrzymuje start przed lockiem.
6. `mkdir -p artifacts/gpui-control`, `id = randomBytes(16).hex`, `acquireLock(lockPath, {id, pid})`.
7. Rejestracja handlerów SIGHUP/SIGINT/SIGTERM (cleanup, potem exit kod) i, przy IPC, `disconnect` (cleanup, exit 1). Uwaga: w JS dzieje się to po locku.
8. `mkdir evidence 0700`, mkdtemp scratch, plik `owner`, manifest (z `validateSocketPath`), zapis.
9. `mkdir data, config, cache, media` oraz `runtime` (0700).
10. Prerequisites przez `run()`. Każde to własna grupa procesów z wyjściem do `process.log` i wymaga exit 0:
    - `Xvfb -help`, `xauth -V`, `xprop -version`, `xdotool version`, `import -version`, `magick -version`, `${FFMPEG_PATH ?? "ffmpeg"} -version`.
    - Błąd: `${command} failed (${error ?? code ?? signal}); see ${evidence}/process.log`.
11. stdout: `BUILD ${id}; output: ${evidence}/process.log`.
12. `run("bun", ["run","gpui:build:e2e", ...(release?["--release"]:[])])`. W Ruście: ta sama logika buildu (sekcja 13.7) jako proces potomny we własnej grupie.
13. `assertBakedIdentifier(execFile(binary, ["--identifier"]).stdout)`. Bez timeoutu. Błąd: `Refusing to launch a binary built for "<x>" instead of com.example.mediatagger.gpui.e2e`.
14. `Xauthority`: pusty plik 0600, `cookie = randomBytes(16).hex`.
15. Pętla wyboru displayu (:705-758):
    1. `chooseDisplayNumber(isTaken, tried)`: pierwszy numer z 90..189, którego nie ma w `tried` i dla którego nie istnieje ani `/tmp/.X11-unix/X${n}`, ani `/tmp/.X${n}-lock`. Brak wolnego: `No free X display between :90 and :189 for the private Xvfb.`
    2. `run("xauth", ["-f", xauthority, "add", ":N", "MIT-MAGIC-COOKIE-1", cookie])`.
    3. `ownedSpawn("Xvfb", [":N","-displayfd","3","-screen","0","1440x900x24","-nolisten","tcp","-auth",xauthority,"-noreset"], stdio [ignore, ignore, pipe, pipe])`. Stderr dopisywany do `process.log`.
    4. Gotowość: dane z fd 3 akumulowane do dopasowania `/^\d+\n$/`. Limit 15 000 ms, inaczej `Xvfb readiness timed out`. Wyjście przed gotowością: `Xvfb exited before readiness`.
    5. Przy błędzie: gdy `stopping`, albo gdy Xvfb wciąż żyje (timeout), rzuca bez ponowienia. Gdy Xvfb padł, wyjmuje go z `children` i próbuje kolejnego numeru, maksymalnie 10 prób.
16. `manifest.display = ":"+number` (numer z displayfd), `displayPid`, `appEnvironment = sessionEnvironment(process.env, manifest)`, zapis.
17. `launch(initialScenario ?? null)` (sekcja 8), `status = "ready"`, zapis.
18. Serwer socketu, `chmod 600`, monitor Xvfb co 1000 ms.
19. stdout: `READY ${JSON.stringify(await doctor())}`.
20. Przy wyjątku w krokach 8–19: `Startup failed: …`, `manifest.failure`, `record({phase:"startup"})`, `cleanup()`, rethrow, exit 1.

**`ownedSpawn`** (:250-284):
- otwiera `process.log` (append); gdy `stopping`, zamyka go i rzuca `SESSION_STOPPING`;
- spawn z `detached:true` (nowa grupa, pgid = pid), `env = process.env`, chyba że podano inne, `cwd = root`;
- przy błędzie spawn wyjmuje dziecko z `children` i rzuca błąd;
- **sprawdzenie `stopping` i dodanie do `children` są atomowe względem cleanup** (jeden tick JS).

**`run`**: czeka na zakończenie, `retire` (`stopOwnedGroup` i wyjęcie z listy), `code !== 0` oznacza błąd.

---

## 8. `launch(scenario, {keep=false, idleTimeoutMs=launchTimeoutMs})` (:431-537)

1. `stopApplication()` (:413-422): `probe.close("The application was stopped.")`, `windowId=null`, `activated=false`, `retire(app)`.
2. Gdy `!keep`:
   - `resetScenarioState(scratch, id, E2E_ID)`: `assertOwnedScratch`, `rm -rf` profilu i `media`, `mkdir media`;
   - `seedMedia(media, scenario?.seed ?? "empty", {template: scratch/seed-template})`.
3. `frames = frameLog ? evidence/frames-${pad2(++launches)}.log : null`.
4. `beginLaunch` (support:885-889), dokładnie w tej kolejności:
   1. `xTool("xdotool", ["mousemove","720","450"])` (`POINTER_HOME`, `scenarios.js:78`);
   2. `capture(settle.png)`, sygnatura staje się baseline;
   3. spawn aplikacji, przy którym `manifest.scenario = scenario?.id ?? null` i `marks.spawned = now`.
   - Test (`gpui-launch.test.js:167-183`) pilnuje, że w kodzie przed `beginLaunch(` nie ma `capture(`, `ownedSpawn(` ani `xTool(`, i że w `launch` jest dokładnie jeden `ownedSpawn(`.
5. Kanał probe, splitter linii, obsługa `exit`, która zamyka kanał. Zapis `manifest.appPid`.
6. Okno:
   - co 100 ms przez maksymalnie `WINDOW_TIMEOUT_MS = 30_000`; przed każdą próbą sprawdza, czy aplikacja nie padła (`The application exited during startup (${code}); see …`);
   - `windowProperties()`. Gdy `wmClass.length && pid!==null`, woła `assertWindowIdentity` i kończy pętlę;
   - timeout: `No window titled Tagrove GPUI E2E within 30000 ms`. Znacznik `marks.window`.
7. `await hello`, znacznik `marks.hello`.
8. `requireIdle(request("idle",{timeoutMs: idleTimeoutMs}), "after its launch")`, znacznik `marks.idle`.
9. Settle:
   - `createSettleTracker(baseline)`, deadline `SETTLE_TIMEOUT_MS = 20_000`, odstęp `SETTLE_INTERVAL_MS = 200`;
   - w każdej iteracji: sprawdzenie wyjścia aplikacji, `capture`, request `probe`, `settled(signature, {animated: (snapshot?.animations ?? 0) > 0})`;
   - timeout: `The window did not settle within 20000 ms`.
10. `rm settle.png`, znacznik `marks.settled`.
11. `manifest.launch = {...launchTimes(marks), spawnedAt, frames: idle.snapshot?.frames ?? null, frameLog: frames, release}`, zapis.

**`createSettleTracker`** (support:402-411), z `previous` zaczynającym od `null`:
- `drawn = sig != baseline`;
- `settled = drawn && (animated ? previous !== null && previous !== baseline : sig === previous)`;
- na końcu `previous = sig`.

**`launchTimes`** (:164-174): wszystkie znaczniki skończone i niemalejące, inaczej `The launch marks are not in order: […]`. Zwraca `{windowMs, helloMs, idleMs, settledMs}` liczone od `spawned`.

**`capture(file)`** (:349-356):
1. `xTool("import", ["-display", D, "-window", "root", "png:"+file])`;
2. `execFile("magick", ["identify","-format","%# %w %h", file], {timeout:15000})` z env procesu (nie xTool);
3. `parseImageInfo`: regex `^([a-f0-9]{64}) (\d+) (\d+)$` po trim, inaczej `Unexpected image description: …`.

**`windowProperties`** (:358-376):
- `xTool("xprop", ["-display", D, "-name", "Tagrove GPUI E2E", "WM_NAME","_NET_WM_NAME","WM_CLASS","_NET_WM_PID"])`;
- błąd z numerycznym `code` (niezerowy exit) zwraca `null`; inne błędy (timeout, ENOENT) są rzucane dalej;
- parser `parseWindowProperties` (:337-351):
  - wartość właściwości: regex `^NAME\([A-Z0-9_]+\) = (.*)$` (multiline);
  - napisy w cudzysłowach: `"((?:[^"\\]|\\.)*)"`;
  - `title` = pierwszy cytat z `_NET_WM_NAME`, a gdy go nie ma, z `WM_NAME`;
  - `wmClass` = wszystkie cytaty z `WM_CLASS`;
  - `pid` = `_NET_WM_PID` po trim, gdy pasuje do `^\d+$`.

---

## 9. Wejście (ADR 0053), gramatyka i linie xdotool

**Stałe** (support:428-465):
- `SCREEN 1440x900x24`, przyciski `left=1, middle=2, right=3`;
- modyfikatory `Shift→shift, Control→ctrl, Alt→alt`;
- `KEY_ALIASES`: `Enter→Return, Esc→Escape, Space→space, Backspace→BackSpace, ArrowLeft/Right/Up/Down→Left/Right/Up/Down, PageUp→Prior, PageDown→Next, Control→ctrl, Shift→shift, Alt→alt`;
- `CLICK_COUNT_MAX=3`, `WHEEL_STEPS_MAX=50`, `KEYS_MAX=6`, `TYPE_MAX=256`;
- `DRAG_HOLD_DEFAULT_MS=200`, `DRAG_HOLD_MAX_MS=3000`, `DRAG_STEPS=8`, `DRAG_STEP_MS=30`, `CLICK_DELAY_MS=40`, `TYPE_DELAY_MS=12`.

**Prymitywy:**
- `integer(text,name,min,max)` (:467-472): regex `^-?\d{1,6}$`. Komunikaty `${name} is a whole number` i `${name} is from ${min} to ${max}`.
- `point`: x w 0..1439, y w 0..899.
- `button(name)` zna tylko trzy nazwy.
- `modifiers(spec)`: regex `^(Shift|Control|Alt)(\+(Shift|Control|Alt))*$`, bez powtórzeń.
- `key`: najpierw alias, potem regex `^[A-Za-z0-9_]{1,32}$`.
- Każdy błąd ma prefiks `Invalid control command or arguments (…). Run gpui:control help.` (:76-79). W Ruście tekst `Run …` warto zmienić na nową komendę, ale regexy testów pilnują prefiksu.

**`pointerOptions(args, {count, hold})`** (:567-595): argumenty w dowolnej kolejności, każdy rodzaj raz (`${kind} is given twice`):
- nazwa przycisku;
- spec modyfikatorów;
- przy `count`: `^\d$`, potem `integer` 1..3;
- przy `hold`: `^\d{1,4}$`, potem 0..3000;
- cokolwiek innego: `unexpected argument "<x>"`.

**`parseInput`** (:599-684) zwraca akcje:
- `move x y` → `{kind:move,x,y}`.
- `click x y [opts]` → `{kind:click,x,y,button,count,modifiers}`.
- `dblclick x y [button]` → click z `count:2`, bez modyfikatorów.
- `modclick <mods> x y [button]` → click z `count:1`.
- `press x y [button]`, `release [button]`.
- `drag x1 y1 x2 y2 [opts z hold]` → `{from,to,button,modifiers,holdMs}`.
- `wheel x y steps [mods]`: steps w -50..50, zero zabronione (`steps is not 0: positive turns down, negative up`).
- `keys k1..k6` → `{keys:[...]}`.
- `type text`: 1..256 znaków, regex `^[\x20-\x7e]+$`.

**Nazwane cele** (:506-552, ADR 0063):
- `TARGET_NAME`: `^(search-field|settings-button|bulk-toggle|language-field|timeline-rail|tile:(0|[1-9]\d{0,8})|theme-card:[a-z0-9-]+|settings-nav:[a-z0-9-]+|button:[A-Za-z0-9._-]+|field:[a-z0-9-]+|control:[a-z0-9-]+)$`, maksymalnie 160 znaków, opcjonalne `@`.
- `TARGET_COMMANDS`: `move, click, dblclick, drag`. Dla `drag` są dwa punkty, dla reszty jeden.
- `targetNames` i `expandTargets` zamieniają każdy `@name` na `x y`.
- `validateRequest` (:87-114) rozwija cele z atrapą `(0,0)` i sprawdza arność pikselową (`POINT_ARITIES`: `move [2,2]`, `click [2,5]`, `dblclick [2,3]`, `drag [4,7]`), potem woła `parseInput`. Dla `scenario`, `restart`, `wait`, `dialog` i `locate` woła odpowiednie parsery. Każdy argument musi być stringiem ≤ 256 znaków.
- `targetCenter` (:556-564): `floor(x + w/2)` i `floor(y + h/2)`, obcięte do okna. Gdy któraś granica nie jest skończona albo `w,h ≤ 0`: `The application located ${name} without bounds.`
- W `handle` cele lokalizuje się sekwencyjnie przed wejściem, w kolejności z argumentów.

**`xdotoolArguments(action, windowId)`** (:750-807), jedno wywołanie xdotool na komendę. `wrap` dodaje `keydown m…` na początku i `keyup` w odwrotnej kolejności na końcu. Złote linie z testów (`gpui-input.test.js:197-237`):
```
move  → mousemove --window W --sync X Y
click → [keydown…] mousemove --window W --sync X Y click --repeat C --delay 40 B [keyup…]
press → mousemove --window W --sync X Y mousedown B
release → mouseup B
drag  → [keydown…] mousemove --window W --sync X1 Y1 mousedown B sleep <hold/1000 toFixed(3)>
        (mousemove --window W px py sleep 0.030)×9 mouseup B [keyup…]
wheel → [keydown…] mousemove --window W --sync X Y click --repeat |s| --delay 40 (s<0?4:5) [keyup…]
keys  → key --delay 12 k1+k2+…
type  → type --delay 12 -- <text>
```

**`dragPath(from,to,8)`** (:732-746):
- `len = hypot`. Gdy `len ≥ 6`, wektor jednostkowy; inaczej `[1,0]`.
- `first = round(from + u*6)`, dalej 8 punktów `round(first + (to-first)*k/8)`, wszystko obcięte do okna. Razem 9 punktów.
- `Math.round` w JS to „połówki w górę”; w Ruście trzeba `(v+0.5).floor()`.

**`releaseArguments`** (:811-818):
- klawisze: dla `keys` same klawisze, dla reszty modyfikatory; odwrócone, jako `keyup`;
- dla `click`, `press` i `drag` dodatkowo `mouseup B`.

**`inputBudgetMs`** (:821-829): `10000` plus:
- drag: `hold + 9*30`;
- type: `len*24`;
- click: `count*80`;
- wheel: `|steps|*80`.

**`input()`** (`gpui-control.js:322-347`):
1. `assertInputDisplay(manifest, env demona)`.
2. `windowId ??= parseWindowId(xdotool search --name '^Tagrove GPUI E2E$')`. `parseWindowId` wymaga dokładnie jednego id `^\d{1,10}$`, inaczej `Expected one application window, xdotool found [...]`. `windowSearchArguments` escapuje znaki specjalne regexu.
3. Przy pierwszym wejściu launchu: `xdotool windowfocus --sync <id>`, `requireIdle(..., "after its window was activated")`, `activated = true`.
4. xdotool z budżetem. Przy błędzie: `xTool("xdotool", releaseArguments)` z ignorowaniem błędów, potem `xdotool failed for ${command}: ${stderr.trim() || message}`.
5. `requireIdle(idle 20000, "after ${command}")`.

**Wait i fakty** (:1139-1199):
- `parseWait`:
  - `idle`: maksymalnie 2 argumenty, timeout 1..120000, domyślnie 20000;
  - fakt: ścieżka `^[A-Za-z]+(\.([A-Za-z]+|\d{1,3}))*$` bez segmentów `__proto__`, `constructor`, `prototype`; `expected = JSON.parse(arg)`, a gdy się nie da, surowy tekst; timeout 1..90000, domyślnie 15000.
- `factAt`: schodzi tylko po własnych kluczach obiektów i tablic; gdy ścieżka nie prowadzi do wartości, zwraca `undefined`.
- `factEquals`: `actual !== undefined && JSON.stringify(actual) === JSON.stringify(expected)`.
- `waitForFact`: pętla probe; przy równości zwraca `{path, value, waitedMs, snapshot}`; po `timeoutMs` rzuca `${path} did not become ${json(expected)} within ${t} ms; it is ${json(actual ?? null)}.`; śpi 50 ms.

**Dialog** (:1093-1125):
- `parseDialog`: 1..8 argumentów.
  - `cancel` musi być jedynym argumentem i daje `{cancel:true}`.
  - Ścieżki muszą być niepuste, bez `\0`, nieabsolutne, bez segmentów `.` i `..` (dzielone po `/` lub `\`).
- `dialogAnswer`: `assertScratchPath`, `resolve(root, rel)` musi zaczynać się od `root + "/"`, inaczej `Refusing: a dialog path is outside the session scratch.`

---

## 10. Wywołania narzędzi zewnętrznych (dokładne)

| Narzędzie | argv | env | Kontekst |
|---|---|---|---|
| Xvfb | `-help` | process.env | prerequisite (`run`, grupa) |
| Xvfb | `:N -displayfd 3 -screen 0 1440x900x24 -nolisten tcp -auth <scratch>/Xauthority -noreset` | process.env | długi, grupa |
| xauth | `-V`; `-f <Xauthority> add :N MIT-MAGIC-COOKIE-1 <32hex>` | process.env | `run` |
| xprop | `-version`; `-display :N -name "Tagrove GPUI E2E" WM_NAME _NET_WM_NAME WM_CLASS _NET_WM_PID` | xTool | |
| xdotool | `version` (prereq i doctor, env procesu); `mousemove 720 450`; `search --name ^Tagrove GPUI E2E$`; `windowfocus --sync <id>`; linie z sekcji 9 | xTool (poza `version`) | |
| import | `-version`; `-display :N -window root png:<file>` | xTool | |
| magick | `-version`; `identify -format "%# %w %h" <file>` | process.env, 15 s | |
| ffmpeg (`$FFMPEG_PATH`) | `-version`; seedy (sekcja 13) | process.env | |
| ffprobe (`$FFPROBE_PATH`) | tylko `fixtures.test.js` | | |
| bun → cargo | `bun run gpui:build:e2e [--release]` → `cargo build --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui [--release]` z `CARGO_TARGET_DIR=src-gpui/target-e2e`, `MEDIATAGGER_GPUI_IDENTIFIER=com.example.mediatagger.gpui.e2e` | | |
| binarka | `--identifier` (bez timeoutu); `--control [--scenario id]` | env aplikacji | |

**xTool** (`createXTool`, :861-868):
- bez funkcji `prove` nie da się go zbudować (`An X tool runner needs its display proof.`);
- przy każdym wywołaniu: `env = displayEnvironment(manifest(), PATH)`, `prove(env)` (`assertPrivateDisplay`), dopiero potem `execute(cmd, args, {env, timeout, encoding})`;
- domyślny timeout 15 000 ms. Narzędzie wyszukuje się według `PATH` z tego env.

---

## 11. Strażniki (wszystkie; nie wolno ich osłabić)

1. **Tożsamość buildu** (`validateGpuiIdentity`, support:183-217):
   - `identifier === "com.example.mediatagger.gpui.e2e"`, kończy się na `.gpui.e2e` i nie należy do `TAURI_IDENTIFIERS` (`com.example.mediatagger`, `.dev`, `.e2e`);
   - `windowTitle === "Tagrove GPUI E2E"`;
   - `resolve(targetDir) === resolve(root,"src-gpui","target-e2e")` i ta ścieżka kończy się na `/target-e2e`;
   - `resolve(binaryPath) === join(expectedTarget, release===true ? "release" : "debug", "media_tagger_gpui")`. Tylko `true` daje release, więc `"yes"` oznacza debug.
   - Komunikaty: `Refusing GPUI control: expected isolated identifier …, received …`, `… expected isolated window title …`, `Refusing GPUI control with unsafe target directory: …`, `Refusing GPUI control with a binary outside the E2E target: …`.
2. **Konfiguracja buildu** (`validateGpuiE2eBuildConfiguration`): literały w `profile.rs`+`identity.rs`, target ≠ `src-gpui/target` (sekcja 7, krok 3).
3. **Wypieczony identyfikator**:
   - w skrypcie buildu: `--identifier` z exit 0 i trim równym E2E, inaczej binarka jest usuwana i pada błąd `GPUI E2E build produced a binary for … instead of …`;
   - w drivera: `assertBakedIdentifier` (sekcja 7, krok 13).
4. **Tożsamość okna** (`assertWindowIdentity`, :355-363):
   - tytuł równy E2E (`Refusing unexpected window title: …`);
   - `wmClass` niepuste i każdy element równy E2E (`Refusing unexpected window class: …`);
   - `pid` równy pidowi aplikacji (`Refusing a window of process P; the session owns Q`).
5. **Hello**: protokół 1 i identyfikator E2E (sekcja 5).
6. **Lock**: O_EXCL, usuwany tylko przez właściciela (sekcja 3); `test:e2e:gpui` odmawia startu, gdy lock istnieje.
7. **Scratch:**
   - `assertScratchPath` (:237-243): ścieżka absolutna, basename zaczyna się od `media-tagger-gpui-control-`. Komunikaty `…is not absolute.` i `…is not a GPUI controller root.`
   - `assertOwnedScratch` (:292-303): `dirname(resolve(root)) === realpath(tmpdir)`, prefiks, `lstat` nie jest symlinkiem, a `owner` ma treść równą `validateSessionId(id)`. Inaczej `Refusing unsafe temporary directory cleanup: …`.
   - `removeOwnedScratch` robi `rm -r` dopiero po tym sprawdzeniu.
8. **App-data** (`profileDirectory`, :311-322): `identifier === E2E`, `dirname(dir) === <scratch>/data`, `basename === E2E`. Inaczej `Refusing unsafe GPUI app data cleanup: …`. `resetScenarioState` usuwa tylko profil i `media`.
9. **Env aplikacji** (`sessionEnvironment`, :252-277):
   - punkt wyjścia: `{...process.env}` (HOME i PATH zostają);
   - nadpisuje `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_RUNTIME_DIR` (= `<scratch>/{data,config,cache,runtime}`), `DBUS_SESSION_BUS_ADDRESS=unix:path=<scratch>/runtime/bus`, `XAUTHORITY=<scratch>/Xauthority`, `DISPLAY` (po `assertPrivateDisplayName`), `LANGUAGE=en`, `LC_ALL=C.UTF-8`, `LANG=C.UTF-8`, `MEDIATAGGER_GPUI_SCENARIO_MEDIA=<scratch>/media`, `MEDIATAGGER_E2E_DIALOG_ROOT=<scratch>`;
   - usuwa `WAYLAND_DISPLAY`, `WAYLAND_SOCKET` i `MEDIATAGGER_GPUI_FRAME_LOG`;
   - ustawia `MEDIATAGGER_GPUI_FRAME_LOG` tylko dla `--frame-log`, ścieżka musi być absolutna (`Refusing: the frame log path is not absolute.`).
10. **Env narzędzi X** (`displayEnvironment`, :281-290): dokładnie 4 zmienne, `PATH`, `DISPLAY`, `MEDIATAGGER_NATIVE_DISPLAY=DISPLAY`, `XAUTHORITY=<scratch>/Xauthority`. `assertPrivateDisplayName`: `^:\d+$` i nie `:0`/`:1`, inaczej `Refusing: the session display is not a private display.`
11. **Dowód prywatnego Xvfb** (`assertPrivateDisplay`, `e2e/display.js:17-55`, parametry `procRoot="/proc"`, `uid=getuid()`):
    - `DISPLAY` pasuje do `^:(\d+)$`;
    - `DISPLAY === MEDIATAGGER_NATIVE_DISPLAY`;
    - numer > 1;
    - `XAUTHORITY` absolutny;
    - istnieje proces w `procRoot` z `stat(dir).uid === uid` (gdy uid jest zdefiniowane), z `basename(argv[0]) === "Xvfb"`, `argv[1] === DISPLAY` oraz (`argv[i]=="-auth"` dla `i>0` i `argv[i+1]===XAUTHORITY`) albo `environ` zawierającym `XAUTHORITY=<auth>`;
    - wszystkie komunikaty mają prefiks `Refusing native capture:`.
12. **Display wejścia** (`assertInputDisplay`, :835-854), sprawdzany u klienta przed połączeniem i w demonie przed każdym wejściem:
    - manifest musi mieć niepusty string `display` (`Refusing input: the session manifest names no display.`);
    - display przechodzi `assertPrivateDisplayName` (`Refusing input: "<d>" is not a private display.`);
    - `DISPLAY` wywołującego bez `.ekran` nie może być równy (`Refusing input: :N is the DISPLAY of the invoking environment, not a session's own display.`);
    - `WAYLAND_DISPLAY === display` też jest odrzucany (`Refusing input: :N is the Wayland session of the invoking environment.`).
13. **Socket**: długość ≤ 107 bajtów, chmod 0600, request ≤ 16 000 znaków, każdy argument ≤ 256.
14. **Display numer** 90..189, nigdy najniższy wolny.
15. **Id sesji** to zawsze `^[a-f0-9]{32}$`, więc żadnych ścieżek.
16. **Pliki sesji**: `session-files.js` (sekcja 13.4).
17. **Seedy**: tylko do pustego katalogu, operacje na „dokładnie control seed” (sekcja 13.1).
18. **Sygnały procesów**: tylko własne grupy (`kill(-pgid)`), nigdy po nazwie.

---

## 12. Sprzątanie, sygnały i timeouty

**`cleanup()`** (:539-561), idempotentny (zwraca tę samą obietnicę):
1. `stopping = …`, zatrzymanie monitora, `server.close()`.
2. Dla dzieci w odwrotnej kolejności `stopOwnedGroup`, z zebraniem błędów. Jakikolwiek błąd: `throw` (scratch, lock i status zostają).
3. `removeOwnedScratch(scratch, id)`.
4. `manifest.status = "stopped"` i zapis.
5. `releaseLock`.

**`stopOwnedGroup(child)`** (:1295-1310):
- dla sygnałów `SIGTERM`, potem `SIGKILL`:
  1. gdy grupa nie ma żywych członków, koniec;
  2. `kill(-pid, sig)` (ESRCH ignorowany);
  3. do 20 razy co 100 ms sprawdza, czy grupa jest pusta;
- jeśli nadal żyje: `Owned process group ${pid} did not stop; preserving temporary data.`

**`liveGroupMembers(pgid)`** (:1276-1293): dla każdego `/proc/<num>/stat` bierze tekst po ostatnim `)` plus 2 znaki i dzieli po spacji. Pole `[0]` to stan, `[2]` to pgrp. Zwraca pidy z `pgrp == pgid` i stanem różnym od `Z`. ENOENT/ESRCH pomija.

**Stałe czasowe:**

| stała | wartość | gdzie |
|---|---|---|
| `SOCKET_TIMEOUT_MS` | 180 000 | klient i serwer |
| `TOOL_TIMEOUT_MS` | 15 000 | xTool, magick, doctor |
| `WINDOW_TIMEOUT_MS` | 30 000 (poll 100) | launch |
| `SETTLE_TIMEOUT_MS` / `SETTLE_INTERVAL_MS` | 20 000 / 200 | launch |
| Xvfb readiness | 15 000, maksymalnie 10 numerów | start |
| `IDLE_TIMEOUT_MS` / `IDLE_TIMEOUT_MAX_MS` | 20 000 / 120 000 | wejście, launch, `--launch-timeout` 20 000..120 000 |
| `WAIT_DEFAULT_MS` / `WAIT_MAX_MS` / `WAIT_INTERVAL_MS` | 15 000 / 90 000 / 50 | `wait fact` |
| `PROBE_MARGIN_MS` / `PROBE_HELLO_TIMEOUT_MS` | 5 000 / 30 000 | kanał |
| monitor Xvfb | 1 000 | |
| launcher: READY / komenda / stop | 45 min / 200 000 / 90 000 (plus 5 000 przed SIGTERM) | `controller.js:12-14` |

**Uwaga o wyścigu w JS:** zbiór `children` ze sprawdzeniem `stopping` jest atomowy, bo JS ma jeden wątek. Test „interrupted start” wymaga, żeby po SIGTERM w trakcie startu Xvfb nie powstał drugi Xvfb.

---

## 13. Moduły zależne (port 1:1)

### 13.1 `seed.js` (pełna specyfikacja seedów)

**Nazwy seedów:** `SEEDS = ["empty","control","duplicates","timeline","startup-roots","broken","tags"]`, plus generator `large:<n>`, czyli `^large:([1-9][0-9]{0,5})$` z n ≤ 100 000 (`The large seed holds at most 100000 files`).

- `validateSeed` (:392-398): błąd `Unknown seed "<x>"; expected one of … or large:<n>`.
- `seedMedia(root, seed, {template})` (:404-428):
  1. katalog musi być pusty (`Refusing to seed a directory that is not empty: …`);
  2. `empty` nic nie robi;
  3. `large`, `startup-roots`, `timeline` mają własne generatory;
  4. pozostałe: `copyPngFixtures(root,"control",4)` → `createPlayableFixtures(root,"control-playable",{template})` → `pinControlSeedOrder` → dla `duplicates` dodatkowo `addControlDuplicate`, dla `broken` `addBrokenFiles`. `tags` to sam control.
  5. Zwraca posortowany `readdir`.

**Control:**
- `CONTROL_SEED_ORDER = [control-playable.gif, control-1..4.png, control-playable-1.mp4, control-playable-2.mp4]`.
- `mtime = atime = 1_577_881_800 − rank*60` (`controlSeedModifiedSeconds`).
- `pinControlSeedOrder` wymaga, żeby katalog zawierał dokładnie te 7 nazw.

**Duplicates:** kopia `control-1.png` do `copy/control-1.png`, czas `1_577_881_800 − 7*60`. Zwraca `copy/control-1.png`.

**Broken:**
- `broken-image.png` = sygnatura PNG (8 bajtów) i `"this is not a picture "×8` (latin1);
- `broken-later.mp4` z `ffmpeg -hide_banner -loglevel error -f lavfi -i testsrc2=size=64x48:rate=8 -t 1 -c:v mpeg4 -q:v 8 -an -y <f>`;
- czasy: PNG = `DUP − 60`, MP4 = `PNG − 60`.

**Timeline** (`timelineSeedFiles`, :166-191):
- lata `[2023,2022,2021]`, miesiące od 12 do 1;
- pomijane miesiące: `2023-08, 2023-03, 2022-10, 2022-05, 2021-12, 2021-07`;
- liczba plików w kolejnym niepustym miesiącu: `[2,3,4,5,6,3][monthIndex % 6]`;
- nazwa `timeline-YYYY-MM-<rank+1>.png`;
- `seconds = Date.UTC(y, m-1, 20-rank, 12)/1000`;
- kolor z HSL: `hue = (mi*137) % 360`, `s = 0.6`, `l = 0.3 + rank*0.08`; dalej chroma, sektory i `round((part+floor)*255)` (:145-161);
- plus 5 plików `timeline-undated-<k>.png`, kolor `[128,128,128]`, `seconds = −31*86400 + 12*3600 − k*86400` (czasy przed epoką);
- wszystkie PNG 64×64;
- `TIMELINE_GROUP_KEY = "trip"`, `TIMELINE_GROUP_TILES = [1,2]`.

**`plainPng(size, rgb)`** (:227-254), deterministyczny:
- size 1..128, kanały całkowite 0..255;
- wiersze: bajt filtra 0 i RGB;
- zlib: nagłówek `78 01`, jeden blok stored (`01`, LEN LE16, NLEN LE16), dane, Adler-32 BE;
- chunki IHDR (`w,h BE32`, `8,2,0,0,0`), IDAT, IEND, z CRC-32 liczonym po typie i danych.

**Startup-roots:** `root-a` (3 PNG `root-a-1..3.png`) i `root-b` (2 PNG), przez `copyPngFixtures`.

**Large:** `part-NN/large-NNNNNN.png` (`floor(i/5000)` dopełnione do 2 cyfr, `i+1` dopełnione do 6), `plainPng(8, [i&255, (i>>8)&255, (i>>16)&255])`, `seconds = 1_577_881_800 − i`, zapis partiami po 64.

**`replaceControlSeedWithTimeline`** (:270-278): tylko gdy katalog zawiera dokładnie control seed.

### 13.2 `fixtures.js`

- `copyPngFixtures(root, prefix, count)`: źródła to `*.png` z `packaging/linux/icons` (bez rozróżniania wielkości liter). `fs.readdir` w Node zwraca nazwy posortowane bajtowo (libuv scandir), czyli `128x128, 16x16, 256x256, 32x32, 512x512, 64x64`; Rust musi je posortować. Cel `${prefix}-${i+1}.png` dostaje `sources[i % n]`. Brak źródeł: `Cannot seed media: no PNG source files found.`
- `encodePlayableFixtures` (:50-89):
  - GIF: `ffmpeg -hide_banner -loglevel error -f lavfi -i testsrc=size=96x64:rate=8 -t 1 -y <prefix>.gif`;
  - dwa MP4: `… -i testsrc2=size=160x90:rate=24 -t 8 -c:v mpeg4 -q:v 5 -an [-movflags +faststart tylko dla drugiego] -y <prefix>-{1,2}.mp4`.
- `createPlayableFixtures(root, prefix, {template})`:
  - z szablonem: kodowanie raz na proces i katalog (mapa obietnic, błąd zdejmuje wpis);
  - pliki kopiowane z `COPYFILE_EXCL` jako `playable.gif`, `playable-1.mp4`, `playable-2.mp4`;
  - zawsze kopie, nigdy linki.

### 13.3 `scenarios.js`

- Scenariusz: `{id, theme ∈ {dark,light}, seed, gpui?: [[cmd, ...args]]}`.
- `validateScenario` (:46-68):
  - nieznane pola: `Unknown scenario fields: …`;
  - id musi być równe nazwie pliku: `Scenario X must live in scenarios/X.js, not Y.js`;
  - zły motyw lub seed odrzucany;
  - `gpui` musi być tablicą kroków.
- `validateGpuiStep`: tablica stringów, komenda z `INPUT_COMMANDS ∪ {wait}`, potem `validateRequest`.
- `validateScenarioId`: `^[a-z0-9]+(-[a-z0-9]+)*$`, ≤ 64 znaków.
- `loadCatalog`: pliki `*.js` posortowane po id.
- `requireScenario`: `kit` spoza katalogu daje `KIT_BOARD {kit,dark,empty,[]}`. Nieznany: `Unknown scenario ${id}; known: ${ids.join(", ") || "none"}`.
- Kroki osi czasu (`timeline-steps.js`):
  - `TIMELINE_RAIL {left:1406,width:10,top:4,height:892}`;
  - punkt hover `["1411","363"]`, miesiąc `August 2022`, pierwszy miesiąc `December 2023`;
  - park `["247","460"]` poprzedzony `move 130 460`;
  - 14 naciśnięć `Tab`;
  - zestawy `REST`, `HOVER`, `FOCUS` (:37-66).

### 13.4 `session-files.js`

- `readManifest(evidenceDir)` czyta `session.json`.
- `sessionRoots(manifest, {tmpdir})` (:34-61):
  - status różny od `stopped`;
  - scratch absolutny, `dirname === realpath(tmpdir)`, prefiks, nie symlink, `owner === manifest.id`;
  - `media` i `appData` z manifestu muszą się zgadzać z wyliczonymi;
  - błędy mają prefiks `Refusing a session file:`.
- `mediaPath(manifest, rel)` (:83-95):
  - rel niepusty, bez `\0`, nieabsolutny;
  - `resolve(media, rel)` leży wewnątrz scratch (`relative != "" && !startsWith("..") && !isAbsolute`), także po `realLocation` (realpath najbliższego istniejącego przodka plus reszta);
  - nie wskazuje na `owner`, `control.sock` ani `Xauthority` bezpośrednio w scratch;
  - `../stash/x` jest dozwolone.
- `copyMedia` (wymaga zwykłego pliku, `mkdir -p`, `COPYFILE_EXCL`, chyba że `overwrite`).
- `corruptMedia`: `truncate` mniejsze od rozmiaru albo nadpisanie `length` bajtów wartością `fill` od `offset`; `count = min(length, size-offset) ≥ 1`.
- `touchMedia` ustawia atime i mtime w sekundach.
- `seedSessionMedia` przyjmuje tylko `large:<n>` do pustego `media`.
- `thumbnailFileCount` liczy `*.jpg` bez `*.tmp.jpg` w `<appData>/thumbs`; brak katalogu daje 0.
- `processAlive(pid)`: `kill(pid, 0)`, przy czym EPERM liczy się jako żywy.
- `readDb`: odmowa, gdy `appPid` jest liczbą całkowitą i proces żyje; `media.db` musi być zwykłym plikiem; DB otwierana read-only (`node:sqlite`).
- `queryDb(manifest, sql, params)` zwraca wiersze jako obiekty i zamyka DB.

### 13.5 `display.js`

`assertPrivateDisplay` (sekcja 11, pkt 11) oraz `captureDisplay(file, {crop})`, czyli `import -display $DISPLAY -window root [-crop c] file` po dowodzie. Driver go nie używa; używają go specs.

### 13.6 `controller.js` i `controller-support.js`

Sekcja 1. `settlesWithin(promise, ms)` zwraca `true`/`false`, nie zostawia timera i przepuszcza odrzucenie obietnicy. `parseControllerLine`:
- `^READY (\{.*\})\s*$` z JSON, którego `id` pasuje do 32 hex; zły JSON lub id daje `null`;
- `^BUILD ([a-f0-9]{32});` daje `{type:"build", id}`.

### 13.7 `gpui-build-e2e.mjs`

- `parseBuildArguments`: bez argumentów albo samo `--release`, inaczej `Usage: gpui-build-e2e.mjs [--release]`.
- `buildGpuiE2eApp`:
  1. walidacja konfiguracji;
  2. `rm -f` binarki;
  3. `cargo build …` ze stdio `inherit`; status ≠ 0 daje `GPUI E2E build failed`;
  4. brak binarki: `GPUI E2E build did not create the isolated binary: …`;
  5. `--identifier` z exit 0 i trim równym E2E, inaczej binarka jest usuwana, a błąd brzmi `GPUI E2E build produced a binary for "<x>" instead of …`.

---

## 14. Proponowany crate `xtask`

`src-gpui/crates/xtask/` jako członek `[workspace] members`. Alias w `<root>/.cargo/config.toml`:
```toml
[alias]
xtask = "run --manifest-path src-gpui/Cargo.toml --locked -q -p xtask --"
```
(`cargo run` na Uniksie robi `exec_replace`, więc sygnały i kody wyjścia przechodzą bez zmian; warto to potwierdzić testem.)

**Proponowany układ modułów:**

| moduł | odpowiednik JS |
|---|---|
| `main.rs` | dispatch: `gpui-control`, `gpui-build-e2e` (później: reszta skryptów) |
| `paths.rs` | `projectRoot` z `env!("CARGO_MANIFEST_DIR")/../../..` po canonicalize, z override `TAGROVE_XTASK_ROOT` tylko na potrzeby testów procesowych (JS też akceptował każdą kopię checkoutu, a strażniki działają względem roota). `EVIDENCE_ROOT`, `LOCK` |
| `build_e2e.rs` | `gpui-build-e2e.mjs` |
| `control/args.rs` | `COMMAND_ARITIES`, `validate_request`, `parse_start_arguments`, `parse_wait`, `parse_dialog`, `dialog_answer`, `parse_launch_timeout`, `restart_timeout`, `validate_session_id`, `validate_scenario_id` |
| `control/input.rs` | `Action`, `parse_input`, `xdotool_arguments`, `drag_path`, `release_arguments`, `input_budget`, targety, `window_*_arguments`, `parse_window_id`, `parse_xdotool_version`, `pointer_rest_arguments` |
| `control/identity.rs` | `validate_gpui_identity`, `assert_baked_identifier`, `parse_window_properties`, `assert_window_identity`. Stałe E2E jako literały oraz test równości z `identity.rs` adaptera (`#[path = "../../media_tagger_gpui/src/identity.rs"] mod app_identity;`, jak robi `build.rs`) |
| `control/env.rs` | `session_environment`, `display_environment` (`BTreeMap<OsString,OsString>`, `Command::env_clear().envs(...)`) |
| `control/scratch.rs` | `assert_scratch_path`, `assert_owned_scratch`, `remove_owned_scratch`, `profile_directory`, `reset_scenario_state` |
| `control/lock.rs` | `acquire_lock` (`OpenOptions::create_new`), `release_lock` |
| `control/display.rs` | `assert_private_display(env, proc_root, uid)`, `choose_display_number` |
| `control/xtool.rs` | `XTool { manifest, path, prove: fn, execute: Box<dyn Fn> }` (wstrzykiwalne, jak w JS) |
| `control/procs.rs` | `live_group_members(proc_root?)`, `stop_owned_group`, `OwnedChildren` (`Mutex{stopping, Vec<Arc<Mutex<Child>>>}`), `owned_spawn` (`CommandExt::process_group(0)`), `run_tool_with_timeout` |
| `control/probe.rs` | `LineSplitter`, `parse_probe_line`, `ProbeChannel` (pending: `Mutex<HashMap<u64, SyncSender<Result<Value,String>>>>`, hello jako slot z `created_at`, `request(kind, timeout)` przez `recv_timeout`, `close(reason)`), wstrzykiwalny zegar w testach |
| `control/settle.rs` | `SettleTracker`, `parse_image_info`, `launch_times` |
| `control/wait.rs` | `fact_at`, `fact_equals`, `wait_for_fact(probe, spec, clock)` |
| `control/queue.rs` | szeregowa kolejka: wątek roboczy i mpsc; `stop` poza kolejką, flagi stopping i abandoned |
| `control/manifest.rs` | `serde` struct `Manifest` (pola opcjonalne, `appPid: Option<Option<u32>>`, żeby zapisać `null`), `record()` do `actions.jsonl` |
| `control/client.rs` | strona klienta (`UnixStream`) |
| `control/daemon.rs` | `start`, `launch`, `handle`, `doctor`, `cleanup`, sygnały, monitor, serwer |
| `control/controller.rs` | strona launchera (dla przyszłego portu `gpui-e2e`): spawn self `gpui-control start --supervised` ze stdin pipe zamiast IPC |
| `seed.rs`, `fixtures.rs`, `scenarios.rs`, `session_files.rs` | sekcja 13 |

**Zależności** (wszystkie już są w `src-gpui/Cargo.lock`):
- `serde` (derive) i `serde_json`; włączyć `preserve_order`, `indexmap` jest już zależnością `serde_json` w locku;
- `libc` (kill, getuid, sygnały);
- `tempfile` (mkdtemp z prefiksem; `Builder::prefix(..).tempdir_in(realpath(temp_dir())).keep()`, tryb 0700);
- `signal-hook-registry` 1.4.6, opcjonalnie: handler pisze do self-pipe;
- `wait-timeout` 0.2.1, opcjonalnie (albo pętla `try_wait`);
- `rusqlite` (workspace, `OpenFlags::SQLITE_OPEN_READ_ONLY`) dla `session_files::read_db`;
- dev: `flate2` lub `miniz_oxide` i `crc32fast` (test PNG); `media_tagger_client` (sprawdzenie krzyżowe katalogu i seedów zamiast parsowania tekstu).
- Nie używać tokio (nie ma go w locku): wątki std, `std::io::pipe` (stabilne od 1.87), `UnixListener`/`UnixStream`.
- Losowe id: 16 bajtów z `/dev/urandom` (std) albo `getrandom`.

**Format scenariuszy:**
- `scenarios/<id>.js` zamienić na `scenarios/<id>.json` (`{id, theme, seed, gpui?}`).
- Kroki osi czasu: albo rozwinięte w JSON plus test w xtask, że są równe stałym z `timeline_steps.rs`, albo pole referencji (np. `"gpuiSteps":"timeline-hover"`) rozwijane w Ruście. Prościej i bliżej JS: stałe w Ruście i test równości.
- `scenarios.json` (opisy) zostaje bez zmian.
- Testy `scenario.rs` klienta (sekcja 0) przepisać: `.js` na `.json` i parsowanie `serde_json`. Asercje o tekście `seed.js` przenieść do testów xtask, które porównują `xtask::seed` z `media_tagger_client::scenario` przez dev-dependency.

---

## 15. Testy JS → testy Rusta (grupy)

**A. Gramatyka komend i argumentów** (`gpui-control-support.test.js:56-176`, `gpui-input.test.js:50-196, 503-600, 694-752`) → unit testy `args.rs` i `input.rs`. Sprawdzają:
- tylko udokumentowane komendy i arności;
- id scenariusza;
- `start`: bez argumentów albo z opcjami pomiarowymi (każda raz);
- `--launch-timeout` w 20 000..120 000 i dziedziczenie przez `restart`;
- `launchTimes` z kolejnością znaczników;
- piksele 0..1439 × 0..899 i odrzucenia (`1e2`, spacje, ujemne);
- `click` z opcjami w dowolnej kolejności, każda raz; `dblclick`, `modclick`; formy `press`, `release`, `drag`, `wheel` (bez 0, ±50), `keys` (1..6, aliasy, keysym), `type` (ASCII, ≤ 256);
- `@name`: allowlista, `@` w `drag` (jeden lub dwa cele), arność pikselowa, środek celu obcięty do okna;
- `wait idle` i `wait fact` (JSON albo tekst, limity, odrzucenie ścieżek z `__proto__`);
- `factAt` nie czyta z prototypu.

**B. Linie xdotool** (`gpui-input.test.js:197-325`) → złote testy `xdotool_arguments`:
- `drag`: 6 px na start, 9 punktów, `sleep 0.150`, 10× `mousemove`;
- `release_arguments`, `input_budget` (np. 10 000 i 13 270);
- `window_search_arguments` (escape regexu), `parse_window_id`, `parse_xdotool_version`.

**C. Display wejścia** (`gpui-input.test.js:325-353`, `guards.test.js:230-281`) → unit `assert_input_display` oraz test procesu klienta:
- odmowa przed połączeniem dla `DISPLAY` lub `WAYLAND_DISPLAY` wywołującego, braku displayu, `:0`, `:1`, `host:97`;
- `probe` bez dowodu dociera do socketu (ENOENT);
- `click` z `DISPLAY=:0` dociera do socketu.

**D. Kanał probe** (`gpui-input.test.js:354-693`) → unit `ProbeChannel` z wstrzykiwalnym zegarem:
- prefiks i jeden obiekt JSON;
- splitter niezależny od chunków (`\r`, `end`);
- hello: wersja, identyfikator, timeout 30 s, wyczyszczenie timera;
- numeracja i dokładne bajty żądań, odpowiedzi w dowolnej kolejności;
- dialog z paths/cancel i nic więcej; locate bez `@`;
- odmowa aplikacji i nieznane żądanie;
- timeout z marginesem;
- wyjście aplikacji odrzuca wszystko i każde kolejne żądanie;
- błąd zapisu od razu;
- `requireIdle`;
- `waitForFact` na sztucznym zegarze.

**E. Tożsamość i build** (`gpui-control-support.test.js:177-293`, `scripts/gpui-build-e2e.test.mjs:66-160`, `guards.test.js:297-334`):
- unit `validate_gpui_identity` (wszystkie listy odrzuceń, release vs debug, `"yes"` traktowane jak debug);
- `assert_baked_identifier`;
- build: argumenty, profil bez E2E odrzucony przed cargo, binarka o złym identyfikatorze usunięta, błąd lub pusty build bez starej binarki (fałszywe `cargo` na `PATH` w testach procesu);
- test procesu `start` na temp-root (`TAGROVE_XTASK_ROOT`), w którym `profile.rs` lub `identity.rs` nie zawiera identyfikatora lub tytułu E2E: odmowa przed lockiem i buildem.

**F. Środowiska** (`gpui-control-support.test.js:295-375`): dokładny `session_environment` (HOME i PATH zostają, Wayland usunięty, frame log tylko jawnie i absolutny) i dokładny `display_environment` (4 zmienne, PATH domyślnie `/usr/bin:/bin`).

**G. Scratch i profil** (`gpui-control-support.test.js:377-446`): usuwa tylko własny, oznaczony scratch (obcy owner, inny prefiks, nieoznaczony, zagnieżdżony, symlink zostają); reset rusza tylko profil i media; złe identyfikatory odrzucone.

**H. xprop i okno** (`:448-492`): parser (wczesne okno bez klasy), odrzucenia tytułu, klasy i pida.

**I. Lock** (`:494-523`, `guards.test.js:133-143`): wyłączność, usuwa tylko właściciel, brak pliku daje `false`; test procesu „druga sesja odrzucona, lock nietknięty, nic nie zbudowane”.

**J. Settle i capture** (`:525-565`): tracker statyczny i animowany, `parse_image_info`.

**K. Dialog** (`:567-592`): `parse_dialog` i `dialog_answer`.

**L. Start launchu** (`gpui-launch.test.js`) → unit z fałszywym `proc_root` i nagrywającym `execute`:
- `POINTER_HOME` to `mousemove 720 450` bez `--window`;
- kolejność: dowód, xdotool, dowód, import, spawn;
- env z manifestu, nie z procesu;
- zły display lub scratch, albo brak Xvfb: zero zdarzeń;
- nieudany move nic nie uruchamia;
- XTool bez dowodu się nie buduje.
- Test źródła JS („launch przez beginLaunch”) zastąpić strukturą: `launch()` może zrobić pierwsze dotknięcie displayu tylko przez `begin_launch` (np. jedyne API spawnu aplikacji wymaga tokenu zwróconego przez `begin_launch`).

**M. Sesja i procesy** (`session-support.test.js`):
- id nie jest ścieżką;
- `stop_owned_group` zabija całe drzewo, jest powtarzalny i nie rusza obcego procesu (dzieci: `sleep` w `sh -c`);
- kolejka: `stop` poza kolejką przy zawieszonej komendzie, pominięcie kolejnych, `CLIENT_GONE`, błąd nie blokuje kolejki. Test „console polls coalesce” można usunąć razem z `poll`;
- limit socketu (bajty UTF-8, `ż`);
- `choose_display_number`.

**N. Guard procesu „przerwany start”** (`guards.test.js:145-193`): xtask na temp-root z fałszywymi narzędziami (`xauth`, `xprop`, `xdotool`, `import`, `magick`, `ffmpeg` dają exit 0; `cargo` tworzy binarkę wypisującą identyfikator; `Xvfb` dopisuje pid i robi `exec sleep 30`). Po SIGTERM w czasie oczekiwania na Xvfb:
- kod 143;
- brak drugiego Xvfb, Xvfb nie żyje;
- scratch usunięty, lock usunięty;
- `status:"stopped"`.

**O. Klient i nieznane** (`guards.test.js:283-295, 336-351`): nieznany scenariusz przed sesją; złe id (`Expected a session ID`); zła komenda (`Invalid control command`); `stop` nieznanej sesji (ENOENT); `help` daje 0.

**P. Seedy** (`seed.test.js`, 19 testów) → unit `seed.rs`:
- nazwy;
- empty, control (ffmpeg), duplicates i jego odmowy;
- reguła i przypinanie kolejności;
- odmowa niepustego katalogu i nieznanego seeda;
- timeline: liczności 120 = 115 + 5 w 30 miesiącach, sekundy, undated, grupa na granicy miesiąca, punkt hover;
- `plain_png`: bajty, CRC przez `crc32fast`, inflate przez `flate2`, odrzucenia;
- determinizm dwóch zapisów;
- replace tylko na control;
- startup-roots, broken, large.

**Q. Fixtures** (`fixtures.test.js`): 7 plików z poprawnymi magic bytes, ffprobe widzi strumień wideo bez audio; szablon kodowany raz (ten sam inode i mtime), kopie niezależne.

**R. Scenariusze** (`scenarios.test.js`, 8 testów):
- katalog posortowany;
- zgodność z `scenarios.json` i z `SCENARIOS` klienta (przez dev-dependency, bez regexu);
- `require_scenario` i `kit`;
- walidacja całości, nieznane pola (np. dawne `tauri`), id równe nazwie pliku;
- kroki: tylko input i `wait`;
- sześć scenariuszy osi czasu i ich wspólne kroki.

**S. Pliki sesji** (`session-files.test.js`, 8 testów):
- `media_path` także przez symlinki, z chronionymi plikami;
- obcy manifest odrzucony;
- `copy`, `corrupt`, `touch` tylko w scratch;
- `read_db` read-only i tylko przy martwym `appPid`;
- `process_alive`, `read_manifest`;
- large seed tylko do pustego media;
- liczenie miniatur.

**T. Display guard** (`display.test.js`, 2 testy): fałszywy `proc_root` (cmdline i environ rozdzielone `\0`), odrzucenia, uid innego użytkownika.

**U. Controller** (`controller-support.test.js`): `parse_controller_line`; `settles_within` jako `recv_timeout` (test o nieblokującym timerze jest specyficzny dla JS i w Ruście staje się trywialny).

Testy runnera `gpui-e2e-support.test.js` (18) i `measure-support.test.js` (9) są poza tym zakresem.

---

## 16. Zależności zewnętrzne i odpowiedniki

| Dziś | Rust |
|---|---|
| `node:child_process` spawn/execFile, `detached` | `std::process::Command`, `CommandExt::process_group(0)`, `Stdio::from(File)`, `std::io::pipe`; timeout przez `wait-timeout` albo `try_wait` |
| `process.kill(-pid)`, `kill(pid,0)` | `libc::kill` |
| `process.on(SIGINT…)`, IPC `disconnect` | `signal-hook-registry` z self-pipe; zamiast IPC: `--supervised`, czyli wątek czytający stdin, którego EOF wyzwala cleanup i exit 1 |
| `node:net` (Unix socket) | `std::os::unix::net` |
| `node:crypto` randomBytes | `/dev/urandom` albo `getrandom` |
| `fs/promises`, `realpath`, `lstat`, `utimes` (także ujemne) | `std::fs`, `canonicalize`, `symlink_metadata`, `File::set_times` z `SystemTime` sprzed epoki (bez crate'a `filetime`, którego nie ma w locku) |
| `mkdtemp` | `tempfile::Builder` |
| `os.tmpdir()` | `std::env::temp_dir()` (respektuje `TMPDIR`) |
| `readline` | `BufRead::read_until(b'\n')` z `String::from_utf8_lossy` |
| JSON | `serde_json` (`preserve_order`) |
| `node:sqlite` | `rusqlite` (bundled, z workspace) |
| `node:zlib` (testy) | `flate2` lub `miniz_oxide`, `crc32fast` |
| `node:test`/`assert` | `#[test]`, nextest; testy procesowe przez `env!("CARGO_BIN_EXE_xtask")` |
| Bun (`bun run gpui:build:e2e`) | wywołanie własnego podkomendy `gpui-build-e2e` (`current_exe`) jako dziecka we własnej grupie |
| Programy systemowe | zostają: Xvfb, xauth, xprop, xdotool, ImageMagick (`import`, `magick`), ffmpeg (`FFMPEG_PATH`), ffprobe (testy), cargo, `/bin/sh` (atrapy w testach). Na później: `x11rb` 0.13 i `png` z `sha2` (są w locku) mogłyby zastąpić `import` i `magick`, ale to nie jest port 1:1 |

---

## 17. Ryzyka portu

1. **Maska sygnałów i dziedziczenie.** Jeśli sygnały zostaną zablokowane (`sigwait`), dzieci odziedziczą maskę: SIGTERM nie zadziała i zostanie dopiero SIGKILL po 2 s. Lepiej użyć handlera z self-pipe (`signal-hook-registry`), który `exec` resetuje do domyślnego. Wymagane kody 129/130/143.
2. **Atomowość `stopping` i spawnu.** W Ruście trzeba trzymać mutex przez sprawdzenie, spawn i dodanie do listy, inaczej przerwany start może uruchomić drugi Xvfb (test N).
3. **Reaping.** Node sam zbiera dzieci. W Ruście każde `Child` trzeba `wait`/`try_wait` (monitor, `alive`), inaczej zombie (`liveGroupMembers` je pomija, ale proces demona je zbiera).
4. **`displayfd 3`.** std nie mapuje dowolnych fd. Albo `-displayfd 1` ze stdout jako pipe (`std::io::pipe`), albo `pre_exec` z `dup2` (unsafe). `assertPrivateDisplay` sprawdza tylko `argv[0]`, `argv[1]` i `-auth`, więc to bezpieczne.
5. **Liczby w `factEquals`.** JS porównuje `JSON.stringify`, gdzie `1` i `1.0` to ta sama liczba. W `serde_json::Value` `1 != 1.0`. Trzeba normalizować liczby (porównywać jako f64) i nie polegać na kolejności kluczy.
6. **Komunikaty błędów.** Testy, docs (tabela troubleshooting w testing.md:449-456) i skill `verify-mediatagger` cytują teksty: `Refusing input…`, `A GPUI controller may already own this checkout`, `is not reachable (ENOENT)`, `Expected a session ID from start`, `Invalid control command or arguments`, `Unknown scenario …; known: …`. `io::Error` w Ruście nie zawiera „ENOENT”, więc trzeba mapować `ErrorKind` na kody errno. Prefiks `Error: ` z `String(error)` zachować albo zaktualizować regexy.
7. **Wykrywanie zerwanego klienta** (`socket.destroyed`). Przed uruchomieniem zadania z kolejki: `peek` z `MSG_DONTWAIT`, gdzie 0 bajtów oznacza rozłączenie, albo `poll` z `POLLRDHUP`.
8. **Exit po `stop`.** Node kończy się sam; demon w Ruście musi jawnie wyjść z kodem 0 po wysłaniu odpowiedzi, a wątki (monitor, serwer, czytnik stdout aplikacji) muszą się zakończyć albo zostać porzucone przez `exit`.
9. **Korzeń projektu w testach.** JS testował kopię checkoutu z edytowanym skryptem buildu. W Ruście stałe są wkompilowane, więc testy „zmieniony identyfikator” przechodzą na unit testy funkcji z wstrzykniętą tożsamością oraz testy procesu z `TAGROVE_XTASK_ROOT` i edytowanym `profile.rs`/`identity.rs`. Override roota nie może osłabić strażników, bo wszystkie działają względem roota, tak jak w JS.
10. **Cargo.lock i workspace.** Nowy członek dopisuje wpis `xtask` do `src-gpui/Cargo.lock`. To zamierzona zmiana zależności, więc raz bez `--locked`, a potem kontrola, że diff to tylko ten wpis. Do tego `bun run lock:sources`, którego odpowiednik zostaje w Pythonie.
    - `Dockerfile.linux:18-22` i `Dockerfile.native:37-41` kopiują Cargo.toml i stuby dla trzech crate'ów. Bez xtask cargo nie wczyta workspace'u.
    - Sprawdzić `packaging/flatpak/verify-release.py:11-15`, `packaging/linux/notices.py:21-23` i `packaging/tests/test_packaging.py:385-407`.
    - Flatpak vendoruje cały lock: działa, jeśli xtask nie wnosi nowych crate'ów.
11. **`cargo xtask` jako demon.** `cargo run` zwalnia lock katalogu target przed exec, ale trzeba to zweryfikować dla równoległych `cargo xtask <cmd>` i `cargo build` do `target-e2e` wołanego z demona. Narzut każdej komendy klienta (sprawdzenie świeżości) to około 0,1–0,3 s. Launcher Rust powinien wołać binarkę bezpośrednio (`current_exe`), nie przez cargo.
12. **Kolejność `readdir`.** Node sortuje (libuv), std nie. Dotyczy źródeł PNG, katalogu scenariuszy i zwracanych list.
13. **Czasy ujemne.** `fs.utimes` w JS dostaje `Date` dla czasów sprzed epoki (seed.js:260-262). W Ruście `SystemTime::UNIX_EPOCH - Duration` i `File::set_times`.
14. **`Math.round` i `toFixed(3)`:** `(v+0.5).floor()` oraz `format!("{:.3}", ms as f64 / 1000.0)`.
15. **Ostatnie 24 000 znaków logu.** JS tnie po jednostkach UTF-16. W Ruście trzeba ciąć na granicy znaków.
16. **Testy klienta czytające pliki JS** (sekcja 0) i `release_profile.rs:199-213` (lista usuniętych ścieżek; warto dopisać `e2e/gpui/*.js`).
17. **Zasady repo.** CLAUDE.md („Hard rules”, lista strzeżonych plików), `.claude/rules/testing-e2e.md:13-14`, `docs/development/testing.md` (sekcje `gpui:control`, driver, guards), ADR 0053/0063/0064 (jako historia) i nowy ADR (usunięcie Node/Bun, przeniesienie strażników) muszą powstać lub zmienić się w tej samej zmianie. Ścieżki strażników w CLAUDE.md wskazują pliki JS. Nie wolno ich usunąć bez wpisania nowych ścieżek Rusta.
18. **Konsumenci komend** (aktualizacja `bun run gpui:control` na `cargo xtask gpui-control`):
    - `.claude/skills/verify-mediatagger/*`, `.claude/skills/audit/scripts/run_e2e_sweep.py`, `.claude/agents/review-tooling.md` i `review-conventions.md`, `.claude/rules/gpui-port.md`, `.claude/skills/review-changes/SKILL.md`, `.claude/skills/deep-review/references/roles-and-runtime.md`, `.claude/skills/tauri-testing/...`;
    - docs: `system-overview`, `setup-and-build`, `gpui-architecture`, `localization`, `library-query-and-gallery`, `settings-operations`, `audit/*`;
    - komentarze w `probe.rs:49` i `scenario.rs`;
    - `package.json` (`gpui:control`, `test:e2e-tools`).
    - Pliki `.claude/workflows/*.js` zostają.
19. **Etapowanie.** Runner `gpui-e2e.js`, specs i `measure.js` zależą od tych modułów. Dopóki nie są przeportowane, driver w Ruście musi zachować identyczny CLI i JSON (`READY`, wyniki), żeby stary runner JS działał z nowym demonem. Alternatywa to port w jednym kroku z runnerem.

**Proponowana kolejność etapów:**
1. Crate `xtask` z modułami czystymi (A–L, P–U jako testy Rusta).
2. Podkomenda `gpui-build-e2e`.
3. Demon i klient `gpui-control` oraz testy procesowe (I, N, O).
4. Przełączenie `package.json` na `cargo xtask` przy zachowaniu działającego `gpui-e2e.js`.
5. Port runnera i specs.
6. Usunięcie JS i aktualizacja docs, CLAUDE.md, rules, skills i ADR.
