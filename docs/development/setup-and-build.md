# Local setup and builds

Implementation entry points: [package scripts](../../package.json), [developer commands](../../src-gpui/xtask/src/tasks.rs) (`cargo xtask`), [Cargo workspace manifest](../../src-gpui/Cargo.toml), [core crate manifest](../../src-gpui/crates/media_tagger_core/Cargo.toml), [release build](../../src-gpui/xtask/src/release.rs), [Linux build](../../Dockerfile.linux), [artifact export](../../scripts/build-linux-docker.sh).

This page describes the setup and build behavior implemented by the current repository. Run the commands from the repository root. Configuration and lockfiles are authoritative; this page does not imply support for platforms or tool versions that the repository does not declare. Tagrove is one native binary, the GPUI interface over the backend core, built from the Cargo workspace `src-gpui/` ([ADR 0060](../adr/0060-one-cargo-workspace-with-the-core-in-src-gpui.md)); the Tauri application and its Solid frontend were removed in epic E22.

## Prerequisites

Linux packages target x86_64. The Docker workflow builds Flatpak against the Freedesktop 25.08 runtime and AppImage on Debian 12. The Arch-native executable remains an explicit build option. The host needs Docker, Bash, GNU file/coreutils/findutils/diffutils, `flock`, Python 3.12 or later, and Gitleaks 8.30.1. Rust and media libraries are installed inside Docker. Install the checksum-pinned scanner with `bash scripts/install-gitleaks.sh /path/to/tools` and add that directory to `PATH`. Package privacy inspection also needs binutils, Flatpak and OSTree.

For local work: the Rust toolchain of `rust-toolchain.toml` (Rust `1.98.0`), the development files GPUI needs (`libxkbcommon` with its X11 part, `libxcb`, Wayland, Fontconfig/FreeType), libmpv (with its development files where the distribution splits them), ffmpeg and ffprobe, and a Vulkan or EGL driver at run time. Bun `1.4.0` and Node `>=22.13.0` (unflagged `node:sqlite`, which the driver's tests import) run the package scripts and the JavaScript tests of the E2E driver; they are not part of the application or its package build. Portable builds verify the Rust checksum in [toolchains.json](../../packaging/linux/toolchains.json). Keep `.nvmrc`, `packageManager`, `rust-toolchain.toml` and the packaging pins aligned when updating a toolchain. Lockfiles change only when dependency resolution changes.

Two developer tools make the Rust tests cheaper; neither is part of the application, its release build or its packages ([testing](testing.md#test-runner), [build cost](testing.md#build-cost), [ADR 0065](../adr/0065-test-build-profile-consolidated-test-binaries-and-nextest.md)):

- **cargo-nextest** runs the tests of `test:rust`, `test:backend`, `test:client`, `test:gpui` and `test:tools` (so also of `quality`), and is needed for them (`cargo test` still works by hand). Arch/CachyOS: `sudo pacman -S cargo-nextest`; elsewhere: `cargo install cargo-nextest --locked`.
- **mold** (optional) links the development builds: `cargo xtask` (`src-gpui/xtask/src/cargo_dev.rs`) runs `mold -run cargo …` for `test:*`, `test:tools` (its xtask tests), `rust:check` and `gpui:dev` when an executable `mold` is on `PATH`, and plain cargo otherwise; `TAGROVE_LINKER=default` turns it off. Arch/CachyOS: `sudo pacman -S mold`; elsewhere the distribution's `mold` package. `build:release`, `gpui:build:e2e`, the Docker builds and the Flatpak never use it, and no Cargo configuration makes them: the repository's one `.cargo/config.toml` holds only the [`cargo xtask`](#cargo-xtask) alias ([ADR 0082](../adr/0082-developer-tooling-in-rust-cargo-xtask.md)).

### Docker packages

```bash
# Both Flatpak and AppImage; a release needs a clean, committed checkout
./scripts/build-linux-docker.sh --commit HEAD
# A single format
./scripts/build-linux-docker.sh --format flatpak
./scripts/build-linux-docker.sh --format appimage
# Arch/CachyOS native executable, for systems with matching libraries
./scripts/build-linux-docker.sh --format native
```

The checkout must be at the requested `--commit`, which defaults to `HEAD`; another commit is refused. What goes into the temporary Docker context depends on the state of the checkout (`packaging/linux/prepare-source.py`):

- **Clean checkout: a release build.** It needs a complete Git history, runs the privacy gate, and creates `application-source.tar.gz` from the Git tree of that commit with `git archive`. Source preparation checks every archive file against Git, rejects symlinks/submodules and generated release inputs, and records the commit in `source-commit.txt`.
- **Uncommitted changes at `HEAD`: a local build of the working tree, not a release.** The archive holds the tracked and untracked files Git does not ignore, as they are on disk (symlinks skipped, modes normalized to 644/755, owner root, time 0); `src-gpui/target/`, `src-gpui/target-e2e/`, `dist/` and `.release-source/` are refused. It does not run the privacy gate and does not compare the files with Git. `source-commit.txt` records `<commit>-dirty`, and the export keeps that suffix. Use it to check that the packages build before a commit; publish only a package built from a clean checkout.

Ignored local inputs never enter the context in either mode. The export must contain the same archive and commit record.

Each successful export replaces only its format directory under `artifacts/linux/`. It contains one versioned application bundle, `SHA256SUMS`, a build manifest, application source, and dependency notices. Every requested format must build and validate before export starts. Failed builds and validation leave previous successful output in place. The build script never installs packages or changes launchers, executables, or application profiles.

Flatpak Builder runs in a digest-pinned Freedesktop 25.08 container with `--privileged`, as documented by [Flatpak's container workflow](https://github.com/flatpak/flatpak-github-actions/blob/master/README.md). Mounts are limited to that build's working/repository volume, a per-checkout Builder state cache, and the dedicated `tagrove-flatpak-downloads-x86_64` download cache. The first Flatpak container downloads the checksum-verified sources generated from `src-gpui/Cargo.lock` (crates.io archives and the reviewed Git repositories at full commits); the second compiles and exports with Docker `--network none`, Flatpak network isolation and Cargo `--locked --offline` ([ADR 0061](../adr/0061-packages-ship-the-gpui-binary-with-git-sources-in-the-flatpak.md)). AppImage likewise compiles in a container after `cargo fetch --locked` and checksum verification of its packaging tools. Host Cargo targets, app data and artifacts are excluded from Docker inputs.

Flatpak packages ffmpeg, ffprobe and libmpv under `/app`, using the runtime for graphics and audio. AppImage includes the binary, adjacent ffmpeg/ffprobe and the shared libraries `linuxdeploy` collects; the Vulkan loader and drivers always come from the host. Both exports check x86_64 architecture, linkage and a generated media frame. These checks do not prove visible video or audible playback; see [package verification](linux-packaging.md). The Docker builds of the GPUI packages have not been run yet; [Linux packaging](linux-packaging.md) lists what is unverified.

### Direct Flatpak installation

Use Flatpak 1.16.6 or later. Debian 12 users need its supported Flatpak backport for same-version bundle reinstall; see [the tested version requirement](linux-packaging.md#sources-and-identity).

```bash
flatpak install --user ./artifacts/linux/flatpak/Tagrove-*.flatpak
# Close Tagrove before replacing it.
flatpak install --user --reinstall ./artifacts/linux/flatpak/Tagrove-*.flatpak
flatpak run com.example.mediatagger
```

Flatpak installs and exports its own desktop entry and icons. Reinstalling retains application data. The Flatpak keeps its library under `~/.var/app/com.example.mediatagger/`, separate from the native library under `~/.local/share/com.example.mediatagger/`; a Flatpak of the Tauri application with the same app ID left its library there, and the GPUI Flatpak opens it ([ADR 0059](../adr/0059-release-profile-opens-the-tauri-library-without-migration.md)). Do not use `flatpak uninstall --delete-data` when you intend to retain the library.

Filesystem access includes home, `/mnt`, `/media`, and `/run/media`. Grant a different media location explicitly, for example:

```bash
flatpak override --user --filesystem=/srv/photos com.example.mediatagger
```

The AppImage can be launched after `chmod +x artifacts/linux/appimage/Tagrove-*.AppImage`. It uses the native release identity and library. Use isolated XDG directories for package testing. Native builds need the matching Arch packages `mpv libxkbcommon libxkbcommon-x11 libxcb wayland fontconfig vulkan-icd-loader ffmpeg`; they do not promise Debian/Ubuntu ABI compatibility.

### Branding assets

The logo has one SVG per palette in [`assets/logo/`](../../src-gpui/crates/media_tagger_gpui/assets/logo/) of the adapter, copies of `docs/design/logo-{indigo,primer,obsidian,teal-coral}.svg` (a unit test of `ui/logo.rs` keeps them equal); the header and the settings page draw the logo of the active palette (`ui/logo.rs`). The launcher icons are the checked-in 16, 32, 64, 128, 256 and 512px RGBA PNGs in `packaging/linux/icons/`, rendered from the Indigo logo whatever palette a profile prefers (plan new-design-v2, D10). After the logo changes, render them again with librsvg and check the sizes with `bun run test:packaging`:

```bash
for size in 16 32 64 128 256 512; do
  rsvg-convert -w "$size" -h "$size" src-gpui/crates/media_tagger_gpui/assets/logo/indigo.svg \
    -o "packaging/linux/icons/${size}x${size}.png"
done
```

The launcher source is [`packaging/linux/com.example.mediatagger.desktop`](../../packaging/linux/com.example.mediatagger.desktop).

Plus Jakarta Sans (the interface), Sora (headings) and JetBrains Mono (paths, counts) are built into the binary from `src-gpui/crates/media_tagger_gpui/assets/fonts/` with six static instances of their weights ([ADR 0047](../adr/0047-gpui-static-font-instances-for-font-weights.md)); after replacing a font there, run `bun run gpui:fonts`.

## Install dependencies

```bash
bun install --frozen-lockfile    # Biome, the only package of package.json
```

`bun.lock` holds Biome alone. Cargo resolves the application from `src-gpui/Cargo.toml`, the manifests of its four members (the three crates of the application and the developer tool `xtask`) and the one `src-gpui/Cargo.lock`; every Cargo command takes `--locked`. An optional explicit fetch is `cargo fetch --manifest-path src-gpui/Cargo.toml --locked`. Do not replace a lockfile as an incidental setup step; update it only as part of an intentional dependency change.

## cargo xtask

The developer commands are moving from `package.json` and its JavaScript to the Rust crate `src-gpui/xtask/`, a member of the workspace that ships in no package ([ADR 0082](../adr/0082-developer-tooling-in-rust-cargo-xtask.md), [plan](../plans/tooling-in-rust/README.md)). Run it from the repository root as `cargo xtask <command> [arguments…]`: `/.cargo/config.toml` holds the one alias `xtask = "run --manifest-path src-gpui/Cargo.toml --locked --quiet -p xtask --"` and nothing else, and xtask refuses a working directory that is not the root ("run cargo xtask from the repository root"). `cargo xtask help` lists the commands.

- The command names are the script names of `package.json`, and the script of a command that xtask runs is `cargo xtask <name> --`, so `bun run <name>` and `cargo xtask <name>` do the same: the trailing `--` replaces the one that `bun run <name> -- …` drops, and arguments reach the command as they reached the script before (a test of xtask pins the scripts). The commands of xtask today: `rust:fmt`, `rust:clippy`, `rust:check`, `test:rust`, `test:backend`, `test:backend:integration`, `test:backend:e2e`, `test:client`, `test:gpui`, `gpui:dev`, `build:release`, `gpui:build:e2e`, `locale:check`, `locale:generate`, `lock:sources`, `audit:rust`, `privacy:check`, `test:privacy`, `test:packaging`, `gpui:fonts`, `gpui:fonts:check`, `build:linux:docker`, `mutants`, `mutants:install`, `mutants:sandbox-check`, `measure`, `gpui:control`, `test:e2e:gpui`, `test:tools`, `quality` and `test:all`. The others are still `package.json` scripts only. One exception until stage 6b of the plan: the script `test:e2e:gpui` still runs the JavaScript runner, because the Rust one holds the smoke alone (the test of the scripts names it).
- A command that runs one program appends its arguments to it, after dropping one leading `--` (`cargo xtask audit:rust -- --no-fetch` and `cargo xtask audit:rust --no-fetch` are the same). `quality`, `test:all` and `test:tools` run several programs in order, stop at the first that fails and take no arguments. An unknown command lists the commands and exits 64.
- The exit code is the child's, 128 + the signal number when a signal ended it, or 127 when it could not start. While a child runs, Ctrl-C reaches it through the terminal and xtask waits for it. Children do not see the variables `cargo run` sets for xtask's own package (`CARGO_PKG_*`, `CARGO_MANIFEST_DIR` and the like).
- `build:release`, `gpui:build:e2e`, `locale:check` and `locale:generate` are written in Rust (`src-gpui/xtask/src/release.rs`, `build_e2e.rs`, `locale/`): they print `error: <message>` and exit 1 when a guard refuses or the build fails, and exit 64 with their usage for an argument they do not take. `measure` (`measure/`) keeps the messages of the script it replaces: the read error as Node worded it (`ENOENT: …`) and exit 1, its usage and exit 64 for a wrong use. The mutation commands (`mutants/`) keep the messages of the script they replace: `mutants: <message>` and exit 1, the usage and exit 64 for an argument of `mutants:install` or `mutants:sandbox-check`, 75 for a stopped run ([testing](testing.md#mutation-testing)).
- `test:e2e:gpui` (`e2e/`) keeps the messages and exit statuses of the JavaScript runner: an error on standard error and exit 1 (also for an unknown argument, as before), 129, 130 or 143 after a signal stopped the session ([testing](testing.md#bun-run-teste2egpui)).
- Until a command is ported, its JavaScript part still runs through `node` or `bun run` (Biome, the script and driver tests in `quality`, the window session in `test:all`).

## Package scripts

`bun run <name>` of a command that xtask runs calls `cargo xtask <name> --` ([cargo xtask](#cargo-xtask)); the table says what each command runs.

| Command | Behavior |
| --- | --- |
| `bun run gpui:dev` | `cargo run --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_gpui` through mold when installed: the application on its development profile ("Tagrove GPUI Dev"). |
| `bun run build:release` | `cargo xtask build:release`: refuses before cargo when `identity.rs` does not name `com.example.mediatagger`; removes the old binary, then builds the release binary in `src-gpui/target/release/media_tagger_gpui` with plain cargo, `--locked --release`, `CARGO_TARGET_DIR=src-gpui/target` and `MEDIATAGGER_GPUI_IDENTIFIER=com.example.mediatagger` (both set over the caller's), and checks it through `--identifier` (a binary for another identifier is deleted) ([ADR 0059](../adr/0059-release-profile-opens-the-tauri-library-without-migration.md)). |
| `bun run gpui:build:e2e` | `cargo xtask gpui:build:e2e`: checks the profile list (`profile.rs` and `identity.rs` name the identifier and the title `Tagrove GPUI E2E`) and the target path, builds the E2E profile into `src-gpui/target-e2e/debug/` and verifies the identifier the binary reports. `--release` builds the same profile optimized into `src-gpui/target-e2e/release/`, for a measurement. |
| `bun run gpui:fonts` / `gpui:fonts:check` | `python3 scripts/gpui-font-instances.py [--check]`: cuts (or compares) the static font instances in `assets/fonts/`. Needs fontTools to build. |
| `bun run gpui:control` | `cargo xtask gpui:control` (`src-gpui/xtask/src/gpui_control/`): the E2E binary on a private Xvfb display, driven with xdotool; `start` is the daemon of the session, every other command (`click`, `probe`, `halt`, `db`, ...) a client of it ([testing](testing.md#gpui-window-driver-and-session-test)). |
| `bun run test:e2e:gpui` | `node ./e2e/gpui/gpui-e2e.js`: the runner over the specs of `e2e/gpui/specs/` in one `gpui:control` session, in the tiers `core`, `video` and `scale`; `-- --tier <core|video|scale|all>`, `-- --spec <name>` (repeatable) and `-- --list` choose or list them ([testing](testing.md#gpui-window-driver-and-session-test)). `cargo xtask test:e2e:gpui` is the Rust runner with the same options; until stage 6b of the plan tooling-in-rust it holds the smoke alone and the script stays on the JavaScript runner. |
| `bun run measure` | `cargo xtask measure fingerprint <dir> \| frames <log> [after] [upTo] \| memory <pid>` (`src-gpui/xtask/src/measure/`): read-only tools of a measurement session, JSON on stdout; a wrong use prints the help and exits 64, a failure to read exits 1. |
| `bun run mutants` / `mutants:install` / `mutants:sandbox-check` | `cargo xtask mutants` (and `mutants:install`, `mutants:sandbox-check`; `src-gpui/xtask/src/mutants/`): mutation testing of the core and the client with cargo-mutants, only inside a bubblewrap sandbox; needs `bwrap` and a systemd user session ([testing](testing.md#mutation-testing), ADR 0073). |
| `bun run rust:fmt` / `rust:clippy` / `rust:check` | `cargo fmt --check`, `cargo clippy -D warnings` and `cargo check` of the whole workspace, with `--locked` (`rust:check` through mold when installed). |
| `bun run test:rust` | `cargo nextest run --locked --workspace` through mold when installed: every Rust test of the workspace ([test runner](testing.md#test-runner)). |
| `bun run test:backend` / `test:client` / `test:gpui` | `cargo nextest run --locked` of `media_tagger_core` (unit tests and the integration binary `core`), `media_tagger_client` and `media_tagger_gpui`; `test:backend:integration` and `test:backend:e2e` run one module of `core` with `cargo test` ([test binaries](testing.md#test-binaries)). All go through mold when installed. |
| `bun run lock:sources` | `python3 scripts/lock-sources.py`: every package of `src-gpui/Cargo.lock` comes from a reviewed source. |
| `bun run audit:rust` | `cargo audit --file src-gpui/Cargo.lock`. Needs the network. |
| `bun run locale:check` / `locale:generate` | `cargo xtask locale:check` and `locale:generate [--overwrite]`: the locale contract, offline, and the machine-translation draft, which needs the network through `curl` ([localization](localization.md)). The tests are in `cargo xtask test:tools` (xtask) and `test:client`. |
| `bun run lint` / `format:check` | Biome: lint over `e2e/` and `scripts/`, the format check over `scripts/` (the older files of `e2e/` are not formatted yet). |
| `bun run test:gpui-tools` / `test:e2e-tools` / `test:packaging` / `test:privacy` | The tests of the font and lock scripts; of what is still JavaScript in `e2e/` (`node --test e2e/gpui e2e/fixtures.test.js`: the session runner, its steps, the scenario files and the seeds, and the shared fixtures; the window driver's own tests are xtask tests in `test:tools`); of the packaging; of the privacy gate. |
| `bun run test:tools` | The Python tests of the font and lock scripts and `cargo nextest run --locked -p xtask` (through mold when installed): the tests of the developer tools that are Rust or Python, among them the fake-`cargo` tests of `build:release` and `gpui:build:e2e`, the tests of the mold wrapper, those of the mutation runner's sandbox and those of the libraries of the window driver (the seeds, the fixtures, the display guard, the session files, the scenario catalogue; the ffmpeg-made files need `ffmpeg` and `ffprobe`) and of `measure`. |
| `bun run quality` | `locale:check`, `lint`, `format:check`, `rust:fmt`, `rust:clippy`, `lock:sources`, `audit:rust`, `test:tools` (with the tests of the window driver), the `node --test` tests of the JavaScript session runner (`test:e2e-tools`), `test:packaging`, `test:privacy`. |
| `bun run test:all` | `quality`, then `test:rust` and `test:e2e:gpui` (display-bound and serial). |
| `bun run privacy:check` | The repository privacy gate (Gitleaks and the history scanner). |
| `bun run build:linux:docker` | `bash ./scripts/build-linux-docker.sh`: the Docker packages above. |

## The GPUI adapter

The application is the GPUI adapter ([ADR 0036](../adr/0036-gpui-second-adapter-in-its-own-workspace.md)) in the one Cargo workspace `src-gpui/` ([ADR 0060](../adr/0060-one-cargo-workspace-with-the-core-in-src-gpui.md)).

The GPUI adapter links the system's `libmpv` through `libmpv2-sys`: building the GPUI workspace and running its tests needs libmpv installed (its development files where the distribution splits them). The tests never start libmpv except the ignored diagnostics of `tests/measure/video_mpv.rs`, which also need ffmpeg ([testing](testing.md#gpui-workspace)). At run time a libmpv that cannot start leaves every video in its error state and changes nothing else ([ADR 0057](../adr/0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md)).

Every Cargo command for it names the manifest and uses the committed lock:

```bash
bun run gpui:dev                  # window "Tagrove GPUI Dev", profile com.example.mediatagger.gpui.dev
cargo check --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_client
cargo tree --manifest-path src-gpui/Cargo.toml --locked -p media_tagger_client -e normal   # no GUI crate
```

The first build fetches the pinned Zed commit and the repositories it pins into Cargo's Git cache and compiles about 450 crates. The build needs the development files of `libxkbcommon` (with its X11 part), `libxcb`, Wayland and Fontconfig/FreeType; at run time GPUI draws through Vulkan and falls back to EGL, so a Mesa or vendor driver for either is enough. The repository toolchain from `rust-toolchain.toml` builds it; no other toolchain is installed for the port.

The fonts are part of the binary too. `ui/fonts.rs` of the adapter includes the variable files `PlusJakartaSans.ttf`, `Sora.ttf` and `JetBrainsMono.ttf` and six static instances, all in `src-gpui/crates/media_tagger_gpui/assets/fonts/`: Plus Jakarta Sans at 500, 600 and 700, Sora at 600 and JetBrains Mono at 500 and 600 (about 1.05 MB together). The pinned GPUI draws a variable font in its default instance only, so the variable files, whose default instance is 400, serve weight 400 and each other weight needs a file of its own ([ADR 0047](../adr/0047-gpui-static-font-instances-for-font-weights.md)). `bun run gpui:fonts` (`scripts/gpui-font-instances.py`, fontTools `varLib.instancer`) writes the instances with the `wght` axis pinned and every other axis at its default, gives each its own names and weight class, and records the checksums of sources and instances and the fontTools version in `instances.json`. The committed files were built with fontTools 4.67.0; the same version reproduces them byte for byte, another one may not. The script imports fontTools from the `python3` on `PATH`: install that version from the distribution where it ships it (Arch Linux: `python-fonttools`) or into a virtual environment outside the checkout (`python3 -m venv <dir>`, `<dir>/bin/pip install fonttools==4.67.0`) and activate it before `bun run gpui:fonts`. It is not a dependency of the repository and has no lock file. `bun run gpui:fonts:check` compares the committed files with that record, and with a fresh build when the installed fontTools is the recorded version; without fontTools it compares the checksums only and says so. Building the application needs neither Python nor fontTools. Run the generator after replacing a variable font or after adding a weight (`INSTANCES` in the script, `STATIC_FACES` in `ui/fonts.rs`).

The identifier is part of the binary. `src-gpui/crates/media_tagger_gpui/build.rs` reads `MEDIATAGGER_GPUI_IDENTIFIER` at build time (default `com.example.mediatagger.gpui.dev`), and the binary refuses to start unless that value is a profile its build allows ([profile table](../architecture/system-overview.md#profiles-identifiers-and-data-isolation)): the development and E2E profiles in every build, the release profile and the publisher's only in a release build, which `build.rs` enforces as well. `bun run build:release` is the supported way to build the release profile. `bun run gpui:build:e2e` is the only supported way to build the E2E profile: it sets the variable and a separate target directory, so the development binary is never replaced. `media_tagger_gpui --identifier` prints what a binary was built for without starting it. `media_tagger_gpui --scenario <id>` starts the E2E build in a named scenario state ([testing](testing.md#gpui-window-driver-and-session-test)); the development build refuses it. The same value decides one more thing at build time: `build.rs` sets the configuration `e2e_profile` exactly when the identifier is the E2E one, and only then are the E2E control surface and its flag `--control` compiled ([ADR 0053](../adr/0053-gpui-e2e-control-surface-on-standard-streams-and-input-through-the-private-display.md), [GPUI window driver](testing.md#gpui-window-driver-and-session-test)). A development build has neither, and every argument it does not know is an error.

The driver around the E2E binary (`bun run gpui:control`, `bun run test:e2e:gpui`) needs system tools that building does not: Xvfb, `xauth`, `xprop`, ImageMagick (`import`, `magick`), ffmpeg and, for input into the window, `xdotool`. `gpui:control start` checks each before it builds and installs nothing.

Before it opens the profile, the binary checks that the display server `WAYLAND_DISPLAY` or `DISPLAY` names answers; without one it exits with an error instead of starting headless, and when only the X display answers it starts on X11.

## Native media dependencies

The binary links the system's libmpv; GPUI loads Vulkan (with an EGL fallback) at run time. AppImage supplies media libraries; Flatpak supplies them through `/app` and its runtime. Docker builds verify libmpv linkage and the absence of GTK and WebKitGTK inside the package environment. See [thumbnail tool discovery](../subsystems/thumbnails.md#ffmpeg-and-ffprobe-discovery) for ffmpeg/ffprobe precedence and timeouts.

## Performance diagnostics

`MEDIATAGGER_ANIMATION_MEMORY_MIB` replaces the pool of memory the animated pictures may hold (frames and the tiles' decoders), which the application otherwise takes at start from the memory available ([ADR 0068](../adr/0068-gpui-animation-budgets-from-the-memory-the-machine-has.md)); a line on stderr at start says the values in use. It is for experiments with the budgets.

`MEDIATAGGER_PERF` enables stderr timings of the core for scans, asset queries and thumbnail pages; the core checks only whether it exists, so an empty value or `0` enables it as well. The measurement tools of the interface are in [testing](testing.md) (`gpui:control start --release --frame-log`, `cargo xtask measure`, the ignored `million` of the binary `measure`, built with `--features measure`, and `large_picture_memory`).

## Dependency updates

- GPUI comes from the Zed repository at one pinned commit; a bump follows the procedure below.
- A changed Rust dependency or native-media dependency requires an explicit system-package policy and release-link verification; a new crate needs approval.
- Run an intentional `cargo update` for the packages concerned, inspect `src-gpui/Cargo.lock`, and run `bun run lock:sources`. Neither lockfile pins rolling Linux system packages.

### Updating the pinned Zed commit

GPUI has no semver and comes from a Git repository, so a bump is a reviewed change ([ADR 0036](../adr/0036-gpui-second-adapter-in-its-own-workspace.md)):

1. Choose the commit of a stable Zed release tag (`git ls-remote --tags https://github.com/zed-industries/zed`; tags ending in `-pre` are previews) and set the same full SHA as `rev` of every Zed dependency in `src-gpui/Cargo.toml`.
2. Resolve the lock starting from the lock file of that Zed commit, so the GPUI tree uses the versions Zed tested, keeping the versions of the core's dependencies. Keep deviations from Zed's lock to those the core closure, a RustSec advisory or a yanked release requires, and list them in the change.
3. Read the Git dependencies of that commit (`Cargo.toml` of the Zed workspace and of `crates/gpui_linux`) and update `PINNED_BY_ZED` in `scripts/lock-sources.py`; the Flatpak generator emits its Git sources from that list ([ADR 0061](../adr/0061-packages-ship-the-gpui-binary-with-git-sources-in-the-flatpak.md)), so check that `packaging/flatpak/vendor_git.py` still covers the inheritance forms of the new commit. Repeat an entry of Zed's `[patch.crates-io]` only when the build or a test needs it, and say why.
4. List the packages that are in neither lock yet with their licences (`cargo metadata --manifest-path src-gpui/Cargo.toml --locked --format-version 1`), and run `bun run audit:rust`. A new audit exception needs the owner's approval.
5. Fetch with the network (`cargo fetch --manifest-path src-gpui/Cargo.toml --locked`), then make the first build of the new dependencies offline in a sandbox that sees only the repository (read-only, with `src-gpui/target` writable), the Cargo home and the toolchain: `bwrap --unshare-all` with `cargo build --manifest-path src-gpui/Cargo.toml --locked --offline`. Build scripts and procedural macros of new crates run there first.
6. Run `bun run lock:sources`, `bun run rust:clippy`, `bun run test:backend`, `bun run test:client`, `bun run test:gpui`, `bun run test:packaging`, and check that the build still works on the toolchain of `rust-toolchain.toml`.
7. Read `crates/gpui_wgpu/src/cosmic_text_system.rs` of the new commit. While it loads faces with a fixed weight (`get_font(database_id, cosmic_text::Weight::NORMAL)` and `get_font(id, cosmic_text::Weight::NORMAL)` in the pinned commit), a variable font is still one face of weight 400 and the static font instances stay ([ADR 0047](../adr/0047-gpui-static-font-instances-for-font-weights.md)); `tests/process/fonts.rs` of the adapter fails when the weights stop resolving to their own faces.
8. Copy `LICENSE-APACHE` of the new commit unchanged to `LICENSES/Apache-2.0.txt` (the licence text of the files derived from Zed's example, [licenses](linux-packaging.md#licenses-and-corresponding-sources)), and check that the derived files still name the right origin. `tests/views/text_input.rs` of the adapter reads the file at compile time and checks the copyright notice and the terms.

## Known limitations

- only Linux x86-64 packaging is configured;
- the rolling `archlinux:base-devel` image and system packages are not digest/version pinned, so a later clean container build can use newer native dependencies;
- a debug build never opens the release profile; custom profiles require an explicit isolation review and a change of `identity.rs` and `profile.rs`;
- GPUI needs a working Vulkan or EGL driver; without one the window does not open;
- a system font of the same family as a bundled one (another version of Plus Jakarta Sans, Sora or JetBrains Mono) wins over the bundled face ([Linux packaging](linux-packaging.md#sources-and-identity));
- E2E builds do not prove the release artifact's exact shared-library environment.

## Build checklist

For a clean local development setup:

1. Install the Rust toolchain of `rust-toolchain.toml`, the GPUI build dependencies, libmpv, ffmpeg and ffprobe.
2. Run `bun install --frozen-lockfile` for the package scripts.
3. Run `bun run gpui:dev`.

For a local release binary: `bun run build:release`, then run `src-gpui/target/release/media_tagger_gpui` on the profile you mean to open (the release profile is the user's library).

For an Arch Linux x86-64 release without host build dependencies:

1. Confirm `docker version` can reach the daemon as the current user.
2. Run `./scripts/build-linux-docker.sh --format native`.
3. Inspect `artifacts/linux/native/`, then run `(cd artifacts/linux/native && sha256sum --check SHA256SUMS)`.
4. Install or launch the artifact manually when needed. The release script does not do either.

## Troubleshooting

**The binary refuses its identifier or reports no display server.** `media_tagger_gpui --identifier` shows what the binary was built for. A debug build runs only the development and E2E profiles: rebuild with `bun run gpui:dev`, `bun run gpui:build:e2e` or `bun run build:release` rather than setting `MEDIATAGGER_GPUI_IDENTIFIER` by hand. The binary needs `WAYLAND_DISPLAY` or `DISPLAY`, and a server that answers there: "does not answer" means the variable is left over from a session, a compositor or an Xvfb that no longer runs (a relative `WAYLAND_DISPLAY` also needs `XDG_RUNTIME_DIR`).

**The build fails with "the release identifier … is baked only into a release build".** A release identifier was set for a debug build; use `bun run build:release`.

**The app appears to have an empty library.** Check the selected identifier/profile before changing files. Release, development and E2E intentionally use different app-data directories.

**`cargo` reports that `src-gpui/Cargo.lock` needs to be updated.** A manifest changed without its lock. Update the lock intentionally (see [dependency updates](#dependency-updates)) instead of dropping `--locked`.

**Video probing or thumbnails fail while images still work.** Confirm `ffmpeg` and `ffprobe` are on `PATH`. Startup resolves ffmpeg once (`resolve_ffmpeg_path` in `src-gpui/crates/media_tagger_core/src/app/bootstrap.rs`): an executable copy in the executable's directory wins over `/usr/bin/ffmpeg` and `PATH`; see [tool discovery](../subsystems/thumbnails.md#ffmpeg-and-ffprobe-discovery).

**Video does not play.** Check that libmpv is installed and `ldd` of the binary has no missing dependency; a libmpv that cannot start leaves every video in its error state ([ADR 0057](../adr/0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md)).

**The Docker command cannot connect to `/var/run/docker.sock`.** Confirm the current login session has access to the Docker daemon. The build script deliberately does not elevate through `sudo`.

**A dependency resolves differently on another machine.** Confirm both machines use the committed `src-gpui/Cargo.lock` with `--locked` and match `rust-toolchain.toml`. Compare external system package versions when the pinned toolchain matches.
