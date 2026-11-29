# Linux packaging and release preparation

[Setup and builds](setup-and-build.md#docker-packages) owns the build and direct Flatpak installation commands. The package build never installs application files on the host. Run Docker packaging and package verification explicitly with the documented scripts; GitHub Actions only runs the repository privacy checks.

## Sources and identity

[The publisher configuration](../../packaging/flatpak/publisher.json) holds the app ID, repository URL, release archive URL and SHA-256, release reference/date, developer ID/name and screenshot URLs. The public publisher is Tagrove; its publication ID and developer ID are `io.github.dawidroguziak.tagrove`, derived from the existing GitHub repository. The application is the GPUI binary `media_tagger_gpui` of the workspace `src-gpui/`, installed as `media_tagger` in every package ([ADR 0061](../adr/0061-packages-ship-the-gpui-binary-with-git-sources-in-the-flatpak.md)). The About section reads the publisher name and repository from this same JSON file (`media_tagger_client::settings::about`) and the version from the workspace (`[workspace.package].version` of `src-gpui/Cargo.toml`, which `package.json` repeats; a packaging test keeps them equal). Local builds use the release identifier `com.example.mediatagger` (`LOCAL_APP_ID` of the generator, `RELEASE` of `profile.rs`); only `--publication` uses the publisher app ID, baked into the binary through `MEDIATAGGER_GPUI_IDENTIFIER`. `build.rs` accepts both only in a release build, and the binary accepts them only when built without debug assertions, so no debug build opens a user's library. GitHub owner/repository comparisons ignore case. The manifest generator rejects development/E2E IDs for release packaging.

**Data continuity.** The release binary opens the library of the Tauri release unchanged: the same identifier, the same directory, the same `media.db`, `thumbs/` and `instance.lock`, read by the same core without a migration ([ADR 0059](../adr/0059-release-profile-opens-the-tauri-library-without-migration.md)). The theme and the language are chosen again once (Tauri kept them in WebKit's localStorage, which is not read); what WebKitGTK left in the profile and cache directories stays untouched and can be deleted by hand. Flatpak keeps data under `~/.var/app/<app-id>/`, so the published Flatpak opens what the Tauri Flatpak of the same `appId` left there. A new Flatpak install starts empty even with a populated native library. Changing the app ID creates a separate installation and data profile.

**Graphics.** GPUI draws through Vulkan and falls back to EGL. A system without a working Vulkan or EGL driver shows no window (WebKit used to work on plain GL). No package carries `libvulkan.so.1` or a driver: they come from the host (AppImage, native) or the runtime and `--device=dri` (Flatpak).

**Known limitation: a system font of the same family.** The interface bundles Inter and JetBrains Mono with static instances of their weights ([ADR 0047](../adr/0047-gpui-static-font-instances-for-font-weights.md)), but the pinned GPUI lists system fonts first: a system with another version of Inter draws the weights that version has with it. Families of their own for the bundled fonts would settle it; that is a separate decision.

Use Flatpak 1.16.6 or later for the direct bundle reinstall workflow. Debian 12's Flatpak 1.14.10 rejected reinstalling the same bundle in the package test; [the supported bookworm backport](https://packages.debian.org/bookworm-backports/flatpak) at 1.16.6 accepted the same command. The disposable Debian test image installs that backport.

The application code is GPL-3.0-or-later, with [LICENSE](../../LICENSE) at the repository root. AppStream metadata is CC0-1.0. Dependency licenses remain attached to their respective code. Build outputs retain dependency manifests and discovered license texts, source URLs/checksums, resolved distribution package versions, and the application source used for that build. Inspect `SOURCE-NOTICE.txt` before redistribution and provide matching corresponding sources, including distribution patches, for bundled GPL/LGPL libraries. The dependency inventory is not a written source offer.

## Licenses and corresponding sources

The offline Settings → About section includes the unchanged root GPL text and [privacy notice](../../PRIVACY.md). It shows the publisher, version, license and GitHub contact. Its links open after a click through the system's launcher, `https` only ([ADR 0052](../adr/0052-gpui-about-links-open-through-an-opener-that-answers.md)); Flatpak gains no network permission.

Major components include GPUI and its crates from the Zed repository (Apache-2.0), wgpu, rusqlite with bundled SQLite, image, jpeg-decoder (MIT OR Apache-2.0, scaled JPEG thumbnails), serde, csv, zip, chrono, open and the libmpv bindings in Rust; and mpv/libmpv, FFmpeg/ffprobe, libass and libplacebo on Linux. There is no JavaScript in the application or its package build. This is an orientation list, not a complete license audit. The lockfiles, dependency manifests and retained upstream notices identify the versions and terms for a particular build.

Inter and JetBrains Mono are bundled under the SIL Open Font License 1.1, built into the binary from `src-gpui/crates/media_tagger_gpui/assets/fonts/`: the variable sources, their notices [Inter-OFL.txt](../../src-gpui/crates/media_tagger_gpui/assets/fonts/Inter-OFL.txt) and [JetBrainsMono-OFL.txt](../../src-gpui/crates/media_tagger_gpui/assets/fonts/JetBrainsMono-OFL.txt), and six static instances ([ADR 0047](../adr/0047-gpui-static-font-instances-for-font-weights.md)). The instances are modified versions under the same licence; neither font declares a Reserved Font Name, so they keep the family names. Preserve the authors and copyright statements. The [README](../../src-gpui/crates/media_tagger_gpui/assets/fonts/README.md) names the sources and the command that builds the instances; `notices.py` copies both notices, the README and `instances.json` into every package (`licenses/dependencies/fonts/`).

The text field of the GPUI interface started as the example `crates/gpui/examples/input.rs` of the Zed repository, which is licensed under the Apache License 2.0. The files that keep code of it are `src-gpui/crates/media_tagger_gpui/src/ui/text_input.rs` and, in `src-gpui/crates/media_tagger_client/src/`, `text/editor.rs`, `text/utf16.rs`, `text/boundary.rs` and two cases of `text/tests.rs` (`text.rs` names them). Each carries Zed's copyright notice, says that it was changed and names the licence text: [LICENSES/Apache-2.0.txt](../../LICENSES/Apache-2.0.txt), an unchanged copy of `LICENSE-APACHE` of the Zed commit pinned in `src-gpui/Cargo.toml`. The Zed repository has no `NOTICE` file. The directory `LICENSES/` at the repository root holds the texts of licences that cover source files of this repository besides its own [LICENSE](../../LICENSE); the notices of bundled fonts stay next to the fonts and those of the AppImage build tools in `packaging/linux/licenses/`. Every package carries this text (`licenses/dependencies/Apache-2.0.txt`) with the notices of GPUI and its other dependencies, collected from the vendored crates and the Git checkouts.

Flatpak installs the application's GPL in `/app/share/licenses/tagrove/LICENSE`, discovered Rust dependency notices and manifests, the Apache-2.0 text and the font notices under `/app/share/licenses/dependencies/`, and native media licenses under `/app/share/licenses/{mpv,ffmpeg,libass,libplacebo}/`. The exported `licenses/` directory and `SOURCE-NOTICE.txt` accompany Linux artifacts. AppImage/native exports also retain distribution copyright files. `packaging/linux/notices.py` collects available notices; its presence does not establish that every license obligation has been fulfilled. The retained Rust manifests are the workspace `Cargo.toml`, the three crate manifests (copied as `<crate>.Cargo.toml`) and `src-gpui/Cargo.lock`; `packaging/flatpak/verify-release.py` requires them, the generator, `vendor_git.py` and `scripts/lock-sources.py` in the release archive. `bun.lock` and `package.json` are no inputs of a release.

For each release:

1. Record the exact application commit and version. Retain `application-source.tar.gz`, the lockfiles, packaging scripts, generated manifest, source inventories and checksums from that build.
2. Collect the corresponding sources for bundled GPL/LGPL components at the recorded versions, including distribution patches, local modifications and the scripts needed to build and install them. Use `debian-sources.tsv`, dependency source URLs/digests and media/toolchain manifests to locate matching inputs.
3. Check that the retained source set matches the distributed binaries and includes the material required by the applicable licenses. A link to the current branch, a list of download URLs, or the application's source archive alone does not establish completeness.
4. Make the matching source set available alongside the binary release, with clear download instructions and retained notices, using a distribution method permitted by the applicable licenses. Keep versioned sources available when the branch advances.

Source archive collection and a full dependency license audit remain release tasks. This repository's source inventory is not a written source offer or a claim that a Flathub submission is ready.

## Privacy gate and release inputs

Run `bun run privacy:check` or `python3 scripts/privacy-check.py` with Gitleaks 8.30.1 on `PATH`. `scripts/install-gitleaks.sh` downloads the pinned Linux x86_64 release and checks its SHA-256. Python 3.12 or later is required for source preparation.

The gate scans every complete reachable Git object across local branches, remote-tracking branches and tags, including commit/tag metadata. It also checks tracked working files and staged blobs. It rejects shallow history, grafts and replacement refs. Gitleaks uses its default rules with decoding/archive traversal enabled, an explicit configuration and an empty ignore file. Local ignore settings and inline allow comments cannot suppress findings. Untracked and ignored working materials are outside this command's scope; release inputs come solely from a clean committed tree. A package build from a checkout with uncommitted changes skips this gate and is no release (next paragraph).

The filename policy blocks environment/registry credentials, private-key filenames, databases, local archives and application working directories at any depth. Home-path detection covers Linux, macOS and Windows user directories. Two existing illustrative paths are allowed only in their owning documentation/test file. Container paths under `/root` are retained. This does not classify every possible personal identifier or approve screenshots; public images still need review. Example configuration requires an explicit reviewed change to both the ignore and scanner policies.

`./scripts/build-linux-docker.sh --commit HEAD` on a clean checkout audits history before preparing the Docker context. `application-source.tar.gz` then contains exactly the selected commit's files, with neutral Git archive ownership. It excludes untracked/ignored data by construction. Archive attribute substitutions, generated source trees, symlinks and submodules are rejected. The recorded commit, archive bytes and checksums must match the export. Builds never archive the compiled working directory.

With uncommitted changes at `HEAD` the same command builds the working tree instead: the archive holds the tracked and untracked files Git does not ignore as they are on disk, without the privacy gate and without a comparison against Git, and `source-commit.txt` and the build manifest record `<commit>-dirty` ([setup and build](setup-and-build.md#docker-packages)). Such a package checks that the build works before a commit; it is not a release input, and the package audit below does not make it one.

After building each format, run:

```bash
python3 packaging/linux/audit-package.py appimage artifacts/linux/appimage
python3 packaging/linux/audit-package.py flatpak artifacts/linux/flatpak
```

This validates the explicit export inventory and checksums, extracts the bundle into temporary storage, and scans its filenames, contents, ELF strings and corresponding sources. It requires binutils, Flatpak and OSTree. Findings print filenames and hashes, with raw secrets confined to temporary files removed on exit. The reviewed library findings file permits only exact combinations of library path, rule and finding digest. Its GnuTLS keys were compared with public 3.7.9 self-tests; the other entries are format markers and an error message. The packages no longer carry GTK, so the reviewed-path exceptions (`reviewed-library-paths.json`) are empty; a new one is allowed only for a reviewed binary SHA-256. A changed dependency finding or binary fails until reviewed. The mpv text `fs-root/home/dos-drive` is a comment, not an absolute home directory.

CI fetches full history and runs the repository gate and its regression tests. It does not build, audit, or upload packages. Before publishing a locally built package, run the package audit commands above and the runtime verification below. Review the selected bundles, corresponding sources, notices, manifests and checksums before uploading; local `artifacts/` directories, session logs and historical backup archives are never a release upload list.

## Preparing a Flathub submission

1. Review the configured Tagrove publisher identity and confirm control of the repository. Complete the release fields and public screenshot URLs in `packaging/flatpak/publisher.json`. They intentionally remain empty until a release is prepared.
2. Publish a source release that includes the application, lockfiles and these packaging definitions. Set `releaseUrl`, `releaseSha256`, `releaseRef`, and `releaseDate` to that release. Verify that the release archive has the same lockfiles used to generate the manifest.
3. Run `./scripts/prepare-flathub.sh`. It uses Docker and writes `artifacts/flathub/prepared/<app-id>.json` plus `flathub.json`, which restricts builds to x86_64. AppStream validation and the Flathub manifest linter must pass. Validation rejects placeholder identities, invalid ID syntax, mismatched code-hosting IDs, missing metadata, local source references, and unpinned release archives. The preparation command downloads and verifies the release archive and rejects a mismatch with the checkout's lockfiles, version or required packaging files. `releaseUrl` must include the chosen release reference. The publication manifest shares toolchain/media modules, permissions, dependency generation, and installation commands with the local manifest.
4. Build that generated manifest with Flatpak Builder, run AppStream and desktop validation, and resolve Flathub linter findings. Verify screenshots, the owned publisher identity, source availability and distribution rights before submission.
5. A maintainer must write and submit the application request. [Flathub's current policy](https://docs.flathub.org/docs/for-app-authors/requirements#generative-ai-policy) requires disclosure of generated material and prohibits agents from authoring or opening submission interactions. Use the factual preparation notes in `packaging/flatpak/SUBMISSION.md` for review, not as a generated PR description.

Public submission remains pending a public release, screenshots and package verification. The eventual public archive and publication build have not been verified by the local package tests. A custom domain's ownership requires maintainer verification. This repository does not supply invented publisher details or screenshot links, and the preparation command does not submit anything.

## Container boundaries

The Freedesktop 25.08 image (`org.freedesktop.Platform` and `org.freedesktop.Sdk`, [ADR 0062](../adr/0062-flatpak-uses-the-freedesktop-runtime.md)) is pinned by digest in `Dockerfile.flatpak`. Flatpak Builder needs Docker `--privileged` for its nested sandbox, following [Flatpak's documented container workflow](https://github.com/flatpak/flatpak-github-actions/blob/master/README.md). Only build inputs and dedicated Docker build/cache volumes are available. The host home, session bus, Docker socket, installed launchers and libraries are not mounted. A per-checkout Flatpak Builder state cache and a dedicated download cache named `tagrove-flatpak-downloads-x86_64` survive builds. Delete the corresponding dedicated cache volumes to check a completely fresh build; never prune unrelated Docker state.

Flatpak compilation runs with Docker `--network none`, Flatpak `--unshare=network` and Cargo `--locked --offline`. The generated manifest names every crates.io archive with its lock digest and every reviewed Git repository (Zed at the pinned commit and the repositories it pins, `scripts/lock-sources.py`) as a `git` source at its full commit; it refuses any other Git source. In the build, `packaging/flatpak/vendor_git.py` copies each Git package of the lock from its checkout into the vendor directory with a standalone manifest (`workspace = true` expanded, path dependencies turned into version requirements), and `src-gpui/.cargo/config.toml` points crates.io and each Git source at that directory; `packaging/flatpak/install.sh` runs `cargo build` inside `src-gpui/`, because Cargo reads `.cargo/config.toml` from its working directory and the directories above it, not from beside `--manifest-path`. The build-tools module installs Rust only. Missing sources fail the build. Neither host dependency directories nor prebuilt binaries enter the build context. `Dockerfile.linux` and `Dockerfile.native` prefetch crates in a cached layer before copying the sources: they copy `src-gpui/Cargo.toml`, `Cargo.lock` and the three crate manifests, create an empty `lib.rs` for each workspace package and run `cargo fetch --locked`. A new workspace package needs the same stub there.

AppImage uses Debian 12, a pinned Rust toolchain and checksum-pinned `linuxdeploy`, `linuxdeploy-plugin-appimage` and type-2 runtime. `packaging/linux/build-appimage.sh` builds the release binary, assembles the AppDir (binary, ffmpeg, ffprobe, desktop entry, icon, licences, metainfo, `share/mime`) with `linuxdeploy` and makes the image with the plugin; `libvulkan.so*` is excluded. The build image installs the build dependencies of GPUI (xkbcommon with X11, xcb, Wayland, Fontconfig/FreeType, Vulkan headers) and `libmpv-dev`; no WebKitGTK, GTK or GStreamer. Whether these Debian 12 libraries suffice for the pinned GPUI has not been checked by a Docker build yet. The copyright files of every installed Debian package, `xdg-utils` included, are retained under `licenses/debian/`. The compiler/bundler runs in a separate Docker container with no network access. Debian security packages can change; the output records their versions and source package names. The optional native target retains its rolling Arch base and runtime requirements.

### Refreshing AppImage tool pins

`packaging/linux/appimage-tools.json` pins each AppImage build tool by URL and SHA-256, and `packaging/linux/download.py` fails closed on a mismatch. Most URLs are immutable (a release tag or a commit). Two are not: `linuxdeploy-plugin-appimage.AppImage` and `runtime-x86_64` use upstream `releases/download/continuous/` assets, which upstream can re-publish at any time. The type2-runtime tagged releases are older than the commit recorded in `packaging/linux/licenses/SOURCES.json`, and the plugin publishes only `continuous`, so they stay on `continuous`.

A `Checksum mismatch` for one of these means upstream re-published the asset, not that the download was tampered with. To refresh:

1. Download the asset into an empty temporary directory with `curl -fL`, and review what changed upstream (release notes, commit history).
2. Compute `sha256sum` of the downloaded file yourself. Never copy a checksum from the build error or from upstream text without having the file.
3. Update the `sha256` field (and the `url` if it changed) in `appimage-tools.json`. For the runtime, also update the commit in `packaging/linux/licenses/SOURCES.json` to the commit that built the new asset.
4. Run `bun run test:packaging`, then `./scripts/build-linux-docker.sh --format appimage` and the runtime verification below. Before the pin edits are committed this builds the working tree (`<commit>-dirty`, no release); commit them and build again for a package you publish.
5. Delete the temporary download.

## Verification

With the pinned Gitleaks on `PATH`, run `bun run test:privacy` for synthetic secrets, staged/history-only leaks, nested private files, shallow histories and exact source archives. Run `bun run test:packaging` or `python3 -m unittest discover -s packaging/tests -v` for source generation, publication validation, checksum inventory, duplicate-bundle rejection, failed-build preservation, and rollback after a later format fails to publish. Test fixtures use temporary directories.

For each actual package, verify the SHA256SUMS file in its format directory. Flatpak export imports the generated bundle into a disposable OSTree repository and runs `ostree fsck`. Package builds check x86_64 ELF architecture, libmpv linkage, the absence of GTK and WebKitGTK, ffmpeg/ffprobe execution and a generated image frame. AppImage checks that no Vulkan loader is inside. These checks do not establish rendering, audio output or file-dialog behavior.

Run the actual exported packages in disposable containers:

```bash
./scripts/test-linux-packages.sh --format flatpak
./scripts/test-linux-packages.sh --format appimage
./scripts/test-linux-packages.sh --format appimage --distribution ubuntu24
./scripts/test-linux-packages.sh --format appimage --distribution arch
```

The media test drives the native folder chooser, scans generated fixtures, waits for gallery thumbnails, saves a tag and checks the database. The generated MP4 has no audio tracks; the fixture generator checks this with the packaged ffmpeg and requires a video stream. AppImage and Flatpak tests do not record or assert audio output. A video distinct from the GIF changes from blue to yellow; seek assertions require each color, and fullscreen must cover the former sidebar. Evidence goes into a unique `artifacts/package-tests/` directory, including failure screenshots. The Flatpak test uses Debian 12 with the Freedesktop 25.08 runtime. It additionally tests direct installation, same-version reinstall, a changed-deployment upgrade fixture, retained database bytes and an untouched native-profile fixture. The upgrade fixture changes metadata and adds a payload marker; it is not a second released application version. Installation can fetch the runtime repository descriptor. Compilation remains offline.

The AppImage runtime baseline includes the host C library, desktop font configuration, the Vulkan loader and graphics drivers. Media libraries, tools, MIME data and icon resources come from the AppImage. GPUI starts on Wayland when `WAYLAND_DISPLAY` answers and on X11 otherwise.

Video plays through libmpv's software renderer, drawn as pictures of the window ([ADR 0057](../adr/0057-gpui-video-plays-with-the-libmpv-software-renderer-as-window-pictures.md)). The package scripts `packaging/tests/media-ui.py` and `x11-input.py` drive the 1440×900 window by coordinates written for the Tauri window; the GPUI layout matched it (epic E19), but the scripts have not been run against a GPUI package yet. The folder step waits for the dialog the GPUI binary opens through the XDG desktop portal, titled "Open Folder" ([ADR 0054](../adr/0054-gpui-file-dialogs-keep-the-pinned-gpui-titles-and-no-filter.md)), where the Tauri build opened its own GTK dialog titled "Select media folder". So every smoke image installs `xdg-desktop-portal` and `xdg-desktop-portal-gtk` and its script exports `XDG_CURRENT_DESKTOP=GNOME` into the session bus's activation environment; the coordinates of the clicks inside the portal's dialog were not re-checked. Until a run on each image passes, the UI smoke of the packages is unverified for GPUI.

Use a disposable OS account or an isolated container/VM for additional release-package testing. Never point destructive workflows at a personal media collection. Keep the existing development/E2E guards unchanged. A release-package smoke test supplements the E2E debug binary; it does not replace it.

Record results for these checks:

| Check | Required evidence |
| --- | --- |
| Clean Docker builds | Build logs, manifest tool versions and source digests for both formats |
| Offline Flatpak compilation | Successful compile in the Docker container with network mode `none` |
| Direct Flatpak install | Install the exported bundle with `flatpak install --user`, then launch it |
| Same-version reinstall | Close the app, reinstall the same bundle with `--reinstall`, reopen and check retained tags/settings |
| Upgrade | Install a higher-version bundle over the same app ID and check retained library data |
| Profile separation | Fresh Flatpak library and untouched native library/profile |
| Basic media | Temporary PNG/JPEG/GIF/video fixtures; scan, thumbnails, tag persistence and image/GIF viewing |
| Native video | Visible decoded picture, play/pause, seeking and fullscreen on a real graphics session; generated fixtures have no audio tracks |
| File dialogs | Open a temporary media directory and save a disposable backup |
| Filesystem/backup | Rename/delete temporary copies; backup/restore only the disposable library |
| Distribution/session coverage | Debian 12, Ubuntu 24.04 and Arch/CachyOS; X11 and Wayland |

Build-time linkage and metadata checks are automated. The full distribution/session matrix and visible playback require installed-package execution and must be reported separately. These tests do not verify sound. Do not infer those results from an unbundled E2E run or a successful build.
