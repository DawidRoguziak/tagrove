# 0061: The three Linux packages ship the GPUI binary; the Flatpak builds Git sources offline

- Status: Accepted; its "`package.json` carries the same value" superseded by [0082](0082-developer-tooling-in-rust-cargo-xtask.md) (`[workspace.package].version` is the one version)
- Date: 2026-11-29
- Areas: packaging, licences, dependencies
- Related: [Linux packaging](../development/linux-packaging.md), [ADR 0059](0059-release-profile-opens-the-tauri-library-without-migration.md), [ADR 0060](0060-one-cargo-workspace-with-the-core-in-src-gpui.md), [ADR 0047](0047-gpui-static-font-instances-for-font-weights.md)

## Context

Flatpak, AppImage and the native archive packaged the Tauri binary: a Bun/Node frontend build, the Tauri bundler, WebKitGTK and GTK. After the cutover the application is the GPUI binary `media_tagger_gpui`, whose GPUI crates come from Git (the Zed repository at a pinned commit and the repositories that commit pins), which the generator of the Flatpak manifest, written for crates.io only, refused. The packages also have to carry the Apache-2.0 text of GPUI and the GPUI-derived files, and the OFL notices of the two bundled fonts and their static instances.

## Options considered

1. **Git sources in the Flatpak manifest, vendored offline by a small script.** The generator emits a `git` source with a full `commit` for each reviewed repository the lock names; `vendor_git.py` copies each Git package into `cargo-vendor/` with a standalone manifest; Cargo's source replacement points crates.io and each Git source at the vendor directory.
2. **`flatpak-cargo-generator`.** An external tool with network access at generation time and an `aiohttp` dependency; rejected.
3. **A ready `cargo vendor` archive from a preparation container.** Not a source the manifest describes; Flathub would not accept it; rejected.
4. **GPUI from crates.io.** No current GPUI there ([ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md)); rejected.

## Decision

- All three formats ship the GPUI binary built with the release profile (`com.example.mediatagger`, or the publisher's `appId` for the published Flatpak), installed as `media_tagger`, without WebKitGTK, GTK, Bun or Node in the package build. libmpv and ffmpeg are as before. The version is `[workspace.package].version` of `src-gpui/Cargo.toml`; `package.json` carries the same value (a packaging test checks it).
- The desktop entry is `packaging/linux/com.example.mediatagger.desktop` (`Exec=media_tagger`, `StartupWMClass=com.example.mediatagger`: GPUI sets the X11 window class from the window's `app_id`, the identifier); the generator puts the `appId` into `Icon` and `StartupWMClass` of a Flatpak's entry. Icons are `packaging/linux/icons/`.
- **Flatpak** (`packaging/flatpak/generate.py`, `install.sh`, `vendor_git.py`): crates.io packages as archives, Git packages as `git` sources at full commits from the reviewed list of `scripts/lock-sources.py`; any other Git source is refused. `vendor_git.py` (standard library only) copies each Git package of the lock from its checkout into `cargo-vendor/<name>-<version>`, expands `workspace = true` of package fields and dependency tables from the checkout's workspace, turns path dependencies into exact version requirements, drops inherited lints and writes `.cargo-checksum.json` with `"package": null`. `src-gpui/.cargo/config.toml` replaces `crates-io` and each `git+<url>?rev=<rev>` source with `vendored-sources`. The build-tools module installs Rust only. GNOME 50, `media.json` and `finish-args` are unchanged (`--device=dri` gives Vulkan and GL). The local manifest uses `LOCAL_APP_ID = "com.example.mediatagger"` (a test compares it with `RELEASE_IDENTIFIER`); `--publication` uses the publisher's `appId`, baked through `MEDIATAGGER_GPUI_IDENTIFIER` by `install.sh`.
- **AppImage** (`Dockerfile.linux`, `packaging/linux/build-appimage.sh`, `export-appimage.sh`): the pinned `linuxdeploy` assembles the AppDir (binary, ffmpeg, ffprobe, desktop entry, icon, licences, metainfo, `share/mime`) and `linuxdeploy-plugin-appimage` with the pinned type-2 runtime makes the image. The Tauri pins (`AppRun`, the GTK and GStreamer plugins) left `appimage-tools.json`; nothing new is downloaded. `libvulkan.so.1` and Vulkan drivers are never packaged. Debian 12 build dependencies are those of GPUI (xkbcommon, xcb, Wayland, Fontconfig/FreeType, Vulkan headers) and `libmpv-dev`.
- **Native** (`Dockerfile.native`, `export-native.sh`): the release build of the GPUI binary as `media_tagger`, with the icon and the desktop entry.
- **Notices** (`packaging/linux/notices.py`): the workspace and crate manifests, `src-gpui/Cargo.lock`, the licence texts of every Rust dependency (crates.io and Git checkouts), `LICENSES/Apache-2.0.txt`, and the OFL notices of Inter and JetBrains Mono with the record of the six static instances (`assets/fonts/README.md`, `instances.json`). No npm notices remain.

## Consequences

- The package build needs no JavaScript toolchain; `bun.lock` and `package.json` are no inputs of a release (`verify-release.py`).
- A Zed rev bump changes the Git sources of the Flatpak with the reviewed list; `vendor_git.py` covers the inheritance forms of the pinned commit and its tests use a synthetic workspace; a real offline build is the user's check.
- GPUI draws through Vulkan (EGL fallback): a system without a working driver shows no window, where WebKit worked on GL. `linux-packaging.md` states the requirement.
- Docker builds and the Flathub submission are not part of the epic that made this decision; they are recorded as manual checks.
- Changing the runtime to `org.freedesktop.Platform` is deferred.
