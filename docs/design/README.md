# Design System (Precision Studio v3.1)

The visual design tokens of Tagrove since [ADR 0085](../adr/0085-design-v3-precision-studio-tokens-inter-and-motion.md) (superseding Design v2, [ADR 0071](../adr/0071-design-v2-visual-system.md)).

| File | Role |
| --- | --- |
| `tokens.yaml` | **Canonical.** Single Design System v3.1 token specification covering all 8 themes (`Indigo`, `Primer`, `Obsidian`, `Teal Coral` × `Light`/`Dark`), structured shadows (`sm`, `md`, `lg`), radii (`4/6/8/12/9999 px`), spacing, layout, control heights, tag-chip heights, typography scale, and motion tokens. Verified directly by `media_tagger_client/src/theme/design_yaml_tests.rs`, so token values change here and in `media_tagger_client/src/theme/tokens.rs` together. |
| `logo-{indigo,primer,obsidian,teal-coral}.svg` | The logo of each palette; copied into `media_tagger_gpui/assets/logo/`. |
| `mockups/*.html` | Legacy v2 illustrations only (retained until Stage 8 cleanup); pictures are left empty and paths are synthetic. |

The controls of the application are drawn by `media_tagger_client/src/controls/` and `media_tagger_gpui/src/ui/`, and the `kit` board (`--scenario kit`) renders them in every palette and mode. Where a mockup and the application differ, code and `tokens.yaml` win.
