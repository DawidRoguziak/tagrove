# 0090: The window's shadow fades out inside its margin

- Status: Accepted; partially supersedes [0070](0070-gpui-floating-header-and-rounded-window.md) (the window's shadow)
- Date: 2026-12-17
- Areas: interface (window frame), design tokens
- Related: [GPUI architecture](../frontend/gpui-architecture.md), [design tokens](../design/tokens.yaml), [ADR 0070](0070-gpui-floating-header-and-rounded-window.md), [ADR 0085](0085-design-v3-precision-studio-tokens-inter-and-motion.md)

## Context

A free floating window is rounded and draws its own shadow inside a transparent margin of its surface, `CLIENT_INSET` = 10 px (ADR 0070). The shell gave the window's box the `shadows.md` of the theme, which is sized for popovers: in the dark themes black at 45 % alpha (55 % in Obsidian), blur 28 and 10 px down. Read as the Gaussian's sigma (the stricter of the two readings; CSS takes blur as twice the sigma), that shadow reaches far past the margin, and the surface's edge cut it off while it was still about a third as dark as at the window's outline. On a desktop the cut showed as a dark band ending in a hard line around the window: a second outline outside the 1 px `border_default` one.

## Options considered

1. **A wider margin.** Room for `md` would need some 40 to 90 px of transparent surface on every side, which the window manager counts as part of the window (placement, snapping, the area that takes the pointer) and the resize grips would have to cover. Rejected.
2. **Keep `md`, drop the offset.** The blur alone still reaches past 10 px. Rejected.
3. **A shadow of its own for the window that fits the margin, as Zed's (sigma 5, no offset).** Chosen.

## Decision

`Shadows` has a fourth slot, `window` (`shadows.window` in `docs/design/tokens.yaml`, checked against the Rust constants by `theme/design_yaml_tests.rs`), and the shell draws the rounded window with it instead of `md`. Every theme has two layers: `0 2 4` (x, y, blur) at 14 % alpha in the light themes (the palette's shadow ink), 40 % in the dark themes and 45 % in Obsidian dark, and a `0 0 1` contact layer (8 %, 30 %, 35 %). A layer's offset plus spread plus twice its blur is at most `CLIENT_INSET`, so less than 3 % of its alpha is left where the surface ends; `window_chrome::tests::the_window_shadow_fades_out_inside_the_shadow_margin` checks it for every theme.

## Consequences

- No hard line around a rounded window; the shadow is tighter than a popover's.
- A new window shadow, or a smaller `CLIENT_INSET`, has to pass the test above.
- Only a real desktop with a compositor shows the shadow; the window driver's Xvfb draws the window square (ADR 0070), so the look is a manual check (`testing.md`, "Manual checks on a real desktop").
