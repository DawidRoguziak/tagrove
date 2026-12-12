# 0085: Design v3: Precision Studio tokens, Inter, motion preference and UI transition quiescence

- Status: Accepted
- Date: 2026-12-12
- Areas: GPUI interface, theme, preferences, fonts, motion, E2E control surface
- Related: [gpui-architecture.md](../frontend/gpui-architecture.md), [testing.md](../development/testing.md), [tokens.yaml](../design/tokens.yaml), [ADR 0047](0047-gpui-static-font-instances-for-font-weights.md), [ADR 0063](0063-gpui-e2e-control-surface-facts-locate-and-dialog-answers.md), [ADR 0070](0070-gpui-floating-header-and-rounded-window.md), [ADR 0071](0071-design-v2-visual-system.md)

## Context

Design v2 ([ADR 0071](0071-design-v2-visual-system.md)) introduced four palettes in Light and Dark modes using Material-3 colour roles (`primary`, `surface_container_*`, `outline_variant`, …) split across four Markdown design-system documents (`docs/design/design-system-*.md`), rendered in Plus Jakarta Sans with Sora headings, and offered no user-level motion override beyond the OS reduced-motion setting.

Design v3 ("Precision Studio") replaces that visual language with a calmer, high-contrast studio palette and structured elevation, motion, and typography tokens:

- A single canonical YAML source (`docs/design/tokens.yaml`) holding all 8 themes (`4 palettes × Light/Dark`), structured shadows (`sm`, `md`, `lg`), tighter radii (`4/6/8/12/9999 px`), explicit spacing/layout/control-height/tag-chip-height scales, a 10-step type scale (`page_title` through `mono_sm`), and a full motion token set (durations, delays, easings, distances).
- Dedicated studio roles: explicit surface ladder (`bg_canvas`, `bg_sidebar`, `bg_input`, `bg_surface`, `bg_elevated`, `bg_hover`, `bg_active`), 3-tier borders (`border_subtle`, `border_default`, `border_strong`), AAA/AA text ladder (`text_primary`, `text_secondary`, `text_muted`), accent/favorite/semantic/danger fills and subtle tints (`*-subtle`, `*-border`, `accent_text`, `danger_solid`, `on_accent`, `on_danger`), tooltip/scrim/inset-shine tokens, and dark-stage lightbox roles (`stage_*`).
- Inter (static weights 400/500/600/700, replacing Plus Jakarta Sans and Sora, which are cut over in Stage 1b) paired with JetBrains Mono (400/500/600).
- An explicit user motion preference (`system | reduce | full`) in `ui-preferences.json` and an E2E probe quiescence signal (`Busy::UiTransition`) so automated checks wait out active UI transitions deterministically.

## Options considered

1. **Maintain an M3-to-v3 compatibility shim on `ColorRoles`.** Allows incremental renaming per view, but leaves two parallel role vocabularies in `media_tagger_client` and `media_tagger_gpui`, risks silent semantic mismatches (for example `surface_container_*` vs `bg_surface`/`bg_elevated`/`bg_hover`, or `error` vs `danger`/`danger_solid`), and requires a second cleanup pass. Rejected: cut over `ColorRoles`, `Shadows`, `RADII`, `MOTION`, and `TYPOGRAPHY` in one clean step.
2. **Keep four separate Markdown design files alongside `tokens.yaml`.** Duplicates every palette and scale token and invites drift. Rejected: promote `docs/design/tokens.yaml` as the single canonical source and delete the four v2 `docs/design/design-system-*.md` files.
3. **Keep raw `cx.reduce_motion()` at every call site.** Cannot honor an explicit user override (`Reduce` or `Full` regardless of OS setting) and scatters preference reads across views. Rejected: store `ActiveMotion(MotionPreference)` as a GPUI global synchronized from `Runtime`, and route all animation gates through `ui::motion::effective_reduce_motion(cx)`.

## Decision

- **Canonical token file & client model:** `docs/design/tokens.yaml` is the single canonical token specification. `media_tagger_client::theme` defines `Rgba::rgba(u32)` for 8-digit `#RRGGBBAA` literals alongside `Rgba::hex(u32)`, replaces `ColorRoles` with the v3.1 Precision Studio roles for all 8 themes (`Indigo`, `Primer`, `Obsidian`, `TealCoral` × `Light`/`Dark`), replaces `Shadows` with `{ sm, md, lg }` (`&'static [Shadow]`), removes v2 `island_fill()`, `island_shadow()`, and `favorite_ink()`, and updates `RADII`, `MOTION` (`durations`, `delays`, `easings`, `distances`), `TYPOGRAPHY`, `SPACING`, `LAYOUT`, `CONTROL_HEIGHTS`, and `TAG_CHIP_HEIGHTS`.
- **Verification invariants:** `theme/design_yaml_tests.rs` embeds `docs/design/tokens.yaml` via `include_str!` and checks every colour role (including 8-digit `#RRGGBBAA` alpha channels), shadow layer, radius, spacing, layout, control-height, tag-chip-height, typography scale, and motion value against Rust constants. The WCAG contrast test in `theme.rs` enforces AAA `>= 7.0:1` for `text_primary` on `bg_canvas` and `bg_surface`, and AA `>= 4.5:1` for `text_secondary`/`text_muted`, `on_accent` on `accent`/`accent_hover`, `on_danger` on `danger_solid`/`danger_solid_hover`, and composited pills (`accent_text`/`favorite`/`danger` on `*-subtle` over `bg_surface`) across all 8 themes.
- **Typography & fonts:** The v3.1 type scale (`page_title` 20/26 through `mono_sm` 11/15) is adopted immediately. Font asset replacement (Inter static 400/500/600/700 + JetBrains Mono 400/500/600, dropping Plus Jakarta Sans and Sora) lands in the immediately following font stage (Stage 1b), keeping `ui/fonts.rs` consistent with embedded font files in the interim; the static-instance bundling strategy of [ADR 0047](0047-gpui-static-font-instances-for-font-weights.md) stays unchanged.
- **Motion preference:** `media_tagger_client::prefs::MotionPreference` (`System`, `Reduce`, `Full`; default `System`) serializes additively under the `"motion"` key (`"system"`, `"reduce"`, `"full"`) in `ui-preferences.json`. Missing or unrecognized values fall back to `System`. `AppRuntime` stores and persists it via `RuntimeInput::SetMotionPreference` → `RuntimeEffect::SavePrefs`. `media_tagger_gpui::ui::motion` maintains the GPUI global `ActiveMotion` (updated on `Runtime::new` and `Runtime::publish`) and exposes `effective_reduce_motion(cx: &App) -> bool` (`Reduce => true`, `Full => false`, `System => cx.reduce_motion()`). Views and overlay primitives (`ui/modal.rs`, `views/lightbox.rs`, and subsequent animated views) check `effective_reduce_motion(cx)` rather than raw `cx.reduce_motion()`.
- **E2E probe contract:** `media_tagger_client::probe::Busy::UiTransition` serializes as `"ui-transition"` in `busy[]`, and `ModelFacts` includes `"motion"` (`"system" | "reduce" | "full"`), extending [ADR 0063](0063-gpui-e2e-control-surface-facts-locate-and-dialog-answers.md) additively.

## Consequences

- `docs/design/tokens.yaml` and `src-gpui/crates/media_tagger_client/src/theme/tokens.rs` must be updated together; `design_yaml_tests.rs` fails immediately on any mismatch.
- `docs/design/design-system-{indigo,primer,obsidian,teal-coral}.md` are removed; [ADR 0071](0071-design-v2-visual-system.md) is superseded.
- Existing `ui-preferences.json` files without `"motion"` load cleanly with `MotionPreference::System`; no database or profile migration is required.
- Subsequent design v3 stages build directly on these tokens and motion primitives: Stage 1b (Inter font assets and notices), Stage 2 (shared controls), Stage 3 (flat chrome & topbar), Stage 4 (gallery & bulk dock), Stage 5 (dark-stage lightbox), Stage 6 (settings & motion preference control), and Stage 7 (micro-motion & `Busy::UiTransition` wiring).
