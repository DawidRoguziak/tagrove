# 0056: The GPUI interface decides when a focus ring shows with a rule of its own, kept per window, as WebKit's `:focus-visible`

- Status: Accepted
- Date: 2026-11-29
- Areas: GPUI port, keyboard and focus, controls
- Related: [GPUI architecture](../frontend/gpui-architecture.md#keyboard-and-focus), [keyboard and accessibility](../frontend/architecture-and-ui-conventions.md#keyboard-and-accessibility), [cutover plan](../plans/gpui-port/E22-cutover.md), [ADR 0037](0037-gpui-client-backend-port-and-model-convention.md), [ADR 0048](0048-gpui-text-field-caret-primary-selection-and-webkit-parity.md), [ADR 0049](0049-gpui-overlay-scrollbar-shared-primitive.md)

## Context

Every focus ring of the GPUI interface (nineteen places in the controls and the views) was drawn while its element had the focus and `Window::last_input_was_keyboard()` was true. The pinned GPUI sets that state to "mouse" on every pointer move and press (`crates/gpui/src/window.rs` of the pinned commit, lines 5875 to 5880), so a ring went as soon as the pointer moved. GPUI's own `focus_visible` style of an element reads the same state (`crates/gpui/src/elements/div.rs`, lines 3534 to 3538).

The Tauri interface draws its rings with `:focus-visible` (`src/styles.css`). WebKitGTK 2.54.3 decides it per focus and per key (`Element::focus`, `Element::setFocus`, `EventHandler::internalKeyEvent`):

- a key that is an interaction with the page gives the focused element the ring: one with no modifier held, or Shift (or Caps Lock) with a key that types text; a modifier alone or a shortcut with Control or Alt is none. It also records that the latest focus was not by a click;
- a focus moved by a press shows no ring; a focus that code moves shows one unless the latest focus was by a click (`wasLastFocusByClick`);
- a pointer move changes nothing; a press on a scrollbar leaves the focus, and its ring, where they are;
- a text field, a `contenteditable` and a `select` show the ring whenever they have the focus (`shouldAlwaysHaveFocusVisibleWhenFocused`).

The Tauri capture of `gallery-timeline-focus` shows the rail's ring after the pointer was moved; the GPUI scenario had to park the pointer before the first Tab.

## Options considered

1. **Keep `last_input_was_keyboard`.** Nothing to build; the ring goes on every pointer move, which a user of the keyboard who touches the mouse sees at once.
2. **Copy WebKit's per-element state.** A flag per focus handle and the trigger of every focus change. GPUI does not say why the focus moved, and a focus listener hears nothing in an inactive window (traps in the GPUI architecture page), so the trigger would be guessed in many places.
3. **One flag per window, fed by keys and presses (chosen).** The interface has one focused element per window, so "the focused element shows its ring" and "the latest focus was not by a click" are one value: a key that is an interaction sets it, a press clears it, a press on an overlay scrollbar puts back what it was, and a focus moved by code keeps it.
4. **Set the flag from `observe_keystrokes`** (the first sketch). GPUI calls the observers after dispatch and not for a key that a raw key handler or an interceptor consumed, nor for one that waits as the start of a longer binding (`App::observe_keystrokes`, `Window::dispatch_key_event`). No view handles raw keys today, but a later one would hide its keys from the rule. A keystroke interceptor hears every key before any handler.
5. **Clear the flag with `capture_any_mouse_down` on the root element.** An element hears a press only where its hitbox is hovered, and an overlay scrollbar's strip occludes the root's: a press there would not be heard at all. A window listener in the capture phase hears every press.

## Decision

- The rule is `media_tagger_client::controls::FocusVisible` with `FocusKey` (no GUI, unit-tested): `key` sets it for an interaction as WebKit counts one (Tab and Shift+Tab always), `press` clears it and remembers the value, `press_kept_focus` puts that value back. A window starts without a ring.
- `media_tagger_gpui::ui::focus_visible` keeps one `FocusVisible` per window in a GPUI global. `ui::init` installs a keystroke interceptor; `ui::layers::root` draws `press_listener`, an element without size that registers a capture-phase `MouseDownEvent` listener on the window in every frame; the overlay scrollbar calls `press_kept_focus` when it takes a press. A change asks for a frame.
- Every place that draws a ring asks `focus_visible::ring_shows(handle, window, cx)` or `focus_visible::is_visible(window, cx)`, also the tag list's scrolling of a chip that got the keyboard focus. A unit test of the adapter fails when a source reads `last_input_was_keyboard()` or uses the `focus_visible` style.
- The language field (a `select` in the Solid interface) draws its focus shadow whenever it has the focus. Text fields keep drawing their ring whenever they have the focus, as before.

## Consequences

- A ring stays through pointer moves and goes with the next press, in every window; the next key that is an interaction brings it back. The comparison scenarios `gallery-timeline-focus` and `gallery-timeline-light-focus` now park the pointer after the Tabs on both sides.
- GPUI's hover suppression while the keyboard is in use still follows GPUI's own state and is unchanged.
- Known differences from WebKit: a focus that code moves before any input in the window shows no ring (WebKit would show one; the interface moves none to an element with a ring before input); a press that GPUI routes to an element which keeps the focus elsewhere (a tag chip of the tag editor) takes the ring away where WebKit moves the focus to the page, which shows none either.
- Window tests: `tests/controls.rs` (`the_focus_ring_stays_through_a_pointer_move_and_goes_with_a_press`), `tests/scrollbars.rs` (`a_press_in_the_strip_keeps_the_focus_ring_and_one_beside_it_takes_it_away`), `tests/gallery_position.rs` (`the_rail_s_layer_is_cut_at_the_viewport`).
- After a bump of the pinned Zed commit: check that interceptors still run for every key before its handlers and that window mouse listeners still run in the capture phase without a hitbox test.
