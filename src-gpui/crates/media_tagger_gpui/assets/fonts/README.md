# Bundled fonts

The interface loads these TrueType fonts from the binary, without network requests: `src/ui/fonts.rs` of this crate builds them in with `include_bytes!`. Design v2 sets the interface in Plus Jakarta Sans, headings and the product name in Sora, and paths, dimensions, counts and shortcuts in JetBrains Mono (`docs/design/`, plan new-design-v2, D7).

## Variable sources

- `PlusJakartaSans.ttf`: Plus Jakarta Sans, normal, weights 200–800, downloaded from `https://raw.githubusercontent.com/google/fonts/4662aa00aa3cbe69de11428b65ead922c2ab9683/ofl/plusjakartasans/PlusJakartaSans%5Bwght%5D.ttf`. Licence in `PlusJakartaSans-OFL.txt` (`ofl/plusjakartasans/OFL.txt` of the same commit).
- `Sora.ttf`: Sora, normal, weights 100–800, downloaded from `https://raw.githubusercontent.com/google/fonts/4662aa00aa3cbe69de11428b65ead922c2ab9683/ofl/sora/Sora%5Bwght%5D.ttf`. Licence in `Sora-OFL.txt` (`ofl/sora/OFL.txt` of the same commit).
- `JetBrainsMono.ttf`: JetBrains Mono, normal, weights 100–800, downloaded from `https://raw.githubusercontent.com/google/fonts/main/ofl/jetbrainsmono/JetBrainsMono%5Bwght%5D.ttf` on 2026-09-12. Licence in `JetBrainsMono-OFL.txt`.

Plus Jakarta Sans and Sora were retrieved on 2026-12-04 from commit `4662aa00aa3cbe69de11428b65ead922c2ab9683` of `google/fonts`. Each source has a single `wght` axis with its default instance at 400 and 1000 units per em. The full fonts retain their supplied character coverage; the interface keeps Noto and platform fallbacks for other scripts. To update one, replace the font and its licence together, run `cargo xtask gpui:fonts` and check both modes of every palette.

## Static instances

The GPUI commit pinned in `src-gpui/Cargo.toml` draws a variable font in its default instance only (weight 400 for all three sources). Every other weight the interface uses is one of the static TrueType files below, cut out of the variable fonts above ([ADR 0047](../../../../../docs/adr/0047-gpui-static-font-instances-for-font-weights.md)). They are registered next to the variable files, which stay the faces of weight 400.

| File | Source | Family | Weight | Style | PostScript name |
| --- | --- | --- | --- | --- | --- |
| `PlusJakartaSans-500.ttf` | `PlusJakartaSans.ttf` | Plus Jakarta Sans | 500 | Medium | `PlusJakartaSans-Medium` |
| `PlusJakartaSans-600.ttf` | `PlusJakartaSans.ttf` | Plus Jakarta Sans | 600 | SemiBold | `PlusJakartaSans-SemiBold` |
| `PlusJakartaSans-700.ttf` | `PlusJakartaSans.ttf` | Plus Jakarta Sans | 700 | Bold | `PlusJakartaSans-Bold` |
| `Sora-600.ttf` | `Sora.ttf` | Sora | 600 | SemiBold | `Sora-SemiBold` |
| `JetBrainsMono-500.ttf` | `JetBrainsMono.ttf` | JetBrains Mono | 500 | Medium | `JetBrainsMono-Medium` |
| `JetBrainsMono-600.ttf` | `JetBrainsMono.ttf` | JetBrains Mono | 600 | SemiBold | `JetBrainsMono-SemiBold` |

Each file is the source with the `wght` axis pinned at its weight, with names, weight class and style bits of its own. Glyphs, features and character coverage are those of the source.

## Building them again

```bash
cargo xtask gpui:fonts          # python3 scripts/gpui-font-instances.py: writes the six files, the licences and instances.json
cargo xtask gpui:fonts:check    # compares, writes nothing; the generator's tests run in cargo xtask test:tools
```

The generator needs fontTools (`fontTools.varLib.instancer`); the committed files were built with the version `instances.json` records. That file also holds the SHA-256 of every source and of every instance, so the check notices a replaced source or a stale instance without fontTools. Run the generator after replacing a variable font, and when the interface starts using another weight (add it to `INSTANCES` in the script and to `STATIC_FACES` in `src/ui/fonts.rs`). Do not edit the files by hand.

## Licence

All three fonts are under the SIL Open Font License 1.1: `PlusJakartaSans-OFL.txt`, `Sora-OFL.txt` and `JetBrainsMono-OFL.txt` (one notice per font, for the variable source and its instances). None declares a Reserved Font Name, so these modified versions keep the family names. They remain under the same licence and must be distributed with these notices.
