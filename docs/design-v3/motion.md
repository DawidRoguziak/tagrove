# Crisp Tactile Motion System

> **Core Principle:** Motion in Tagrove should **never draw attention to itself**. Its job is to eliminate harsh visual jumps, preserve spatial orientation when panels appear, and make every click feel physically responsive.

---

## 1. Motion Budget & Timing Tokens

Because GPUI redraws the whole window on every animated frame, all UI animations are **short, finite, and event-driven** — never ambient loops (except active loading spinners).

| Token | Duration | Easing | Use Cases |
| --- | --- | --- | --- |
| `instant` | `0ms` | — | Keyboard grid navigation, rapid next/prev media switching inside Lightbox, text typing, reduced-motion fallback |
| `micro` | `80ms` | `ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`) | Hover background/border transitions, button press feedback, tile overlay reveal, tooltip fade |
| `snappy` | `110ms` | `ease-out` / `ease-in` | Switch thumb glide, segmented control active-tab slide, exit fades (popovers, modals, bulk dock), tag chip add/remove |
| `panel` | `150ms` | `ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`) | Modal enter, popover/dropdown open, Bulk Dock slide up, Lightbox Inspector sidebar slide |
| `lightbox` | `90ms` | `ease-out` | Lightbox backdrop & stage enter (`90ms`) and exit (`70ms`) — instant feel for fast photo browsing |
| `spinner` | `750ms` | `linear` (infinite) | Active loading spinner only (never rendered while idle) |

---

## 2. Choreography Reference (Per Component)

| Interaction | Property Animated | Enter | Exit | Notes |
| --- | --- | --- | --- | --- |
| **Button hover** | `bg`, `border-color`, `color` | `80ms` out | `80ms` out | Subtle lift in contrast; no layout shift |
| **Button press (`:active`)** | `bg` darken + optional `scale(0.985)` (HTML) / `1px` y-nudge or tint (GPUI) | `60ms` out | `80ms` out | Tactile click confirmation |
| **Switch toggle** | Thumb `translateX(0 → 16px)` + track `bg` | `110ms` out | `110ms` out | Crisp glide, zero bounce |
| **Segmented control** | Active indicator pill `translateX` + `width` | `110ms` out | — | Tracks active tab cleanly across `All / Images / GIF / Video` |
| **Gallery tile hover** | Top-right action overlay `opacity(0 → 1)`, subtle border tint | `80ms` out | `80ms` out | **Never scale/shift tile layout** — prevents visual jitter while scanning thousands of photos |
| **Gallery tile selection** | `2px` accent ring + checkbox fill `opacity` / crisp check | `90ms` out | `80ms` out | Instant legibility during rapid Shift/Ctrl selection |
| **Search autocomplete / Tag List popover** | `opacity(0 → 1)` + `translateY(-4px → 0)` | `130ms` out | `90ms` in | Anchored directly below trigger |
| **Bulk Dock (Selection Mode)** | `opacity(0 → 1)` + `translateY(+12px → 0)` | `150ms` out | `110ms` in | Slides gently from bottom edge without shifting grid scroll |
| **Lightbox Open / Close** | Scrim `opacity(0 → 1)`, media `opacity(0 → 1)` + `scale(0.985 → 1)` | `90ms` out | `70ms` in | Fast enough that Arrow-key / Enter browsing feels instantaneous |
| **Lightbox Prev / Next photo** | **None (`0ms`)** | `0ms` | `0ms` | Switching photos must NEVER lag behind rapid key repeats |
| **Lightbox Inspector Sidebar** | `width` / `translateX(+16px → 0)` + `opacity(0 → 1)` | `150ms` out | `110ms` in | Smooth reveal beside media stage |
| **Lightbox Delete Popover** | Anchored above `🗑` button: `opacity(0 → 1)` + `translateY(+4px → 0)` | `150ms` out | `110ms` in | Replaces center modal / inline footer dialog |
| **Lightbox Information Accordion** | Height expand + chevron `rotate(0 → 180deg)` | `150ms` out | `110ms` in | Collapsed by default at sidebar foot |
| **Lightbox Floating Controls** | `opacity(0 → 1)` on pointer activity; fade out after idle | `120ms` out | `180ms` in | Quiet darkroom view during media inspection |
| **Modal / Dialog** | Scrim `opacity(0 → 1)`, dialog `opacity(0 → 1)` + `translateY(+6px → 0)` | `150ms` out | `110ms` in | Replaces heavy zoom with subtle desktop elevation |
| **Settings Page Switch** | Content cross-reveal `opacity(0.6 → 1)` + `translateY(+3px → 0)` | `110ms` out | — | Scroll resets to top immediately; subtle settle without sluggishness |
| **Toast / Alert banner** | `opacity(0 → 1)` + `translateY(+8px → 0)` | `140ms` out | `100ms` in | Non-blocking bottom-right / bottom-center notice |

---

## 3. Rules & Anti-Patterns

- **Never block input during an animation.** Clicking a button mid-fade or pressing `Escape` while a modal is opening immediately triggers the next state.
- **Never animate grid reflow.** Resizing tiles with the Tile Size slider or filtering results updates layout directly without animating hundreds of tile positions.
- **Never use spring overshoot (`cubic-bezier(..., >1.0)`).** Bouncy motion feels playful/mobile and clashes with Precision Studio.
- **Always support Reduced Motion.** When `reduced_motion` is enabled (user preference or OS setting), every non-spinner duration collapses to `0ms` (instant state transitions, spinners remain visible or show static progress).

---

## 4. GPUI Implementation Contract

1. **Primitives:** Use GPUI's `AnimationExt::with_animation` with `Duration::from_millis(...)` and cubic-bezier easing (`media_tagger_client::theme::CubicBezier`) interpolating `opacity`, `Rgba::mix_srgb`, or `px(...)` offsets.
2. **State-owned transitions:** Store transition triggers/epochs in view-local state (e.g., `ModalState`, `SwitchAnim`, `SegmentedIndicatorState`, `DockState`), never in `media_tagger_core`.
3. **E2E determinism (`control::hooks::busy_for`):**
   - Any animation that changes visible structure as the end of a user action (modal open/close, bulk dock enter/exit, popover open/close, lightbox open/close, sidebar toggle) **must** call `control::hooks::busy_for(Busy::Animation, duration)` when started so `gpui:control` waits until settled.
   - Pure pointer-hover feedback (`80ms`) and resting fades (lightbox idle control fade) do **not** call `busy_for`.
4. **Whole-window repaint discipline:** Animations stop scheduling frames the instant `t == 1.0`. Idle views schedule zero animation frames.
