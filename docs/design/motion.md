# Crisp Tactile Motion System (v3.1)

> **Core Principle:** Motion in Tagrove should **never draw attention to itself**. Its job is to eliminate harsh visual jumps, preserve spatial orientation when panels or disclosures open, make every interaction feel physically responsive, and stay invisible at rest.

---

## 1. Motion Budget, Durations & Delays

Because GPUI redraws the whole window on every animated frame, all UI animations are **short, finite, and event-driven** — never ambient loops (except active loading spinners and unloaded gallery skeleton pulses).

### Durations (`tokens.yaml` → `motion.durations`)

| Token | Duration | Easing | Use Cases |
| --- | --- | --- | --- |
| `instant` | `0ms` | — | Keyboard grid nav, rapid Lightbox prev/next media switching, live HSV/alpha/tile slider drag, live Tag Editor name typing, reduced-motion fallback |
| `press` | `60ms` | `ease-out` | Tactile button/icon press confirmation |
| `micro` | `80ms` | `ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`) | Hover background/border transitions, tile overlay reveal, discrete Tag Editor swatch color settle, focus ring settle |
| `tooltip-enter` / `tooltip-exit` | `90ms` / `70ms` | `ease-out` / `ease-in` | Smart tooltip reveal (`+3px` directional slide) and pointer-leave fade (`0ms` on click/key/wheel) |
| `lightbox-enter` / `lightbox-exit` | `90ms` / `70ms` | `ease-out` / `ease-in` | Lightbox scrim & stage open/close — instantaneous feel for rapid photo browsing |
| `snappy` | `110ms` | `ease-out` / `ease-in` | Switch thumb glide, `SegmentedControl` indicator slide, chevron rotation (`0° → 90°/180°`), exit fades (popovers, modals, bulk dock, sidebar, disclosures), settings page settle |
| `popover-enter` | `130ms` | `ease-out` | Search autocomplete, anchored Delete popover, Speed menu, dropdowns |
| `toast-enter` | `140ms` | `ease-out` | Non-blocking toast notice reveal |
| `panel` / `disclosure-enter` | `150ms` | `ease-out` | Modal enter, Bulk Dock expand/slide, Lightbox Inspector sidebar, **Tag Editor Basic → Advanced disclosure**, collapsible Information / Legal / Category drawers |
| `idle-reveal` / `idle-fade` | `120ms` / `180ms` | `ease-out` / `ease-in` | Lightbox darkroom floating chrome reveal on pointer move and fade after idle |
| `spinner` | `750ms` | `linear` (infinite) | Active loading spinner only (never rendered while idle) |

### Interaction Delays (`tokens.yaml` → `motion.delays`)

| Token | Delay | Purpose |
| --- | --- | --- |
| `tooltip-cold` | `450ms` | Initial pointer rest before the first tooltip appears (replaces sluggish 500ms OS default; prevents flashing while moving cursor across toolbars) |
| `tooltip-warm` | `100ms` | Rapid handoff when moving between adjacent tooltipped controls while the tooltip session is warm |
| `tooltip-cooldown` | `600ms` | Grace period after leaving a tooltipped control before the session cools back to `450ms` |
| `tooltip-focus` | `200ms` | Keyboard `:focus-visible` reveal delay so Tab-scanning stays calm |
| `lightbox-idle` | `3000ms` | Pointer inactivity in Lightbox darkroom before floating action rail & reopen/close pills fade (stage canvas has zero side arrows; paused while hovering the rail or while Delete popover is open; video bar never fades) |
| `long-press-preview` | `500ms` | Hold-to-preview gesture on a gallery tile while in Bulk Selection mode |

---

## 2. Choreography Reference (Per Component)

| Interaction | Property Animated | Enter | Exit | GPUI Equivalent & Notes |
| --- | --- | --- | --- | --- |
| **Button / Icon hover** | `bg`, `border-color`, `color` | `80ms` out | `80ms` out | `Rgba::mix_srgb` or direct hover style; zero layout shift |
| **Button press (`:active`)** | `bg` darken (`active` fill) + subtle `scale(0.985)` in HTML | `60ms` out | `80ms` out | **GPUI:** Use `bg-active` / `accent-hover` tint or `1px` inner vertical nudge (GPUI does not scale arbitrary flex containers cleanly) |
| **Switch toggle** | Thumb `translateX(0 → 16px)` + track `bg` | `110ms` out | `110ms` out | `with_animation` interpolating `left(px(2..18))` + `Rgba::mix_srgb` |
| **Segmented control** | Active indicator `left` + `width` | `110ms` out | — | `Highlight::Sliding` in `ui/segmented.rs` over `MOTION.durations.snappy` (`110ms ease-out`); `0ms` under reduced motion |
| **Smart Tooltip (cold)** | `opacity(0 → 1)` + `3px` directional offset away from anchor | `90ms` out (after `450ms`) | `70ms` in (leave) / `0ms` (press/key/wheel) | `opacity` + `top`/`left` `3px` offset; warm handoff swaps immediately (`0ms` slide) after `100ms` delay |
| **Live Tag Chip (Tag Editor header)** | Color/name/icon update in place | **`0ms`** (slider drag / typing) · **`80ms`** out (discrete swatch / category click) | — | **Never lag behind pointer drag or typing.** Optional `120ms` subtle accent pulse ring on `Ctrl+V` icon paste |
| **Tag Editor Basic → Advanced Disclosure** | Panel height + `opacity(0 → 1)`; chevron `0° → 90°` | `150ms` out | `110ms` in | **HTML:** CSS `grid-template-rows: 0fr → 1fr` + `opacity`. **GPUI:** `overflow_hidden` wrapper interpolating `max_h(px(0..measured))` (or instant mount + `150ms` opacity + `4px` y-slide) + `Transformation::rotate` on chevron SVG; triggers `busy_for` |
| **Gallery tile hover** | Top action overlay `opacity(0 → 1)`, border tint | `80ms` out | `80ms` out | **Never scale/shift tile layout** — prevents jitter while scanning thousands of `1:1` photos |
| **Gallery tile selection** | `2px` accent ring + checkbox fill `opacity` | `90ms` out | `80ms` out | Instant legibility during rapid Shift/Ctrl or marquee selection |
| **Search autocomplete / Speed menu / Popovers** | `opacity(0 → 1)` + `translateY(-4px → 0)` (or `+4px → 0` when opening upward) | `130ms` out | `90ms` in | Anchored directly to trigger edge; opaque `bg-elevated` so outer shadow works under `shadows_beneath` |
| **Bulk Dock (`0`-sel pill ↔ Full Dock, `Tags` ↔ `Group & order`, inline board)** | Outer box `width` + `height` (`overflow_hidden` over fixed target-width content) + non-interactive surface veil; outer card stays `opacity: 1.0` with `shadows.lg` on every frame | `150ms` out | `110ms` in | Positioned over grid (`bottom: 16px`, `max-width: 640px`), never shifts grid scroll; triggers `Busy::UiTransition` (`0ms` reduced motion, 0 idle frames) |
| **Lightbox Open / Close** | Scrim `opacity(0 → 1)`, stage `opacity(0 → 1)` | `90ms` out | `70ms` in | Fast enough that Arrow/Enter browsing feels immediate; stays mounted over `GalleryView` in `ShellView` |
| **Lightbox Prev / Next media** | **None (`0ms`)** | `0ms` | `0ms` | Switching photos/videos must NEVER lag behind rapid key repeats |
| **Lightbox Inspector Sidebar** | Docked (`>= 768px`): outer slot slides `328px ↔ 0px` at full opacity over a fixed `328px` inner panel; Narrow drawer (`< 768px`): `translateX` + `opacity(0 → 1)` | `150ms` out | `110ms` in | Registers `Busy::UiTransition` in both modes (`0ms` reduced motion, 0 idle frames); fixed inner width prevents mid-slide text reflow |
| **Lightbox Delete Popover** | Anchored above `🗑`: `opacity(0 → 1)` + `translateY(+4px → 0)` | `130ms` out | `90ms` in | Auto-focuses `"Yes"` input one frame after open (`UiLayers`); `0ms` dismiss if Lightbox closes |
| **Lightbox Floating Controls (Idle)** | `opacity(0 → 1)` on move; `opacity(1 → 0)` after `3000ms` idle | `120ms` out | `180ms` in | Paused while hovering rail or while Delete popover is open; video bar never fades |
| **Lightbox Information / About Legal Accordion** | Content reveal + chevron `0° → 90°` | `150ms` out | `110ms` in | Same shared Disclosure primitive as Tag Editor Advanced |
| **Modal / Dialog (Tag Editor, Tag List, Confirmations)** | Scrim `opacity(0 → 1)`, dialog `opacity(0 → 1)` + `translateY(+6px → 0)` | `150ms` out | `110ms` in | Closing modal becomes `inert` immediately (`UiLayers::fading_containers`) while fading out |
| **Settings Page Switch** | Content cross-reveal `opacity(0.6 → 1)` + `translateY(+3px → 0)` | `110ms` out | — | Scroll resets to top immediately; subtle settle without sluggishness |
| **Toast / Alert banner** | `opacity(0 → 1)` + `translateY(+8px → 0)` | `140ms` out | `100ms` in | Non-blocking bottom-right stack (max 3 visible) |

---

## 3. Rules & Anti-Patterns

- **Never block input during an animation.** Clicking a button mid-fade, pressing `Escape` while a modal is opening, or switching tabs mid-slide immediately interrupts and transitions to the next state.
- **Never animate grid reflow.** Resizing tiles with the Tile Size slider or filtering results updates the O(1) virtualized grid directly (`0ms`).
- **Never animate during continuous pointer drag.** Dragging the HSV color picker, Hue/Alpha sliders, Video seek bar, or Gallery Tile Size slider updates target state at `0ms` per pointer frame.
- **Never use spring overshoot (`cubic-bezier(..., >1.0)`).** Bouncy overshoot feels playful/mobile and clashes with Precision Studio.
- **Fade outer drop shadows with the surface in GPUI.** GPUI's `fs_shadow` paints outer shadows behind the entire element box, so a translucent fill keeps only its inset shadows (`ui::theme::shadows_beneath`). Opaque floating surfaces (tooltips, modals, popovers) that fade via `.opacity(..)` keep their outer shadows and scale their alpha by the opacity (`ui::theme::fading_shadows`), so the shadow ramps in and out with no snap at `opacity: 1.0`.
- **Always honor Reduced Motion.** Tagrove layers a user preference `MotionPreference { System, Reduce, Full }` (default `System`) on top of GPUI's built-in `cx.reduce_motion()` (`modal.rs`, `lightbox.rs`). When effective reduced motion is active, every non-spinner duration collapses to **`0ms`** (instant state transitions; loading spinners remain visible).

---

## 4. GPUI Implementation & E2E Determinism Contract

1. **Primitives:** Use GPUI's `AnimationExt::with_animation` with `Duration::from_millis(...)` and `media_tagger_client::theme::CubicBezier` (`ease_out` = `(0.16, 1.0, 0.3, 1.0)`, `ease_in` = `(0.4, 0.0, 1.0, 1.0)`) interpolating `opacity`, `Rgba::mix_srgb`, `px(...)` offsets, or `Transformation::rotate` (for chevrons & spinners).
2. **State-owned transitions:** Store transition epochs/generations and `ModalPresence`-style timelines in view-local entities (e.g., `ModalState`, `DisclosureState`, `SwitchAnim`, `SegmentedControl`, `DockState`), never in `media_tagger_core`.
3. **E2E determinism (`control::hooks::busy_for`) — CRITICAL `Busy` VARIANT RULE:**
   - **NEVER use `Busy::Animation` for UI transitions.** In `media_tagger_client::probe::Busy`, `Busy::Animation` is already owned by **GIF / animated WebP / APNG media decoding** (`Busy::Animation` in `probe.rs`).
   - Use **`Busy::ModalFade`** (existing, used by `ModalState` in `ui/modal.rs`) or introduce a dedicated **`Busy::UiTransition`** variant in `probe.rs` for structural UI transitions:
     - **Must call `busy_for`:** Modal open/close, Popover open/close (Delete confirm, Speed menu, Autocomplete), Bulk Dock enter/exit/expand, Lightbox open/close, Inspector sidebar toggle, Tag Editor Basic → Advanced disclosure toggle, Settings accordion toggle, toast and inline-alert enter/exit (`Alert::animated_slot`, Lightbox stage toasts), the search validation strip.
     - **Must NOT call `busy_for`:** Pure pointer-hover feedback (`80ms`), button press (`60ms`), discrete swatch color settle (`80ms`), Lightbox idle control fade (`180ms`), and tooltip fade (tooltip timing already has dedicated `Busy::TooltipDelay` via `hooks::tooltip_may_show` / `tooltip_cancelled`).
4. **Whole-window repaint discipline:** Finite animations stop scheduling frames the instant `t == 1.0`. Idle views schedule **zero** animation frames (verified by `gpui:control` idle stability tests).
