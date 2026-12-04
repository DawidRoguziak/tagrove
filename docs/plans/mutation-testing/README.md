# Mutation testing w bezpiecznej piaskownicy (cargo-mutants)

Status: zrealizowany 2026-12-04 ([ADR 0073](../../adr/0073-mutation-testing-only-inside-a-bubblewrap-sandbox.md); numery 0071 i 0072 zajęły w międzyczasie inne decyzje). Samodzielny plan, nie epik portu GPUI. Odstępstwa od planu przy realizacji:

- Konfiguracja cargo-mutants leży w `src-gpui/.config/mutants.toml` (obok `nextest.toml`) i jest podawana przez `--config`, a nie w `src-gpui/.cargo/`, gdzie generator Flatpaka pisze własny `config.toml`.
- Do piaskownicy widoczny jest tylko `src-gpui/`, nie całe repo. Klient czyta względnymi ścieżkami kilka plików spoza niego (`LICENSE`, `PRIVACY.md`, `package.json`, `publisher.json`, `docs/design/`, `e2e/gpui/`). Lista `REPO_INPUTS` montuje dokładnie je, tylko do odczytu, tam, gdzie szuka ich kopia; test pilnuje, żeby lista była pełna.
- `--jobs` domyślnie 4 (zmierzony szczyt 5,3 GiB przy limicie 16 GiB), `CARGO_BUILD_JOBS=8`. Doszła opcja `--shard k/n`. Strażnik dysku sprawdza co 30 s.
- Profil nextest `mutants` to `fail-fast = true`; `default-filter` nie był potrzebny.
- Etap 4 zrobiony szerzej niż w planie ([ADR 0074](../../adr/0074-mutation-pass-in-the-review-opt-in.md)): `/review-changes --mutants` (opcja) i `/deep-review` (domyślnie, `--no-mutants`). Ocalałe mutanty sprawdza `review-verifier` i trafiają do osobnej sekcji raportu. Skrypt dostał blokadę jednego przebiegu i `summary.json`.

Przed startem przeczytaj `CLAUDE.md` (Hard rules: testy destrukcyjne, lockfile'y, ignorowane katalogi), `docs/development/testing.md` („Test runner”, „Choosing the test level”) i `docs/subsystems/data-safety-and-portability.md`.

## Cel

1. Uruchamiać `cargo-mutants` na kodzie `media_tagger_core` i `media_tagger_client`, najpierw na zmianach gałęzi (`--in-diff`), żeby znaleźć logikę, której zepsucia testy nie wykrywają.
2. **Żaden zmutowany kod nie może usunąć ani zmienić danych użytkownika ani uszkodzić systemu.** To główne wymaganie. Ochrona nie opiera się na dobrych obyczajach testów, tylko na tym, że prawdziwe dane są dla procesu niewidoczne albo tylko do odczytu.
3. Narzędzie jest na żądanie: nie wchodzi do `quality`, `test:all` ani CI. `/review-changes` zostaje read-only.

## Model zagrożeń

Mutant to celowo zepsuty kod, np. odwrócony warunek, `return true` w strażniku ścieżki albo pusta/domyślna wartość zamiast ścieżki. Potem uruchamiają się nasze testy. Dzisiejsze testy są bezpieczne, bo destrukcyjne operacje działają na `tempfile`. Zmutowany kod może jednak zrobić coś, czego test nie przewidział:

| # | Zagrożenie | Przykład w kodzie |
| --- | --- | --- |
| Z1 | Usunięcie pliku poza katalogiem testu | `backup_service.rs`: `remove_dir_all` w sprzątaniu tymczasowych plików i w `remove_path_if_exists`; `thumb_service.rs`: strażnik „tylko wewnątrz katalogu miniatur” (`delete_thumbnail_files_does_not_remove_file_outside_thumbnail_root`); `asset_mutation_service.rs`: staging i usuwanie źródeł. Mutant strażnika zamienia „odmów” na „usuń”. |
| Z2 | Twarde ścieżki absolutne w testach | `thumbs.rs` (`Path::new("/tmp")` jako katalog miniatur), `db.rs` (zasoby `/tmp/a.png`…), `backup_service.rs` (`/tmp/mapped-media`), `probe.rs` (`/tmp/scratch`). Dziś to czyste dane, ale po mutacji kod może zacząć na nich operować w prawdziwym `/tmp`. |
| Z3 | Prawdziwy profil aplikacji | Rozwiązywanie `${XDG_DATA_HOME:-$HOME/.local/share}/<identyfikator>`. Mutant, który zgubi `XDG_DATA_HOME` podany przez test, trafiłby w prawdziwy `~/.local/share`. |
| Z4 | Zasoby systemu | Mutant w pętli lub alokacji: nieskończona pętla, zjedzenie RAM (OOM killer zabija aplikacje pulpitu), zapełnienie dysku, fork-bomba z `Command::new` (ffmpeg, `sh`). |
| Z5 | Sesja pulpitu i sieć | Dostęp do D-Bus, X11/Wayland, kosza, sieci. Core i client nie mają tego robić, ale mutant nie zna zasad. |
| Z6 | Repo i narzędzia | Tryb `--in-place` mutuje drzewo robocze; nieudane przerwanie zostawia zepsuty kod w repo. Instalacja z crates.io uruchamia build-skrypty zależności na hoście. |

Użytkownik nie jest rootem, więc pliki systemowe (`/usr`, `/etc`) są chronione już dziś. Realnie zagrożony jest `$HOME` (dane, biblioteka, profile) oraz zasoby maszyny.

## Decyzje (propozycja; do potwierdzenia)

| # | Pytanie | Propozycja | Uzasadnienie |
| --- | --- | --- | --- |
| D1 | Izolacja | Każde uruchomienie `cargo-mutants` (i jego instalacja) wyłącznie w **bubblewrap** (`/usr/bin/bwrap` 0.13.1). Skrypt odmawia startu bez piaskownicy; nie ma flagi, która ją wyłącza. | bwrap działa bez roota (przestrzenie nazw użytkownika) i jest już w systemie. Docker odrzucony: wymaga demona z prawami roota (grupa `docker` = root) i obrazu z Rustem 1.98 i ffmpeg do utrzymania. firejail nie ma. |
| D2 | Co widzi piaskownica | `/usr` (i dowiązania `/bin`, `/lib`, `/lib64`), `/etc`: tylko odczyt. `~/.rustup` i `~/.cargo`: tylko odczyt. Źródła projektu: tylko odczyt pod `/work/src`. **Reszta `/home` nie istnieje.** `/proc` i `/dev` własne. Zapisywalne są tylko: `/work/out` (= `src-gpui/target-mutants/` na dysku), `/tmp` (prywatny tmpfs z limitem 4 GB) i `/work/home` (tmpfs). | Z1–Z3: zmutowany kod nie może dotknąć niczego, czego nie widzi. Prawdziwy `~/.local/share/com.example.mediatagger*` jest poza zasięgiem, a `/tmp` z Z2 jest prywatny i znika po przebiegu. |
| D3 | Środowisko | `--clearenv`; ustawione tylko: `PATH`, `HOME=/work/home`, `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_RUNTIME_DIR` (wszystkie w `/work/home`), `TMPDIR=/work/out/tmp`, `CARGO_HOME`, `RUSTUP_HOME`, `RUSTUP_TOOLCHAIN` (z `rust-toolchain.toml`), `CARGO_NET_OFFLINE=true`, `NEXTEST_PROFILE=mutants`. Brak `DISPLAY`, `WAYLAND_DISPLAY`, `DBUS_SESSION_BUS_ADDRESS`, `SSH_AUTH_SOCK`. | Z3, Z5. Nawet gdyby mutant czytał `HOME`, wskazuje on na pusty tmpfs. |
| D4 | Przestrzenie nazw | `--unshare-all` (w tym sieć, PID, IPC), `--die-with-parent`, `--new-session`. Sieć tylko przy instalacji (D7). | Z5: brak sieci i brak dostępu do procesów hosta; zabicie skryptu zabija całe drzewo. `--new-session` blokuje wstrzykiwanie znaków do terminala (TIOCSTI). |
| D5 | Limity zasobów | Całość w `systemd-run --user --scope`: `MemoryMax=16G`, `MemorySwapMax=0`, `TasksMax=4096`, `CPUWeight=20`, `IOWeight=20`. Do tego `cargo-mutants -j 2` (start), timeouty `cargo-mutants` (`--timeout-multiplier`, `--build-timeout`) oraz istniejące `slow-timeout` nextest (zabicie po 2 min). Strażnik dysku w skrypcie: przerwanie, gdy wolne miejsce na partycji spadnie poniżej 50 GB albo `target-mutants/` przekroczy 80 GB. | Z4: OOM zabija tylko przebieg, nie pulpit (tmpfs `/tmp` wlicza się do pamięci cgroupy). Maszyna: 16 rdzeni, 30 GB RAM, ~784 GB wolnego. Liczby do skalibrowania w etapie 2. |
| D6 | Zakres | Tylko `-p media_tagger_core` i `-p media_tagger_client`, tylko `src/` (bez `tests/`, `test_support.rs`, `tests/measure`, bez `--features measure`). `media_tagger_gpui` poza zakresem (testy okna, proces binarki, renderer, `profile.rs`/`identity.rs`). Skrypt odrzuca `--in-place` i `-p media_tagger_gpui`. | Najlepszy stosunek sygnału do kosztu, a zarazem brak testów startujących binarkę z profilem. Strażników ścieżek **nie wykluczamy**: to najważniejszy kod do zmutowania, a piaskownica sprawia, że jest to bezpieczne. |
| D7 | Instalacja | `bun run mutants:install`: `cargo install --locked cargo-mutants --version 27.1.0 --root /work/out/tools` w tej samej piaskownicy, z siecią, z własnym, pustym `CARGO_HOME` w `/work/out`. Binarka trafia do `src-gpui/target-mutants/tools/bin`, nie do `~/.cargo/bin`. | Z6: build-skrypty zależności z crates.io nie widzą `$HOME`. Wersja przypięta, `--locked` przypina też zależności. Nic poza katalogiem projektu się nie zmienia. |
| D8 | Diff | Skrypt liczy `git diff $(git merge-base main HEAD)` (plus zmiany niezacommitowane) **poza** piaskownicą, zapisuje go w `/work/out/diff.patch` i podaje `--in-diff`. | Wewnątrz piaskownicy repo jest tylko do odczytu i bez gita. |
| D9 | Konfiguracja | `src-gpui/.config/mutants.toml` (przez `--config`): `test_tool = "nextest"`, `additional_cargo_args = ["--locked"]`, `exclude_globs` z D6, timeouty. `src-gpui/.config/nextest.toml`: profil `mutants` (dziedziczy domyślne nadpisania, ewentualnie `default-filter` bez najdłuższych testów ffmpeg, jeśli etap 2 pokaże, że dominują czas). | Konfiguracja w repo, przegląd w diffie. Dokładne nazwy kluczy sprawdzić w dokumentacji wersji 27.1.0 przed zapisaniem (etap 2). |
| D10 | Wyniki | `src-gpui/target-mutants/` dopisany do `.gitignore`. Wyniki (`mutants.out/`) zostają tam i nie są commitowane. Skrypt wypisuje podsumowanie: liczbę przeżytych mutantów i listę `missed.txt`. | Repo jest publiczne. Wyniki mogą zawierać ścieżki lokalne. |
| D11 | ADR | Nowy **ADR 0073**: mutation testing przez `cargo-mutants` tylko w piaskownicy bwrap (D1–D5), zakres core+client, narzędzie na żądanie poza `quality` i CI. Odrzucone: Stryker (brak Rusta), Docker (D1), `--in-place`. | Dotyczy bezpieczeństwa danych i dodaje narzędzie deweloperskie. |

## Zakres zmian

- `scripts/mutants.mjs`: komendy `install`, `sandbox-check`, `run [--crate core|client] [--file <glob>] [--all]` (domyślnie `--in-diff`). Budowa argumentów bwrap i systemd-run w jednej czystej funkcji. Preflight: bwrap i systemd-run są, nie ma `--in-place` ani crate'u gpui, wolne miejsce. Strażnik dysku w czasie przebiegu. Przed każdym `run` automatycznie wykonuje się `sandbox-check`; jego porażka przerywa przebieg.
- `scripts/mutants.test.mjs` (`node --test`, dopisany do `test:gpui-tools`): argv nie zawiera `--bind` dla `$HOME` ani repo, zawiera `--unshare-all`, `--clearenv`, `--die-with-parent`, `--new-session`, limity z D5; skrypt odrzuca `--in-place` i `media_tagger_gpui`.
- **`sandbox-check`** uruchamia w identycznej piaskownicy sondę (sh), która musi dostać **odmowę** przy: zapisie do repo (`/work/src`), zapisie do `/usr` i `/etc`, dostępie do prawdziwego `$HOME` (ścieżka podana z zewnątrz), połączeniu sieciowym, gnieździe D-Bus i X11; i **powodzenie** przy zapisie w `/work/out`, `/tmp` i `$HOME` piaskownicy. Każde odstępstwo to błąd z nazwą sprawdzenia.
- `package.json`: `mutants`, `mutants:install`, `mutants:sandbox-check` (bez zmiany `bun.lock`).
- `src-gpui/.config/mutants.toml`, profil `mutants` w `src-gpui/.config/nextest.toml`, `.gitignore`.
- Dokumentacja: `docs/development/testing.md`, nowa sekcja „Mutation testing” (jak uruchomić, co znaczy przeżyty mutant, gwarancje piaskownicy, czego nie wolno: uruchamiać `cargo-mutants` bezpośrednio). `CLAUDE.md` (Commands; Hard rules: „cargo-mutants tylko przez `bun run mutants`”), `docs/adr/0073-…` i indeks w `docs/adr/README.md`.

## Etapy

Każdy zweryfikowany etap to osobny commit.

1. **Piaskownica bez cargo-mutants.** `scripts/mutants.mjs` (`sandbox-check`), testy skryptu, `.gitignore`. Weryfikacja: `node --test scripts/mutants.test.mjs`; `bun run mutants:sandbox-check` przechodzi; celowo zepsuty wariant (np. bind `$HOME` rw w gałęzi testowej argv) zostaje przez sondę odrzucony; po przebiegu `git status` czyste, a `~/.local/share` bez zmian (porównanie listingu przed i po).
2. **Instalacja i pierwszy przebieg.** `mutants:install` (D7), `mutants.toml`, profil nextest. Najpierw `--list` (sama lista mutantów, nic się nie uruchamia), potem przebieg na jednym małym, czystym module (`client/src/search/`, gramatyka), potem na jednym module z operacjami plikowymi (`core/src/services/backup_service.rs`). Pomiar: czas na mutanta, szczyt RAM i dysku. Kalibracja `-j`, limitów i timeoutów z D5. Kontrola po przebiegu jak w etapie 1.
3. **Tryb diff i dokumentacja.** `bun run mutants` z `--in-diff` jako domyślnym, podsumowanie wyników, `testing.md`, `CLAUDE.md`, ADR 0073. Weryfikacja: przebieg na bieżącej gałęzi, `bun run lint`, `bun run format:check`, `bun run test:gpui-tools`, `git diff --check`.
4. **(Opcjonalnie, osobna decyzja)** `/deep-review` może uruchomić `bun run mutants` jako dowód luki w testach dla zmienionych plików core/client. `/review-changes` zostaje bez zmian (read-only).

## Ryzyka resztkowe

- Błąd jądra pozwalający uciec z przestrzeni nazw użytkownika: poza naszą kontrolą. Ryzyko pomijalne przy aktualnym jądrze.
- `~/.cargo` i `~/.rustup` są widoczne tylko do odczytu. Cargo może chcieć zapisać blokadę w `CARGO_HOME` (`.package-cache`). Jeśli tak, w etapie 1 zamieniamy je na nakładkę (`--overlay-src … --tmp-overlay`), a nie na zapis do prawdziwego katalogu.
- Zapełnienie `target-mutants/` jest ograniczone strażnikiem dysku (D5), nie twardą kwotą. Najgorszy przypadek to przerwany przebieg i katalog do usunięcia, bez szkody dla innych danych.
- Przebieg mocno obciąża CPU. `CPUWeight` i `IOWeight` oddają pierwszeństwo pulpitowi, ale nie uruchamiać go równolegle z `gpui:control` ani `test:e2e:gpui`, bo pomiary i timeouty E2E mogłyby się rozjechać.
