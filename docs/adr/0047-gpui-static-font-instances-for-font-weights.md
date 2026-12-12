# 0047: The GPUI interface draws font weights with static instances of the bundled fonts

- Status: Accepted; its choice of Inter was superseded by [0071](0071-design-v2-visual-system.md) (Plus Jakarta Sans and Sora) and returned to Inter under [0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md) (five static instances: Inter at 500, 600 and 700, JetBrains Mono at 500 and 600); its `bun run gpui:fonts:check` and `test:gpui-tools` are `cargo xtask gpui:fonts:check` and `cargo xtask test:tools` since [0082](0082-developer-tooling-in-rust-cargo-xtask.md)
- Date: 2026-11-25
- Areas: GPUI adapter, fonts, licences
- Related: [GPUI interface](../frontend/gpui-architecture.md#traps-of-the-pinned-gpui), [setup and build](../development/setup-and-build.md#the-gpui-adapter), [linux packaging](../development/linux-packaging.md#licenses-and-corresponding-sources), [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md), [ADR 0071](0071-design-v2-visual-system.md) (superseded v2 families), [ADR 0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md) (design v3 return to Inter)
## Context

The Tauri interface draws Inter and JetBrains Mono from two variable files in `public/fonts/`, and its stylesheet uses the weights 400, 500, 600, 650 and 700. The GPUI interface registers the same two files (`src-gpui/crates/media_tagger_gpui/src/ui/fonts.rs`).

The GPUI commit pinned in `src-gpui/Cargo.toml` loads every face with a fixed weight and never sets a variation axis (`crates/gpui_wgpu/src/cosmic_text_system.rs` lines 412 and 577 of that commit: `get_font(database_id, cosmic_text::Weight::NORMAL)` and `get_font(id, cosmic_text::Weight::NORMAL)`), and it takes a face's weight from its `OS/2` table, which says 400 for both files. A variable font is therefore one face of weight 400. With no other Inter on the machine every weight was drawn as 400: the heading "No folders attached" at 24 px measured 224.11 px for the weights 400, 600, 650 and 700. On a machine with static Inter faces installed the weights 500, 600 and 700 came from those and 650 was drawn as 700, so the look depended on the system. The main branch of Zed had the same two lines on 2026-11-25.

Among the faces of one family GPUI picks by CSS weight matching, an exact weight first (`find_best_match` of the same file; on Linux the `font-kit` implementation), and cosmic-text then shapes with the weight of the face that was picked. Separate static faces are therefore chosen exactly.

## Options considered

1. **Static instances of the same two fonts as assets of the GPUI adapter.** The same design as the Tauri interface at every weight; costs 1.6 MB and a generator that has to be run again when a source font is replaced.
2. **Another typeface that ships static files.** No generator, but the two interfaces would differ in every text, against parity of tokens and content, and the Tauri interface is the reference.
3. **Wait for a GPUI that applies variation axes.** Nothing to maintain, but the main branch has the same code and no date; the weights are the most visible difference of the port until then.
4. **Rely on an Inter installed on the system.** It is not there on most machines and in no package, its version is not ours, and no static Inter has a face for 650.
5. **Patch GPUI.** Against [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md): GPUI comes from the Zed repository at one pinned commit, and `bun run gpui:lock-parity` refuses another source.
6. **Put the instances into `public/fonts/`.** One folder for all fonts, but Vite copies that folder into the Tauri bundle, which needs none of them.

## Decision

Option 1.

- `scripts/gpui-font-instances.py` cuts six static TrueType files with `fontTools.varLib.instancer`: Inter at 500, 600, 650 and 700, JetBrains Mono at 500 and 600. These are the weights of the typography tokens (`media_tagger_client/src/theme/tokens.rs`) and the two weights mono text is set in (chips; the dock's counter and the labels of the file details). The `wght` axis is pinned at the weight and every other axis at its default; for Inter that is optical size 14, the instance the variable file is drawn in at 400.
- Each instance has names of its own (subfamily, full name, PostScript name, unique ID), the weight class of its weight and the matching style bits. The typographic family stays "Inter" or "JetBrains Mono", the name the text system files a face under. Both fonts are under the SIL Open Font License 1.1 and declare no Reserved Font Name, so a modified version may keep the family name.
- The files live in `src-gpui/crates/media_tagger_gpui/assets/fonts/` with copies of both licence notices, a README and `instances.json` (the checksums of the sources and of the instances, and the fontTools version). They are not under `public/`.
- `ui::fonts::register` registers the two variable files, which remain the faces of weight 400, and the instances (`STATIC_FACES`).
- Letter spacing is not part of this decision: the pinned GPUI has none, and it stays a documented limitation.

## Consequences

- Every weight is drawn at its real weight without an Inter or JetBrains Mono on the system. `tests/fonts.rs` of the adapter proves it in a process whose fontconfig names one empty directory: each weight resolves to a face of its own with the advance widths of its file, the heading grows wider with the weight and the glyphs heavier.
- The binary and the repository grow by 1.6 MB.
- The instances follow the sources. `bun run gpui:fonts:check` (run by `bun run test:gpui-tools`, part of `bun run quality`) compares the sources and the instances with the checksums of `instances.json` and, with the recorded fontTools version, builds every instance again and compares the bytes. After replacing a file in `public/fonts/` run `bun run gpui:fonts`. With another fontTools version the bytes may differ; building again then replaces all six files and the record.
- A weight the interface starts to use needs an instance, an entry in `STATIC_FACES` and in the script. Without one GPUI draws the nearest face. A unit test of `ui/fonts.rs` requires a face for every weight token, and another one that the registered faces are the instances of `instances.json`.
- Inter's optical size stays at 14 for every text size. The ink of the 24 px heading in the Tauri capture (221 px with its letter spacing, 227 px in GPUI without) fits size 14 rather than 24, so the webview does not seem to choose a larger optical size for headings; this was estimated from widths, not read from WebKit.
- A face of the same family and weight that is installed on the system is still found before the bundled one, because the text system lists system fonts first. That was so for weight 400 before this decision. Where it matters (another Inter version installed), the bundled fonts would need family names of their own; that is left to the cutover (E22).
- On a bump of the pinned Zed commit, read the two lines named above. When GPUI sets the weight axis of a variable font, the instances can be removed by a new ADR.
