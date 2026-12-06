# 0053: The GPUI E2E build says on its standard streams when it is idle and what its window shows, and tests drive the window through its private X display

- Status: Accepted; its read-only surface and 512-byte line limit superseded by [ADR 0063](0063-gpui-e2e-control-surface-facts-locate-and-dialog-answers.md); its JavaScript driver (`gpui-control.js`, `gpui-control-support.js`) and `e2e/display.js` are `cargo xtask gpui:control` (`src-gpui/xtask/src/gpui_control/`) and `src-gpui/xtask/src/display.rs` since [0082](0082-developer-tooling-in-rust-cargo-xtask.md) (plan tooling-in-rust, stage 5b), with the same guards; its JavaScript session runner (`bun run test:e2e:gpui`) is `cargo xtask test:e2e:gpui` (`src-gpui/xtask/src/e2e/`) since 0082 (stage 6b)
- Date: 2026-11-28
- Areas: GPUI port, testing, desktop E2E, security surface, profiles
- Related: [testing](../development/testing.md#gpui-window-driver-and-session-test), [GPUI interface](../frontend/gpui-architecture.md#open-items), [system overview](../architecture/system-overview.md#security-surface-and-linux-packaging), [setup and build](../development/setup-and-build.md#the-gpui-adapter), [ADR 0036](0036-gpui-second-adapter-in-its-own-workspace.md) (profiles of the GPUI binary), [ADR 0037](0037-gpui-client-backend-port-and-model-convention.md) (executor port), supersedes [ADR 0023](0023-app-control-unresponsive-state-and-out-of-queue-stop.md) and the `app:control` part of [ADR 0011](0011-audit-qa-data-safety.md)

## Context

The GPUI window had no driver. `bun run gpui:control` started the E2E-profile binary on a private Xvfb display in a named start state and took screenshots; nothing could press a key or click in the real window, and the harness guessed readiness from two screen captures with the same pixels. Desktop E2E for the GPUI interface was therefore handed to the cutover epic as something to design from scratch. The Tauri interface has both halves through WebDriver: input, and a DOM to wait on and assert against. A GPUI window has neither.

Three things were needed, and each is a decision:

1. **Input** into the real window, never into the user's own display.
2. **A word from the application** that it is idle: the window has drawn a frame after the last input and no model has work pending. A script of commands is then deterministic without sleeps.
3. **A probe**, so that a test can assert more than pixels.

The second and third are a new control surface of the binary, which is a security-surface decision: who can reach it, in which builds it exists, and what it can do.

Facts that shaped the answer, read in the Zed commit pinned in `src-gpui/Cargo.toml` and tried on a private display:

- XTEST input sent with xdotool reaches the GPUI window on an Xvfb without a window manager: pointer moves, presses, wheel turns, keys and typed text were all seen to act (the tooltip of the settings button, the focus in the search field, a submitted search). The window is not the active one there until something gives it the X input focus; `xdotool windowfocus` does, and the caret and the focus ring then show.
- GPUI's X11 client handles every X event that has arrived after each task step on the UI thread (`crates/gpui_linux/src/linux/platform.rs` lines 196 to 208, `after_runnable`, set in `crates/gpui_linux/src/linux/x11/client.rs` lines 634 to 640). xdotool synchronises with the X server before it exits (it closes its display connection, which Xlib does with a final sync), so the server has taken the fake input, and queued its events for the application, before the driver writes a request. One turn of the event loop then dispatches them. That order is a property of xdotool and the X server, not of this repository; it is exercised by the session test, not provable in a unit test.
- A frame callback (`Window::on_next_frame`) runs when a frame starts, before the window draws it, and creates frame demand without dirtying the window (`crates/gpui/src/window.rs` lines 2922 to 2928; the frame request at lines 1882 to 2096 draws only a dirty window). The root view is rendered once for every frame that is drawn. Counting those renders tells a frame that drew from one that did not; nothing public says whether the window is dirty.
- Every backend call and every timer of a model goes through the `Executor` it was given ([ADR 0037](0037-gpui-client-backend-port-and-model-convention.md)), so one wrapper there knows what all models still owe.
- An inactive window is offered a frame every 33 ms at most, an active one every refresh (`inactive_frame_interval`, `crates/gpui/src/platform.rs` line 2834).
- GPUI renders a tooltip's view to measure it and only then decides whether it still shows (`Window::prepaint_tooltip`, `crates/gpui/src/window.rs`: the layout at line 4049, the check at lines 4085 to 4089); a tooltip that is rendered is not always painted. The first run of the session test showed it: the tooltip of the frame after the pointer had left was still reported, so the surface is told at prepaint, not at render.

## Options considered

**Where the application's word travels.**

1. **A line protocol on the process's standard streams (chosen).** Requests on standard input, answers on standard output behind a fixed prefix. Only the process that started the application holds those pipes; there is no path, name or address another process could use. It needs no polling on either side and no new dependency. The answers share a stream with the little the application prints, so the harness sorts lines by the prefix.
2. **Files in the session's `XDG_RUNTIME_DIR`.** A request file and an answer file. Every process of the same user that can write into the directory could ask; both sides would poll (the standard library has no file watch, and a new crate is a dependency change); a half-written file needs a rename protocol. It would have left a snapshot on disk to look at, which the evidence directory of the harness gives anyway.
3. **A property on the X window.** GPUI has no call that sets a property; the window title is the one text it writes there, and the title is an identity guard of the harness. Any client of the display could read and write it. Rejected.
4. **A socket.** A network socket was ruled out by the task. A Unix socket in the runtime directory would serve requests without polling, but a listening endpoint is the largest surface of the four, and nothing here needs a second client.

**In which builds the surface exists.**

1. **Compiled only for the E2E profile, by the same value that names the profile (chosen).** `build.rs` sets the configuration `e2e_profile` exactly when the identifier it bakes in is `com.example.mediatagger.gpui.e2e`. One value decides both, so a binary cannot have the surface and another profile.
2. **A Cargo feature.** A second switch that must agree with the identifier; `--all-features` (Clippy, a careless build) would put the surface into a dev-profile binary, held back only by a check at run time.
3. **In every build, refused at run time by the profile.** Simplest to test, and exactly what the task excluded: the dev profile and a later release profile would carry the code.

**How input is sent.**

1. **xdotool on the private display (chosen).** The input takes the path a user's input takes: X server, GPUI's platform layer, hit testing, focus. The user installed it for this; it is a system tool like Xvfb, xprop and ImageMagick.
2. **Events synthesised inside the application** (`Window::dispatch_event` on request). No display dependency and exact ordering, but it tests the application below its platform layer, and it would make the surface able to act: a request could then click and type in the application. The surface stays read-only instead.
3. **The XTEST helper of the Tauri specs** (`e2e/native-input.py`). It asserts a `/tmp/mediatagger-*` profile of the Tauri harness and covers fewer inputs; xdotool was approved for this.

**What "idle" is.**

1. **A rule over frames and pending work, decided by the application (chosen)**; see the decision.
2. **Two equal screen captures** (what the harness did). 200 ms a look, blind to work that draws nothing yet, and wrong the moment something animates.
3. **A quiet time** ("no draw for N ms"). A sleep by another name: too short for a tooltip's delay, too long for everything else.

## Decision

**The surface.** `media_tagger_gpui --control` starts the application with its control surface. A thread reads standard input line by line; a task on the UI thread serves one request at a time; a thread writes the answers to standard output, so a reader that stalls never blocks the UI thread. The grammar lives in `media_tagger_client::probe` and is closed:

- `{"id":N,"request":"probe"}` is answered at once.
- `{"id":N,"request":"idle","timeoutMs":T}` (1 to 120,000) is answered when the application is idle or when the time is up.
- An answer is one line: the prefix `@tagrove-e2e ` and `{"id","ok":true,"idle","busy":[…],"waitedMs","snapshot":{…}}`. A refused line is answered with `{"id","ok":false,"error"}`. An unknown request, an unknown member, a mistyped member and a line over 512 bytes are refused.
- The first line of the surface is `{"hello":1,"identifier":"com.example.mediatagger.gpui.e2e"}`; the harness refuses another version or identifier.

The surface reads and never writes. No request sends an input to a model, pumps an inbox, moves the focus or touches a file. The read-only getters it uses are `Inbox::has_waiting`, `Driver::has_waiting`, `Runtime::has_waiting`, `Thumbnails::has_waiting` and `Originals::is_loading`.

**Where it exists.** Only in a binary built for the E2E profile. Under `cfg(any(e2e_profile, test))` are the modules `control::surface` (threads, requests, frame looks), `control::facts` (what is read) and `control::state` (the UI thread's notes); the crate's own unit tests compile them, the integration targets and every binary of another profile do not. In such a binary the command line does not know `--control` and refuses it as it refuses any unknown argument, `control::compose` hands the executor back unwrapped, and the five hooks views call (`control::hooks`: a frame is drawn, a tooltip is drawn, a tooltip may show, a tooltip was cancelled, a view's timer runs) are empty functions. `control::allowed` is the guard of a start with the flag and runs where the scenario guard runs, before the display check and before anything touches the disk; it refuses every profile but E2E whatever the build contains. The profile allowlist (`profile.rs`) and the strictness of the command line are unchanged: `--control` takes no value, may be given once, and stands beside `--scenario` only.

**Idle** (`probe::IdleWatch`). The application is looked at when a frame starts, before the window draws it. It is idle at the first look that finds no pending work and no frame drawn since the look before, which found no pending work either. The first look only sets the mark. One whole frame has then passed in which nothing was drawn and nothing was owed, so the last frame the window drew shows the state the models rest in. Pending work is:

| `busy` | What |
| --- | --- |
| `backend` | A backend call of a model is queued or running (`exec::Watched` around the application's executor) |
| `replies` | A reply waits in the runtime's or the thumbnail pipeline's inbox |
| `timers` | A timer of a model is due within 1,000 ms (`probe::TIMER_HORIZON`); a later one is rest |
| `thumbnails` | A thumbnail is being fetched or decoded |
| `original` | The lightbox reads or decodes an original |
| `modal-fade` | A dialog fades in or out |
| `scroll-idle` | The gallery waits for its scroll to end before it asks for thumbnails |
| `tooltip-delay` | The pointer rests on an element whose tooltip has not shown yet |
| `drawing` | At a timeout: the window was still drawing frames |
| `no-frame` | At a timeout: the window was offered no frame (answered 500 ms after the timeout) |

The tooltip's wait is kept by element, not by text and not by "some tooltip shows": GPUI keeps a tooltip for each element and starts the delay anew for the next one, while the tooltip of the element the pointer left is still the last one drawn (and an outer element's stays drawn while the pointer rests on a button inside it). The two hooks that name a tooltip therefore carry the element, told by the cell that keeps its title (`ui::tooltip::Title::element`); a move starts no wait only over the element whose tooltip is drawn, and only the tooltip that is waited for ends the wait.

Between taking a request and serving it the task gives the event loop one turn, so the input the driver sent before the request is dispatched before the first look. An event that came later than that turn would still be found by the looks whenever it draws a frame or starts work, since an answer needs a whole frame after the first look.

**The probe** (`probe::Snapshot`) is a fixed set of facts, listed in [testing](../development/testing.md#state-probe): the view, theme and language; the window's size and whether it is active; the key contexts from the window's root to the focused element; the open layers; the dialogs the models hold open; the result count and the query's state; the search field's text; selection mode and count; the grid's scroll position, its tiles and pending thumbnails; the settings page's section and scroll position; the lightbox's asset and what its stage does; the tooltip the last frame drew; the overlay scrollbars of the settings page and the lightbox panel. A unit test pins the member names.

**Input** (`e2e/compare/gpui-control.js`, pure parts in `gpui-control-support.js`). `move`, `click`, `dblclick`, `modclick`, `press`, `release`, `drag`, `wheel`, `keys` and `type` each build one xdotool call, with coordinates in pixels of the 1440x900 window, and return the snapshot once the application is idle; a command whose application is not idle within 20,000 ms fails and names what was busy. The display and its authority file come from the session manifest only; a command is refused when the manifest names no display, a display that may be a real desktop (not `:N`, or `:0` or `:1`), or the display of the environment the command runs in (`DISPLAY` or `WAYLAND_DISPLAY`), at the client before it connects and at the controller before every input command, and every xdotool call passes `assertPrivateDisplay` of `e2e/display.js` (a live Xvfb of this user serves the display with that authority file). The first input of a launch gives the window the input focus of its display, as a window manager does for the window a user works in. `probe` and `wait <fact> <value>` read the snapshot; `wait idle` waits without input.

**Readiness.** A launch waits for the window's identity as before, then for the surface's first line, then for the application's idle answer. The two equal captures stay as the last step and only confirm that the display shows that frame.

**The session test.** `bun run test:e2e:gpui` (`e2e/compare/gpui-e2e.js`) starts one session on the `gallery-default` state (the control seed in a fresh temporary media root), drives a smoke through the real window and always stops the session. It is display-bound and serial with desktop E2E, `app:control`, `gpui:control` and `compare:ui`, and is not part of `test:all` or `quality`.

## Consequences

- The gap "the GPUI window has no input driver" of the cutover epic is closed for a smoke; a full desktop suite for the GPUI interface is still that epic's work, and now has a driver, a readiness signal and a probe to build on.
- **Security surface.** One more way into the binary, in the E2E profile only, reachable only by the process that started it, able only to read a fixed set of facts about a profile that lives in a scratch directory. No file, socket, property or network endpoint is added. A release profile (epic E22) gets nothing of it unless its identifier is the E2E one, which the profile guard forbids.
- **New invariants and their tests.** The surface is compiled exactly when the baked identifier is the E2E one (`tests/control.rs` reads `build.rs` and `control.rs`; `control::tests`; the binary of a dev build refuses the flag). A start with the flag on another profile stops before the display check. The grammar is closed and the snapshot's members are pinned (`probe::tests`). A request changes nothing (`control::surface::tests`). Input never leaves for a display that is not the session's (`gpui-input.test.js`, `guards.test.js`).
- **What the idle rule does not see.** Timers of views that are rest, not work, are not counted: the caret's blink, the end of an overlay scrollbar's two-second rest, the lightbox's fading controls, a long press, the wait for a fullscreen answer. A model's timer later than one second is not counted. A pointer that leaves an element before its tooltip showed is still waited for until the delay and a margin (650 ms) have passed. Work on GPUI's own executors that no hook names is not seen; the two that matter are named (thumbnail decodes, the original's load).
- **What never becomes idle.** Something that animates for as long as it shows (a spinner, a thumbnail placeholder's pulse, a progress bar's stripes, the `kit` board) keeps the window drawing; an idle wait there ends at its timeout with `drawing`. A test waits for a fact instead (`wait <fact> <value>`), which polls the probe.
- **Only X11.** The order of input and request rests on GPUI's X11 client. The harness runs the application on its own Xvfb only; on Wayland the surface would answer, but nothing is claimed about an input sent just before a request.
- **No selectors.** The window has no DOM and the snapshot carries no bounds, so a test points at fixed pixels of the 1440x900 layout; a layout change moves them. `type` takes printable ASCII only (xdotool rewrites the keyboard map for any other character), so text input beyond ASCII and input methods are not driven. The private display has no window manager: nothing answers a fullscreen or maximise request there.
- **Compatibility.** `compare:ui` and `gpui:control scenario` start the application with `--control` too and wait for its idle answer; all 23 scenarios were launched that way and reached idle in about 1.4 s each. A session that sends no input never activates the window, so the captures of `compare:ui` are those of an inactive window as before. xdotool is a new prerequisite of every `gpui:control` session, checked before the build and reported by `doctor`.
- **Dependencies.** None added: both crates use what they had (`serde_json` in the client crate), and `src-gpui/Cargo.lock` is unchanged.
