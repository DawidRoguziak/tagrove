# Bundled fonts

The interface loads these TrueType fonts from the binary, without network requests: `src/ui/fonts.rs` of this crate builds them in with `include_bytes!`. Design System v3.1 (Precision Studio, [ADR 0085](../../../../../docs/adr/0085-design-v3-precision-studio-tokens-inter-and-motion.md)) sets the interface and headings in Inter, and paths, dimensions, counts and shortcuts in JetBrains Mono (`docs/design/tokens.yaml`).

## Variable sources

- `Inter.ttf`: Inter, normal, weights 100–900 (`opsz` 14–32, default 14; 2048 units per em), downloaded from `https://raw.githubusercontent.com/google/fonts/main/ofl/inter/Inter%5Bopsz,wght%5D.ttf` on 2026-09-12. Licence in `Inter-OFL.txt`.
- `JetBrainsMono.ttf`: JetBrains Mono, normal, weights 100–800 (single `wght` axis; 1000 units per em), downloaded from `https://raw.githubusercontent.com/google/fonts/main/ofl/jetbrainsmono/JetBrainsMono%5Bwght%5D.ttf` on 2026-09-12. Licence in `JetBrainsMono-OFL.txt`.

Each source has its default instance at weight 400. The full fonts retain their supplied character coverage; the interface keeps Noto and platform fallbacks for other scripts. To update one, replace the font and its licence together, run `cargo xtask gpui:fonts` and check both modes of every palette.

## Static instances

The GPUI commit pinned in `src-gpui/Cargo.toml` draws a variable font in its default instance only (weight 400 for both sources). Every other weight the interface uses is one of the static TrueType files below, cut out of the variable fonts above ([ADR 0047](../../../../../docs/adr/0047-gpui-static-font-instances-for-font-weights.md)). They are registered next to the variable files, which stay the faces of weight 400.

| File | Source | Family | Weight | Style | PostScript name |
| --- | --- | --- | --- | --- | --- |
| `Inter-500.ttf` | `Inter.ttf` | Inter | 500 | Medium | `Inter-Medium` |
| `Inter-600.ttf` | `Inter.ttf` | Inter | 600 | SemiBold | `Inter-SemiBold` |
| `Inter-700.ttf` | `Inter.ttf` | Inter | 700 | Bold | `Inter-Bold` |
| `JetBrainsMono-500.ttf` | `JetBrainsMono.ttf` | JetBrains Mono | 500 | Medium | `JetBrainsMono-Medium` |
| `JetBrainsMono-600.ttf` | `JetBrainsMono.ttf` | JetBrains Mono | 600 | SemiBold | `JetBrainsMono-SemiBold` |

Each file is the source with the `wght` axis pinned at its weight and every other axis at its default (Inter: optical size 14), with names, weight class and style bits of its own. Glyphs, features and character coverage are those of the source.

## Building them again

```bash
cargo xtask gpui:fonts          # python3 scripts/gpui-font-instances.py: writes the five files and instances.json
cargo xtask gpui:fonts:check    # compares, writes nothing; the generator's tests run in cargo xtask test:tools
```

The generator needs fontTools (`fontTools.varLib.instancer`); the committed files were built with the version `instances.json` records. That file also holds the SHA-256 of both sources and of every instance, so the check notices a replaced source or a stale instance without fontTools. Run the generator after replacing a variable font, and when the interface starts using another weight (add it to `INSTANCES` in the script and to `STATIC_FACES` in `src/ui/fonts.rs`). Do not edit the files by hand.

## Licence

Both fonts are under the SIL Open Font License 1.1: `Inter-OFL.txt` and `JetBrainsMono-OFL.txt` (one notice per font, for the variable source and its instances). Neither declares a Reserved Font Name, so these modified versions keep the family names. They remain under the same licence and must be distributed with these notices.
