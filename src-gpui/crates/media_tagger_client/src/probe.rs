//! What the E2E control surface of the GPUI adapter says and understands, without a
//! window (ADR 0053).
//!
//! The adapter's E2E build can be started with `--control`. It then reads requests
//! from its standard input, one JSON object a line, and answers each on its standard
//! output with one line that starts with [`REPLY_PREFIX`]. Nothing here reads or
//! writes a stream: this module holds the grammar of those lines ([`parse_request`],
//! [`reply_line`], [`error_line`], [`hello_line`]), the rule for "the application is
//! idle" ([`IdleWatch`]) and the fixed set of facts a reply carries ([`Snapshot`]).
//! The adapter adds the threads, the frame callbacks and the facts only a window
//! knows (`media_tagger_gpui::control`, compiled into the E2E profile only).
//!
//! The surface reads and never writes: a request cannot click, type or change a
//! model. Input goes through the display server, as a user's does.

use std::time::Duration;

use serde_json::{json, Map, Value};

use crate::{
    i18n::Language,
    runtime::{AppRuntime, View},
    theme::ThemeName,
};

/// What every line of the surface on standard output starts with; every other line
/// of that stream belongs to the process log.
pub const REPLY_PREFIX: &str = "@tagrove-e2e ";
/// The version of this grammar, sent in the first line.
pub const PROTOCOL_VERSION: u64 = 1;
/// A request line longer than this is refused unread.
pub const MAX_REQUEST_BYTES: usize = 512;
/// The longest an `idle` request may ask to wait.
pub const MAX_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
/// A timer of a model counts as work while it is due within this time: the click
/// timer of the tag list, a thumbnail's first retry, the query's stale refresh. A
/// timer further away (a session keepalive, a late retry) is rest.
pub const TIMER_HORIZON: Duration = Duration::from_millis(1000);
/// JSON numbers are doubles on the other side: ids stay below 2^53.
pub const MAX_REQUEST_ID: u64 = (1 << 53) - 1;
/// The environment variable that names the file of the frame log. With it, a start
/// with `--control` writes one line for every frame the window draws
/// ([`frame_log_line`]); without it nothing is measured and nothing is written. Read
/// by the adapter's E2E build only (`media_tagger_gpui::control::frames`).
pub const FRAME_LOG_VARIABLE: &str = "MEDIATAGGER_GPUI_FRAME_LOG";

/// One line of the frame log, three whole numbers: the frame as `frames` of a
/// snapshot counts it, the moment its root view began to render in microseconds of
/// the Unix time, and the microseconds until the UI thread had drawn it and handed
/// it to the renderer.
pub fn frame_log_line(frame: u64, started: Duration, took: Duration) -> String {
    format!("{frame} {} {}", started.as_micros(), took.as_micros())
}

/// One request of the driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Answer at once with the facts as they are.
    Probe { id: u64 },
    /// Answer once the application is idle, or when `timeout` has passed.
    Idle { id: u64, timeout: Duration },
}

impl Request {
    pub fn id(self) -> u64 {
        match self {
            Self::Probe { id } | Self::Idle { id, .. } => id,
        }
    }
}

/// Why a request line was refused. `id` is the request's own id when the line had a
/// usable one, so the driver can tell which request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestError {
    pub id: Option<u64>,
    pub reason: &'static str,
}

fn refused(id: Option<u64>, reason: &'static str) -> RequestError {
    RequestError { id, reason }
}

/// Parses one request line. The grammar is closed: an unknown request, an unknown
/// member, a missing or mistyped member and a second line's worth of text are all
/// refused, so a mistyped request never does something else.
pub fn parse_request(line: &str) -> Result<Request, RequestError> {
    if line.len() > MAX_REQUEST_BYTES {
        return Err(refused(None, "the request line is too long"));
    }
    let Ok(Value::Object(members)) = serde_json::from_str::<Value>(line.trim()) else {
        return Err(refused(None, "a request is one JSON object on one line"));
    };
    let id = members
        .get("id")
        .and_then(Value::as_u64)
        .filter(|id| (1..=MAX_REQUEST_ID).contains(id))
        .ok_or_else(|| refused(None, "a request needs a positive integer id"))?;
    let refused = |reason| refused(Some(id), reason);
    let only = |allowed: &[&str]| members.keys().all(|key| allowed.contains(&key.as_str()));
    match members.get("request").and_then(Value::as_str) {
        Some("probe") if only(&["id", "request"]) => Ok(Request::Probe { id }),
        Some("idle") if only(&["id", "request", "timeoutMs"]) => {
            let timeout = members
                .get("timeoutMs")
                .and_then(Value::as_u64)
                .map(Duration::from_millis)
                .filter(|timeout| !timeout.is_zero() && *timeout <= MAX_IDLE_TIMEOUT)
                .ok_or_else(|| refused("idle needs timeoutMs from 1 to 120000"))?;
            Ok(Request::Idle { id, timeout })
        }
        Some("probe" | "idle") => Err(refused("the request has a member it does not take")),
        _ => Err(refused("unknown request; expected probe or idle")),
    }
}

fn line(body: Value) -> String {
    format!("{REPLY_PREFIX}{body}")
}

/// The JSON of a line.
pub type Json = Value;

/// What a line of the surface says: the JSON after [`REPLY_PREFIX`]. `None` for
/// every other line, which belongs to the process log.
pub fn line_body(line: &str) -> Option<Json> {
    serde_json::from_str(line.strip_prefix(REPLY_PREFIX)?).ok()
}

/// The first line of the surface: it exists, in this version, in this profile.
pub fn hello_line(identifier: &str) -> String {
    line(json!({ "hello": PROTOCOL_VERSION, "identifier": identifier }))
}

/// The answer to a request the surface refused.
pub fn error_line(error: &RequestError) -> String {
    line(json!({ "id": error.id, "ok": false, "error": error.reason }))
}

/// The answer to a request the surface could not serve (the window is gone).
pub fn failure_line(id: u64, reason: &str) -> String {
    line(json!({ "id": id, "ok": false, "error": reason }))
}

/// How a request ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// Whether the application was idle when the answer was made. A `probe` says what
    /// it sees at that moment, without the frames an `idle` request waits for.
    pub idle: bool,
    /// What kept it busy, when it was not ([`Busy::name`]).
    pub busy: Vec<&'static str>,
    /// How long the request waited.
    pub waited: Duration,
}

/// The answer to a served request.
pub fn reply_line(id: u64, outcome: &Outcome, snapshot: &Snapshot) -> String {
    line(json!({
        "id": id,
        "ok": true,
        "idle": outcome.idle,
        "busy": outcome.busy,
        "waitedMs": u64::try_from(outcome.waited.as_millis()).unwrap_or(u64::MAX),
        "snapshot": snapshot.to_json(),
    }))
}

/// A reason the application is not idle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Busy {
    /// A backend call of a model is queued or running.
    Backend,
    /// A reply waits in a model's inbox.
    Replies,
    /// A timer of a model is due within [`TIMER_HORIZON`].
    Timers,
    /// A thumbnail is being fetched or decoded.
    Thumbnails,
    /// The lightbox reads or decodes its original.
    Original,
    /// A dialog fades in or out.
    ModalFade,
    /// The gallery waits for its scroll to end before it asks for thumbnails.
    ScrollIdle,
    /// The pointer rests on an element whose tooltip has not shown yet.
    TooltipDelay,
    /// The lightbox's video opens, waits for its first frame or for the answer to a
    /// control. A frame drawn only for the next frame of a playing video is not work
    /// ([`IdleWatch`]).
    Video,
    /// The lightbox's animation opens its file and decodes its first frame. A frame
    /// drawn only for the next frame of a playing animation is not work
    /// ([`IdleWatch`]).
    Animation,
    /// The window drew a frame since the last look.
    Drawing,
    /// No frame was offered to the window in time.
    NoFrame,
}

impl Busy {
    pub const ALL: [Self; 12] = [
        Self::Backend,
        Self::Replies,
        Self::Timers,
        Self::Thumbnails,
        Self::Original,
        Self::ModalFade,
        Self::ScrollIdle,
        Self::TooltipDelay,
        Self::Video,
        Self::Animation,
        Self::Drawing,
        Self::NoFrame,
    ];

    /// The name in a reply's `busy` list.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Backend => "backend",
            Self::Replies => "replies",
            Self::Timers => "timers",
            Self::Thumbnails => "thumbnails",
            Self::Original => "original",
            Self::ModalFade => "modal-fade",
            Self::ScrollIdle => "scroll-idle",
            Self::TooltipDelay => "tooltip-delay",
            Self::Video => "video",
            Self::Animation => "animation",
            Self::Drawing => "drawing",
            Self::NoFrame => "no-frame",
        }
    }
}

/// What one look at the application found, at the start of a frame.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Look {
    /// Frames the window has drawn so far.
    pub draws: u64,
    /// Of those, the frames that drew a new frame of the lightbox's video or of an
    /// animation.
    pub media_draws: u64,
    /// Work that is pending now; never [`Busy::Drawing`], which the watch adds.
    pub busy: Vec<Busy>,
}

/// What the watch says after a look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdleStep {
    /// Look again at the start of the next frame.
    Wait,
    Idle,
    /// The timeout passed; what the last look found.
    TimedOut(Vec<Busy>),
}

/// The rule for "idle": the application is looked at when a frame starts, before the
/// window draws it, and is idle at the first look that finds no pending work and no
/// frame drawn since the look before, which found no pending work either. One whole
/// frame has then passed in which nothing was drawn and nothing was owed: the last
/// frame the window drew shows the state the models rest in.
///
/// The first look only sets the mark, so the answer to an input never comes before
/// the frame that input's effects could draw.
///
/// A playing video (epic E21) and a playing animation (epic E20) draw frames
/// without end. A frame that drew a new frame of either does not count as drawn:
/// when every frame since the mark drew one, the window rests as far as the models
/// go, and the last frame shows their state together with whatever picture the
/// video and the animations had then. Opening the video, waiting for its first frame
/// and the answer to a control are work of their own ([`Busy::Video`]), and so are
/// opening the lightbox's animation and decoding its first frame
/// ([`Busy::Animation`]).
#[derive(Debug, Clone)]
pub struct IdleWatch {
    timeout: Duration,
    /// The draw counts (all, video and animation) of the last look, when that look
    /// found nothing pending.
    quiet_since: Option<(u64, u64)>,
}

impl IdleWatch {
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            quiet_since: None,
        }
    }

    /// One look, `waited` after the request arrived.
    pub fn look(&mut self, waited: Duration, look: &Look) -> IdleStep {
        let drew = self.quiet_since.is_some_and(|(draws, media_draws)| {
            look.draws.saturating_sub(draws) != look.media_draws.saturating_sub(media_draws)
        });
        if look.busy.is_empty() && self.quiet_since.is_some() && !drew {
            return IdleStep::Idle;
        }
        self.quiet_since = look
            .busy
            .is_empty()
            .then_some((look.draws, look.media_draws));
        if waited >= self.timeout {
            let mut busy = look.busy.clone();
            if drew || busy.is_empty() {
                busy.push(Busy::Drawing);
            }
            return IdleStep::TimedOut(busy);
        }
        IdleStep::Wait
    }

    /// The timeout passed without a frame to look at.
    pub fn no_frame(&self, look: &Look) -> Vec<Busy> {
        let mut busy = look.busy.clone();
        busy.push(Busy::NoFrame);
        busy
    }
}

/// The names of [`Busy`] reasons, sorted and without repeats.
pub fn busy_names(busy: &[Busy]) -> Vec<&'static str> {
    let mut sorted = busy.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.into_iter().map(Busy::name).collect()
}

/// What the main window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Gallery,
    Settings,
    /// The board of `--scenario kit`, which has no runtime.
    Kit,
}

impl Screen {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gallery => "gallery",
            Self::Settings => "settings",
            Self::Kit => "kit",
        }
    }
}

impl From<View> for Screen {
    fn from(view: View) -> Self {
        match view {
            View::Gallery => Self::Gallery,
            View::Settings => Self::Settings,
        }
    }
}

/// What the models know: the same for every window that shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelFacts {
    pub view: Screen,
    pub theme: ThemeName,
    pub language: Language,
    /// Results of the query, as the item count shows them.
    pub results: usize,
    /// The first page of a query is on its way.
    pub results_loading: bool,
    /// The query failed and the gallery shows its error.
    pub results_failed: bool,
    pub scan_roots: usize,
    /// The text of the search field (the draft).
    pub search_text: String,
    pub favorites_only: bool,
    /// The last submit was refused.
    pub search_invalid: bool,
    pub selection_mode: bool,
    pub selected: usize,
    pub tile_size: u32,
    pub lightbox: Option<LightboxFacts>,
    /// The dialogs the models hold open, outermost first ([`dialog`]).
    pub dialogs: Vec<&'static str>,
    /// A settings operation runs.
    pub settings_locked: bool,
}

/// The names of the dialogs a snapshot can list.
pub mod dialog {
    pub const TAG_LIST: &str = "tag-list";
    pub const LIGHTBOX: &str = "lightbox";
    pub const REMOVE_ROOT: &str = "remove-root";
    pub const CLEAR_LIBRARY: &str = "clear-library";
    pub const DUPLICATES: &str = "duplicates";
    pub const DUPLICATE_DELETE: &str = "duplicate-delete";
    pub const ALL: [&str; 6] = [
        TAG_LIST,
        LIGHTBOX,
        REMOVE_ROOT,
        CLEAR_LIBRARY,
        DUPLICATES,
        DUPLICATE_DELETE,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightboxFacts {
    pub asset_id: i64,
    /// The place of the asset in the result, once it is known.
    pub index: Option<usize>,
    pub file_name: String,
    pub kind: String,
}

impl ModelFacts {
    /// Reads the runtime; changes nothing.
    pub fn of(runtime: &AppRuntime) -> Self {
        let query = runtime.query();
        let search = runtime.search();
        let selection = runtime.selection();
        let settings = runtime.settings();
        let lightbox = runtime.lightbox();
        let mut dialogs = Vec::new();
        if runtime.tag_list().is_open() {
            dialogs.push(dialog::TAG_LIST);
        }
        if settings.remove_root_confirm().is_some() {
            dialogs.push(dialog::REMOVE_ROOT);
        }
        if settings.clear_confirm_open() {
            dialogs.push(dialog::CLEAR_LIBRARY);
        }
        if settings.duplicate_dialog_open() {
            dialogs.push(dialog::DUPLICATES);
        }
        if settings.pending_duplicate_delete().is_some() {
            dialogs.push(dialog::DUPLICATE_DELETE);
        }
        if lightbox.is_open() {
            dialogs.push(dialog::LIGHTBOX);
        }
        Self {
            view: runtime.view().into(),
            theme: runtime.theme(),
            language: runtime.language(),
            results: query.total(),
            results_loading: runtime.library_loading(),
            results_failed: runtime.gallery_load_failed(),
            scan_roots: runtime.scan_roots().len(),
            search_text: search.filter_input().to_owned(),
            favorites_only: search.favorites_only(),
            search_invalid: search.validation_error().is_some(),
            selection_mode: selection.enabled(),
            selected: selection.count(),
            tile_size: runtime.tile_size(),
            lightbox: lightbox.selected().map(|selected| LightboxFacts {
                asset_id: selected.id(),
                index: lightbox.selected_index(),
                file_name: selected.summary.file_name.clone(),
                kind: selected.summary.kind.clone(),
            }),
            dialogs,
            settings_locked: settings.is_locked(),
        }
    }
}

/// What only the window knows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WindowFacts {
    /// The size of the window's content in its own pixels.
    pub width: u32,
    pub height: u32,
    /// Whether the window is the active one of its display.
    pub active: bool,
    /// The key contexts from the window's root to the focused element.
    pub focus: Vec<String>,
    /// Open layers of the overlay stack, and whether one of them is modal.
    pub layers: usize,
    pub modal: bool,
    /// The gallery's grid, while the gallery is shown.
    pub gallery: Option<GalleryFacts>,
    /// The settings page, while it is shown.
    pub settings: Option<SettingsFacts>,
    /// What the lightbox's stage does with its original, while the lightbox is open.
    pub lightbox_media: Option<&'static str>,
    /// The lightbox's video, while one is shown.
    pub video: Option<VideoFacts>,
    /// The frame (within one play) the lightbox's animation shows, while an animated
    /// picture plays on its stage.
    pub lightbox_frame: Option<usize>,
    /// Animations that play in the window: the lightbox's and the tiles' (epic E20).
    pub animations: usize,
    /// The text of the tooltip the last frame drew.
    pub tooltip: Option<String>,
    /// The overlay scrollbars of the scrollers that are drawn.
    pub scrollbars: Vec<ScrollbarFacts>,
    /// Frames the window has drawn.
    pub frames: u64,
    /// What rasterizes the window's frames, when the platform says.
    pub renderer: Option<RendererFacts>,
}

/// The graphics adapter of the window, as its renderer names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendererFacts {
    pub device: String,
    pub driver: String,
    /// The adapter is a rasterizer on the CPU (Mesa's llvmpipe on a display without
    /// direct rendering), not a graphics card.
    pub software: bool,
}

/// The video of the lightbox (`lightbox.video` of a snapshot).
#[derive(Debug, Clone, PartialEq)]
pub struct VideoFacts {
    /// `none`, `opening`, `playing`, `paused` or `error`
    /// (`VideoModel::state_name`).
    pub state: &'static str,
    /// The player's session, once committed.
    pub session: Option<u64>,
    /// Seconds.
    pub time: f64,
    pub duration: f64,
    pub muted: bool,
    /// From 0 to 1.
    pub volume: f64,
    pub rate: f64,
    /// The video is shown in fullscreen.
    pub fullscreen: bool,
    /// A frame of the session was drawn (else the poster is shown).
    pub first_frame: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GalleryFacts {
    /// How far the grid is scrolled, and how far it can be.
    pub scroll_top: f64,
    pub max_scroll: f64,
    /// Tiles the grid holds for its viewport, and thumbnails still on their way.
    pub tiles: usize,
    pub thumbnails_pending: usize,
    /// Decoded thumbnails the picture cache holds, and the bytes it counts for them.
    pub pictures: usize,
    pub picture_bytes: usize,
    /// The month timeline, while its rail is drawn.
    pub timeline: Option<TimelineFacts>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimelineFacts {
    /// Months the rail spans, the "No date" section included.
    pub months: usize,
    /// The text of the month label beside the rail: the month under the pointer, or
    /// the current month while the rail has the focus.
    pub label: Option<String>,
    /// Whether the rail has the focus.
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsFacts {
    /// The section the navigation marks.
    pub section: &'static str,
    pub scroll_top: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScrollbarFacts {
    /// Which scroller ([`scroller`]).
    pub name: &'static str,
    /// Whether the bar is drawn (also while it fades).
    pub visible: bool,
    pub offset: f32,
    pub max_offset: f32,
}

/// The names of the scrollers a snapshot can list.
pub mod scroller {
    pub const SETTINGS_PAGE: &str = "settings-page";
    pub const LIGHTBOX_PANEL: &str = "lightbox-panel";
    pub const ALL: [&str; 2] = [SETTINGS_PAGE, LIGHTBOX_PANEL];
}

/// The fixed set of facts a reply carries: what the window shows, said without a
/// DOM. The members are listed in `docs/development/testing.md` ("State probe"); a
/// test of this module pins their names.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// `None` for the kit board, which has no runtime.
    pub model: Option<ModelFacts>,
    pub window: WindowFacts,
}

fn number(value: f64) -> Value {
    // Whole pixels are enough for an assertion, and stay exact as JSON.
    json!(value.round())
}

impl Snapshot {
    pub fn to_json(&self) -> Value {
        let window = &self.window;
        let mut root = Map::new();
        let view = self.model.as_ref().map_or(Screen::Kit, |model| model.view);
        root.insert("view".into(), json!(view.name()));
        root.insert(
            "window".into(),
            json!({ "width": window.width, "height": window.height, "active": window.active }),
        );
        root.insert("focus".into(), json!(window.focus));
        root.insert(
            "layers".into(),
            json!({ "open": window.layers, "modal": window.modal }),
        );
        root.insert("tooltip".into(), json!(window.tooltip));
        root.insert(
            "scrollbars".into(),
            window
                .scrollbars
                .iter()
                .map(|bar| {
                    json!({
                        "name": bar.name,
                        "visible": bar.visible,
                        "offset": number(f64::from(bar.offset)),
                        "maxOffset": number(f64::from(bar.max_offset)),
                    })
                })
                .collect(),
        );
        root.insert("frames".into(), json!(window.frames));
        root.insert("animations".into(), json!(window.animations));
        root.insert(
            "renderer".into(),
            window.renderer.as_ref().map_or(Value::Null, |renderer| {
                json!({
                    "device": renderer.device,
                    "driver": renderer.driver,
                    "software": renderer.software,
                })
            }),
        );
        if let Some(model) = &self.model {
            root.insert("theme".into(), json!(model.theme.css_name()));
            root.insert("language".into(), json!(model.language.code()));
            root.insert(
                "library".into(),
                json!({
                    "results": model.results,
                    "loading": model.results_loading,
                    "failed": model.results_failed,
                    "scanRoots": model.scan_roots,
                }),
            );
            root.insert(
                "search".into(),
                json!({
                    "text": model.search_text,
                    "favoritesOnly": model.favorites_only,
                    "invalid": model.search_invalid,
                }),
            );
            root.insert(
                "selection".into(),
                json!({ "mode": model.selection_mode, "count": model.selected }),
            );
            root.insert("dialogs".into(), json!(model.dialogs));
            root.insert(
                "gallery".into(),
                window.gallery.as_ref().map_or(Value::Null, |gallery| {
                    json!({
                        "tileSize": model.tile_size,
                        "scrollTop": number(gallery.scroll_top),
                        "maxScroll": number(gallery.max_scroll),
                        "tiles": gallery.tiles,
                        "thumbnailsPending": gallery.thumbnails_pending,
                        "pictures": gallery.pictures,
                        "pictureBytes": gallery.picture_bytes,
                        "timeline": gallery.timeline.as_ref().map_or(Value::Null, |timeline| {
                            json!({
                                "months": timeline.months,
                                "label": timeline.label,
                                "focused": timeline.focused,
                            })
                        }),
                    })
                }),
            );
            root.insert(
                "settings".into(),
                window.settings.as_ref().map_or(Value::Null, |settings| {
                    json!({
                        "section": settings.section,
                        "scrollTop": number(f64::from(settings.scroll_top)),
                        "locked": model.settings_locked,
                    })
                }),
            );
            root.insert(
                "lightbox".into(),
                model.lightbox.as_ref().map_or(Value::Null, |lightbox| {
                    json!({
                        "assetId": lightbox.asset_id,
                        "index": lightbox.index,
                        "fileName": lightbox.file_name,
                        "kind": lightbox.kind,
                        "media": window.lightbox_media,
                        "frame": window.lightbox_frame,
                        "video": window.video.as_ref().map_or(Value::Null, |video| {
                            json!({
                                "state": video.state,
                                "session": video.session,
                                // Tenths of a second are enough for an assertion.
                                "time": (video.time * 10.0).round() / 10.0,
                                "duration": (video.duration * 10.0).round() / 10.0,
                                "muted": video.muted,
                                "volume": (video.volume * 100.0).round() / 100.0,
                                "rate": video.rate,
                                "fullscreen": video.fullscreen,
                                "firstFrame": video.first_frame,
                            })
                        }),
                    })
                }),
            );
        }
        Value::Object(root)
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use serde_json::{json, Value};

    use super::{
        busy_names, error_line, failure_line, frame_log_line, hello_line, parse_request,
        reply_line, Busy, GalleryFacts, IdleStep, IdleWatch, LightboxFacts, Look, ModelFacts,
        Outcome, RendererFacts, Request, RequestError, Screen, ScrollbarFacts, SettingsFacts,
        Snapshot, TimelineFacts, VideoFacts, WindowFacts, MAX_REQUEST_BYTES, MAX_REQUEST_ID,
        REPLY_PREFIX,
    };
    use crate::{
        backend::FakeBackend,
        exec::ManualExecutor,
        i18n::Language,
        model::Driver,
        prefs::MemoryPrefsStore,
        runtime::{AppRuntime, RuntimeConfig, RuntimeInput, RuntimeRunner},
        search::SearchCommand,
        theme::ThemeName,
    };

    fn refusal(line: &str) -> RequestError {
        parse_request(line).expect_err("refused")
    }

    #[test]
    fn the_two_requests_are_parsed() {
        assert_eq!(
            parse_request(r#"{"id":7,"request":"probe"}"#),
            Ok(Request::Probe { id: 7 })
        );
        assert_eq!(
            parse_request("  {\"request\":\"idle\",\"timeoutMs\":1500,\"id\":8}\n"),
            Ok(Request::Idle {
                id: 8,
                timeout: Duration::from_millis(1500)
            })
        );
        assert_eq!(
            parse_request(&format!(r#"{{"id":{MAX_REQUEST_ID},"request":"probe"}}"#))
                .map(Request::id),
            Ok(MAX_REQUEST_ID)
        );
    }

    #[test]
    fn everything_else_is_refused() {
        for line in [
            "",
            "probe",
            "[1]",
            r#"{"request":"probe"}"#,
            r#"{"id":0,"request":"probe"}"#,
            r#"{"id":-1,"request":"probe"}"#,
            r#"{"id":1.5,"request":"probe"}"#,
            r#"{"id":"1","request":"probe"}"#,
            r#"{"id":9007199254740992,"request":"probe"}"#,
        ] {
            assert_eq!(refusal(line).id, None, "{line}");
        }
        for line in [
            r#"{"id":3}"#,
            r#"{"id":3,"request":"click"}"#,
            r#"{"id":3,"request":7}"#,
            r#"{"id":3,"request":"probe","timeoutMs":5}"#,
            r#"{"id":3,"request":"probe","extra":true}"#,
            r#"{"id":3,"request":"idle"}"#,
            r#"{"id":3,"request":"idle","timeoutMs":0}"#,
            r#"{"id":3,"request":"idle","timeoutMs":120001}"#,
            r#"{"id":3,"request":"idle","timeoutMs":"5"}"#,
            r#"{"id":3,"request":"idle","timeoutMs":5,"input":"x"}"#,
        ] {
            assert_eq!(refusal(line).id, Some(3), "{line}");
        }
        let long = format!(
            r#"{{"id":1,"request":"probe"}}{}"#,
            " ".repeat(MAX_REQUEST_BYTES)
        );
        assert_eq!(refusal(&long).reason, "the request line is too long");
    }

    fn body(line: &str) -> Value {
        assert!(!line.contains('\n'), "one line");
        super::line_body(line).expect("the prefix and JSON after it")
    }

    #[test]
    fn a_line_without_the_prefix_is_not_the_surface_s() {
        assert_eq!(super::line_body("{\"id\":1}"), None);
        assert_eq!(super::line_body(&format!("{REPLY_PREFIX}not json")), None);
        assert_eq!(
            super::line_body(&format!("log {REPLY_PREFIX}{{}}")),
            None,
            "the prefix starts the line"
        );
    }

    #[test]
    fn every_line_of_the_surface_is_the_prefix_and_one_json_object() {
        assert_eq!(
            body(&hello_line("com.example.mediatagger.gpui.e2e")),
            json!({ "hello": 1, "identifier": "com.example.mediatagger.gpui.e2e" })
        );
        assert_eq!(
            body(&error_line(&refusal(r#"{"id":4,"request":"type"}"#))),
            json!({ "id": 4, "ok": false, "error": "unknown request; expected probe or idle" })
        );
        assert_eq!(
            body(&error_line(&refusal("x")))["id"],
            Value::Null,
            "a line without an id is answered without one"
        );
        assert_eq!(
            body(&failure_line(5, "the window is closed")),
            json!({ "id": 5, "ok": false, "error": "the window is closed" })
        );
    }

    fn look(draws: u64, busy: &[Busy]) -> Look {
        Look {
            draws,
            media_draws: 0,
            busy: busy.to_vec(),
        }
    }

    fn video_look(draws: u64, media_draws: u64, busy: &[Busy]) -> Look {
        Look {
            draws,
            media_draws,
            busy: busy.to_vec(),
        }
    }

    /// A playing video draws a frame every time; that alone is not drawing. A frame
    /// drawn for anything else as well is, and the video's own work is a reason.
    #[test]
    fn frames_of_a_playing_video_alone_leave_the_window_idle() {
        let mut watch = IdleWatch::new(TIMEOUT);
        assert_eq!(watch.look(FRAME, &video_look(10, 3, &[])), IdleStep::Wait);
        assert_eq!(
            watch.look(FRAME * 2, &video_look(11, 4, &[])),
            IdleStep::Idle
        );

        let mut watch = IdleWatch::new(TIMEOUT);
        assert_eq!(watch.look(FRAME, &video_look(10, 3, &[])), IdleStep::Wait);
        // Two frames drawn, one of them without a new video frame.
        assert_eq!(
            watch.look(FRAME * 2, &video_look(12, 4, &[])),
            IdleStep::Wait
        );
        assert_eq!(
            watch.look(FRAME * 3, &video_look(13, 5, &[])),
            IdleStep::Idle
        );

        let mut watch = IdleWatch::new(TIMEOUT);
        for frame in 1..10_u32 {
            let count = u64::from(frame);
            assert_eq!(
                watch.look(FRAME * frame, &video_look(count, count, &[Busy::Video])),
                IdleStep::Wait
            );
        }
        assert_eq!(
            watch.look(TIMEOUT, &video_look(10, 10, &[Busy::Video])),
            IdleStep::TimedOut(vec![Busy::Video])
        );
    }

    const TIMEOUT: Duration = Duration::from_secs(5);
    const FRAME: Duration = Duration::from_millis(16);

    #[test]
    fn idle_needs_one_whole_frame_without_a_draw_and_without_work() {
        let mut watch = IdleWatch::new(TIMEOUT);

        // The first look only sets the mark, however quiet it is.
        assert_eq!(watch.look(FRAME, &look(10, &[])), IdleStep::Wait);
        // The frame in between drew what the input changed.
        assert_eq!(watch.look(FRAME * 2, &look(11, &[])), IdleStep::Wait);
        // The next one drew nothing.
        assert_eq!(watch.look(FRAME * 3, &look(11, &[])), IdleStep::Idle);
    }

    #[test]
    fn an_input_that_changes_nothing_is_answered_after_one_frame() {
        let mut watch = IdleWatch::new(TIMEOUT);

        assert_eq!(watch.look(FRAME, &look(4, &[])), IdleStep::Wait);
        assert_eq!(watch.look(FRAME * 2, &look(4, &[])), IdleStep::Idle);
    }

    #[test]
    fn pending_work_starts_the_wait_again_even_when_nothing_is_drawn() {
        let mut watch = IdleWatch::new(TIMEOUT);

        assert_eq!(watch.look(FRAME, &look(4, &[])), IdleStep::Wait);
        assert_eq!(
            watch.look(FRAME * 2, &look(4, &[Busy::Backend])),
            IdleStep::Wait
        );
        // The work ended without a draw: this look is the mark again.
        assert_eq!(watch.look(FRAME * 3, &look(4, &[])), IdleStep::Wait);
        assert_eq!(watch.look(FRAME * 4, &look(4, &[])), IdleStep::Idle);
    }

    #[test]
    fn a_window_that_keeps_drawing_is_never_idle() {
        let mut watch = IdleWatch::new(TIMEOUT);

        for frame in 1..200_u32 {
            let waited = FRAME * frame;
            assert_eq!(
                watch.look(waited, &look(u64::from(frame), &[])),
                IdleStep::Wait
            );
        }
        assert_eq!(
            watch.look(TIMEOUT, &look(200, &[])),
            IdleStep::TimedOut(vec![Busy::Drawing])
        );
    }

    #[test]
    fn the_timeout_says_what_was_pending() {
        let mut watch = IdleWatch::new(TIMEOUT);
        assert_eq!(
            watch.look(FRAME, &look(1, &[Busy::Thumbnails])),
            IdleStep::Wait
        );

        assert_eq!(
            watch.look(TIMEOUT, &look(1, &[Busy::Thumbnails, Busy::Backend])),
            IdleStep::TimedOut(vec![Busy::Thumbnails, Busy::Backend])
        );
        assert_eq!(
            IdleWatch::new(TIMEOUT).no_frame(&look(1, &[Busy::Timers])),
            [Busy::Timers, Busy::NoFrame]
        );
    }

    #[test]
    fn an_idle_look_at_the_timeout_still_counts() {
        let mut watch = IdleWatch::new(TIMEOUT);

        assert_eq!(watch.look(FRAME, &look(1, &[])), IdleStep::Wait);
        assert_eq!(watch.look(TIMEOUT * 2, &look(1, &[])), IdleStep::Idle);
    }

    #[test]
    fn busy_reasons_have_their_own_names_and_come_sorted_once() {
        let names: Vec<_> = Busy::ALL.iter().map(|busy| busy.name()).collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), Busy::ALL.len());
        assert_eq!(
            busy_names(&[Busy::Drawing, Busy::Backend, Busy::Drawing]),
            ["backend", "drawing"]
        );
    }

    fn runtime() -> Driver<AppRuntime, RuntimeRunner> {
        Driver::new(
            AppRuntime::new(RuntimeConfig {
                theme: ThemeName::Dark,
                language: Language::En,
            }),
            RuntimeRunner::new(
                Arc::new(FakeBackend::new()),
                Arc::new(MemoryPrefsStore::default()),
            ),
            Arc::new(ManualExecutor::new()),
        )
    }

    #[test]
    fn the_model_facts_of_a_new_runtime_and_of_a_typed_search() {
        let mut driver = runtime();

        let facts = ModelFacts::of(driver.model());
        assert_eq!(facts.view, Screen::Gallery);
        assert_eq!((facts.results, facts.selected), (0, 0));
        assert!(!facts.selection_mode && facts.dialogs.is_empty() && facts.lightbox.is_none());
        assert_eq!(facts.search_text, "");

        driver.handle(RuntimeInput::Search(SearchCommand::Change(
            "cat -dog".to_owned(),
        )));
        driver.handle(RuntimeInput::OpenSettings);
        let facts = ModelFacts::of(driver.model());
        assert_eq!(facts.search_text, "cat -dog");
        assert_eq!(facts.view, Screen::Settings);
    }

    /// The names a test of a session asserts on. A change here is a change of the
    /// documented probe (`docs/development/testing.md`, "State probe").
    #[test]
    fn a_snapshot_has_the_documented_members() {
        let driver = runtime();
        let mut model = ModelFacts::of(driver.model());
        model.lightbox = Some(LightboxFacts {
            asset_id: 4,
            index: Some(3),
            file_name: "clip.mp4".to_owned(),
            kind: "video".to_owned(),
        });
        let snapshot = Snapshot {
            model: Some(model),
            window: WindowFacts {
                width: 1440,
                height: 900,
                active: true,
                focus: vec!["UiLayers Shell".to_owned(), "Gallery".to_owned()],
                layers: 1,
                modal: false,
                gallery: Some(GalleryFacts {
                    scroll_top: 12.4,
                    max_scroll: 480.0,
                    tiles: 7,
                    thumbnails_pending: 2,
                    pictures: 5,
                    picture_bytes: 3_041_280,
                    timeline: Some(TimelineFacts {
                        months: 31,
                        label: Some("August 2022".to_owned()),
                        focused: false,
                    }),
                }),
                settings: Some(SettingsFacts {
                    section: "scan",
                    scroll_top: 3.6,
                }),
                lightbox_media: Some("loading"),
                video: Some(VideoFacts {
                    state: "playing",
                    session: Some(2),
                    time: 1.26,
                    duration: 6.0,
                    muted: false,
                    volume: 0.4,
                    rate: 1.5,
                    fullscreen: false,
                    first_frame: true,
                }),
                lightbox_frame: Some(2),
                animations: 3,
                tooltip: Some("Open settings".to_owned()),
                scrollbars: vec![ScrollbarFacts {
                    name: super::scroller::SETTINGS_PAGE,
                    visible: true,
                    offset: 120.2,
                    max_offset: 900.0,
                }],
                frames: 42,
                renderer: Some(RendererFacts {
                    device: "llvmpipe (LLVM 23.1, 256 bits)".to_owned(),
                    driver: "llvmpipe".to_owned(),
                    software: true,
                }),
            },
        };

        assert_eq!(
            snapshot.to_json(),
            json!({
                "view": "gallery",
                "theme": "dark",
                "language": "en",
                "window": { "width": 1440, "height": 900, "active": true },
                "focus": ["UiLayers Shell", "Gallery"],
                "layers": { "open": 1, "modal": false },
                "dialogs": [],
                "library": { "results": 0, "loading": false, "failed": false, "scanRoots": 0 },
                "search": { "text": "", "favoritesOnly": false, "invalid": false },
                "selection": { "mode": false, "count": 0 },
                "gallery": {
                    "tileSize": 188,
                    "scrollTop": 12.0,
                    "maxScroll": 480.0,
                    "tiles": 7,
                    "thumbnailsPending": 2,
                    "pictures": 5,
                    "pictureBytes": 3_041_280,
                    "timeline": { "months": 31, "label": "August 2022", "focused": false }
                },
                "settings": { "section": "scan", "scrollTop": 4.0, "locked": false },
                "lightbox": {
                    "assetId": 4,
                    "index": 3,
                    "fileName": "clip.mp4",
                    "kind": "video",
                    "media": "loading",
                    "frame": 2,
                    "video": {
                        "state": "playing",
                        "session": 2,
                        "time": 1.3,
                        "duration": 6.0,
                        "muted": false,
                        "volume": 0.4,
                        "rate": 1.5,
                        "fullscreen": false,
                        "firstFrame": true
                    }
                },
                "tooltip": "Open settings",
                "scrollbars": [
                    { "name": "settings-page", "visible": true, "offset": 120.0, "maxOffset": 900.0 }
                ],
                "frames": 42,
                "animations": 3,
                "renderer": {
                    "device": "llvmpipe (LLVM 23.1, 256 bits)",
                    "driver": "llvmpipe",
                    "software": true
                }
            })
        );
    }

    #[test]
    fn a_gallery_without_a_rail_has_no_timeline_and_a_rail_at_rest_no_label() {
        let driver = runtime();
        let mut snapshot = Snapshot {
            model: Some(ModelFacts::of(driver.model())),
            window: WindowFacts {
                gallery: Some(GalleryFacts {
                    scroll_top: 0.0,
                    max_scroll: 0.0,
                    tiles: 7,
                    thumbnails_pending: 0,
                    pictures: 0,
                    picture_bytes: 0,
                    timeline: None,
                }),
                ..WindowFacts::default()
            },
        };
        assert_eq!(snapshot.to_json()["gallery"]["timeline"], Value::Null);

        snapshot.window.gallery.as_mut().expect("gallery").timeline = Some(TimelineFacts {
            months: 2,
            label: None,
            focused: true,
        });
        assert_eq!(
            snapshot.to_json()["gallery"]["timeline"],
            json!({ "months": 2, "label": null, "focused": true })
        );
    }

    #[test]
    fn the_kit_board_has_only_the_window_facts() {
        let snapshot = Snapshot {
            model: None,
            window: WindowFacts::default(),
        };

        assert_eq!(
            snapshot.to_json(),
            json!({
                "view": "kit",
                "window": { "width": 0, "height": 0, "active": false },
                "focus": [],
                "layers": { "open": 0, "modal": false },
                "tooltip": null,
                "scrollbars": [],
                "frames": 0,
                "animations": 0,
                "renderer": null
            })
        );
    }

    /// The line a measurement reads: three whole numbers, no unit and no fraction.
    #[test]
    fn a_frame_log_line_is_the_frame_its_start_and_its_time_in_microseconds() {
        assert_eq!(
            frame_log_line(
                42,
                Duration::from_micros(1_795_000_000_123_456),
                Duration::from_nanos(2_345_678)
            ),
            "42 1795000000123456 2345"
        );
        assert_eq!(frame_log_line(1, Duration::ZERO, Duration::ZERO), "1 0 0");
    }

    #[test]
    fn a_reply_carries_the_outcome_and_the_snapshot() {
        let snapshot = Snapshot {
            model: None,
            window: WindowFacts::default(),
        };
        let outcome = Outcome {
            idle: false,
            busy: busy_names(&[Busy::Thumbnails]),
            waited: Duration::from_millis(250),
        };

        let reply = body(&reply_line(9, &outcome, &snapshot));

        assert_eq!(reply["id"], 9);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["idle"], false);
        assert_eq!(reply["busy"], json!(["thumbnails"]));
        assert_eq!(reply["waitedMs"], 250);
        assert_eq!(reply["snapshot"]["view"], "kit");
    }
}
