# Design v2

The visual design of Tagrove since the design v2 plan (new-design-v2, removed, in git history).

| File | Role |
| --- | --- |
| `design-system-{indigo,primer,obsidian,teal-coral}.md` | **Canonical.** The four palettes (light and dark YAML blocks), typography, spacing, radii and motion. The client's token test reads the colour YAML of each file, so a palette changes here and in `media_tagger_client/src/theme/tokens.rs` together. |
| `logo-{indigo,primer,obsidian,teal-coral}.svg` | The logo of each palette; the application copies them to `media_tagger_gpui/assets/logo/`. |
| `mockups/*.html` | Illustration only: gallery (light and dark, per palette), media detail and settings. They load Tailwind and Google Fonts from a CDN; pictures are left empty and paths are synthetic. |

The "Components" section of each design-system file names sticker sheets in `components/` that were never part of this folder. The controls of the application are drawn by `media_tagger_client/src/controls/` and `media_tagger_gpui/src/ui/`, and the `kit` board shows them in every palette.

Where a mockup and the application differ in behaviour, the application wins; the mockups fix values (colours, measures, type, radii), not behaviour.
