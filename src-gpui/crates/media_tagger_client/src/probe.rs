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
//! model. Input goes through the display server, as a user's does. The one exception
//! is `dialog` (ADR 0063): it queues the answer the next file or folder dialog gets,
//! because no input on the private display can answer the desktop portal's dialog.
//! The adapter takes only paths inside the root that [`DIALOG_ROOT_VARIABLE`] names.
//! `locate` reads where the last frame drew a named element ([`Target`]).

use std::time::Duration;

use serde_json::{json, Map, Value};

use crate::{
    backend::MetaFilter,
    bulk::Dock,
    i18n::Language,
    lightbox::{tag_buckets_of, NavigationStatus, Shown, TagBucket},
    prefs::MotionPreference,
    runtime::{AppRuntime, View},
    search::{media_kind_value, FilterDescriptor},
    settings::Settings,
    theme::{Palette, ThemeName},
};

/// What every line of the surface on standard output starts with; every other line
/// of that stream belongs to the process log.
pub const REPLY_PREFIX: &str = "@tagrove-e2e ";
/// The version of this grammar, sent in the first line.
pub const PROTOCOL_VERSION: u64 = 1;
/// A request line longer than this is refused unread: room for a `dialog` request with
/// a few absolute paths.
pub const MAX_REQUEST_BYTES: usize = 4096;
/// The most paths one `dialog` answer carries, and the longest a path may be.
pub const MAX_DIALOG_PATHS: usize = 8;
pub const MAX_DIALOG_PATH_BYTES: usize = 1024;
/// The most dialog answers that may wait for their dialogs at once.
pub const MAX_DIALOG_ANSWERS: usize = 4;
/// The environment variable that names the directory a `dialog` answer's paths must
/// lie in: the scratch root of the driver's session (`cargo xtask gpui:control` sets
/// it, `src-gpui/xtask/src/gpui_control/env.rs`). Without it every `dialog` request is refused. Read by the adapter's E2E build
/// only (`media_tagger_gpui::control`).
pub const DIALOG_ROOT_VARIABLE: &str = "MEDIATAGGER_E2E_DIALOG_ROOT";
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Answer at once with the facts as they are.
    Probe { id: u64 },
    /// Answer once the application is idle, or when `timeout` has passed.
    Idle { id: u64, timeout: Duration },
    /// Queue the answer of the next file or folder dialog (ADR 0063).
    Dialog { id: u64, answer: DialogAnswer },
    /// Answer where the last frame drew the target `name` (ADR 0063): a name of
    /// [`Target`]'s allowlist, as [`Target::name`] writes it.
    Locate { id: u64, name: String },
}

impl Request {
    pub fn id(&self) -> u64 {
        match self {
            Self::Probe { id }
            | Self::Idle { id, .. }
            | Self::Dialog { id, .. }
            | Self::Locate { id, .. } => *id,
        }
    }
}

/// What the next file or folder dialog answers instead of opening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogAnswer {
    /// The dialog was closed without a choice.
    Cancel,
    /// These absolute paths were chosen. A dialog that takes one path takes the first.
    Paths(Vec<String>),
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
        Some("dialog") if only(&["id", "request", "cancel"]) => {
            if members.get("cancel") == Some(&Value::Bool(true)) {
                Ok(Request::Dialog {
                    id,
                    answer: DialogAnswer::Cancel,
                })
            } else {
                Err(refused("dialog takes cancel: true, or paths"))
            }
        }
        Some("dialog") if only(&["id", "request", "paths"]) => {
            let paths = members
                .get("paths")
                .and_then(Value::as_array)
                .filter(|paths| (1..=MAX_DIALOG_PATHS).contains(&paths.len()))
                .and_then(|paths| {
                    paths
                        .iter()
                        .map(|path| {
                            path.as_str()
                                .filter(|path| {
                                    path.starts_with('/')
                                        && path.len() <= MAX_DIALOG_PATH_BYTES
                                        && !path.contains('\0')
                                })
                                .map(str::to_owned)
                        })
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| refused("dialog paths are 1 to 8 absolute paths"))?;
            Ok(Request::Dialog {
                id,
                answer: DialogAnswer::Paths(paths),
            })
        }
        Some("locate") if only(&["id", "request", "name"]) => members
            .get("name")
            .and_then(Value::as_str)
            .and_then(Target::parse)
            .map(|target| Request::Locate {
                id,
                name: target.name(),
            })
            .ok_or_else(|| refused(LOCATE_GRAMMAR)),
        Some("probe" | "idle" | "dialog" | "locate") => {
            Err(refused("the request has a member it does not take"))
        }
        _ => Err(refused(
            "unknown request; expected probe, idle, dialog or locate",
        )),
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

/// The answer to a `dialog` request the surface queued: how many answers wait for
/// their dialogs now.
pub fn dialog_line(id: u64, queued: usize) -> String {
    line(json!({ "id": id, "ok": true, "queued": queued }))
}

/// What a refused `locate` request is told.
const LOCATE_GRAMMAR: &str = "locate takes the name of a target: tile:<index>, search-field, \
     settings-button, bulk-toggle, theme-card:<id>, language-field, settings-nav:<section>, \
     button:<i18n-key>, field:<id> or timeline-rail";

/// The longest name a target may have.
pub const MAX_TARGET_NAME_BYTES: usize = 160;

/// An element the views name for the E2E control surface (ADR 0063): the allowlist of
/// what a `locate` request may ask for. A view hands one to
/// `media_tagger_gpui::control::hooks::target` around the element it names; the
/// E2E build notes where the element was drawn, every other build nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target<'a> {
    /// The gallery tile of the result at this index.
    Tile(usize),
    /// The text field of the search row.
    SearchField,
    /// The settings button of the top bar.
    SettingsButton,
    /// The bulk-actions toggle of the tools row.
    BulkToggle,
    /// A theme card of the settings page, by the theme's stored name (`light`, `dark`).
    ThemeCard(&'a str),
    /// The language field of the settings page.
    LanguageField,
    /// A navigation link of the settings page, by its section's id (`scan`, `about`).
    SettingsNav(&'a str),
    /// A button, by the locale key of its label (`settings.scan.rescanAll`).
    Button(&'a str),
    /// A text field without a label key of its own, by an id: `lightbox-tag`,
    /// `dock-tag` (the tag editors' fields), `lightbox-group-key`, `lightbox-group-order`.
    Field(&'a str),
    /// The gallery's timeline rail.
    TimelineRail,
    /// A control without a label key or a text field of its own, by an id of lowercase
    /// letters, digits and dashes: a tag's row on the tags page (`tags-row-<name>`, its
    /// buttons `tags-row-<name>-edit` and `-gallery`), a category's pencil and its rename
    /// field (`tags-category-<id>-rename`, `tags-category-<id>-rename-field`), the
    /// category choices of its modal (`tag-category-none`, `tag-category-<id>`), its
    /// `tag-editor-advanced` disclosure toggle, the two
    /// segments of its colour switch (`tag-color-slot-background`, `tag-color-slot-text`),
    /// its `tag-color-default` and `tag-editor-close` buttons, the hex fields of its two
    /// pickers (`tag-text-hex`, `tag-background-hex`) and the category
    /// switch of the bulk dock (`bulk-category-switch`, `bulk-category-button`,
    /// `bulk-category-option-none`, `bulk-category-option-<id>`).
    Control(&'a str),
}

impl<'a> Target<'a> {
    /// The name a `locate` request gives: `tile:3`, `search-field`, `button:common.yes`.
    pub fn name(&self) -> String {
        match self {
            Self::Tile(index) => format!("tile:{index}"),
            Self::SearchField => "search-field".to_owned(),
            Self::SettingsButton => "settings-button".to_owned(),
            Self::BulkToggle => "bulk-toggle".to_owned(),
            Self::ThemeCard(id) => format!("theme-card:{id}"),
            Self::LanguageField => "language-field".to_owned(),
            Self::SettingsNav(section) => format!("settings-nav:{section}"),
            Self::Button(key) => format!("button:{key}"),
            Self::Field(id) => format!("field:{id}"),
            Self::TimelineRail => "timeline-rail".to_owned(),
            Self::Control(id) => format!("control:{id}"),
        }
    }

    /// The target `name` names, if it is one of the allowlist: a fixed name, or a
    /// prefix and a suffix of its own grammar (a decimal index without leading zeros,
    /// an id of lowercase letters, digits and dashes, a locale key of letters, digits,
    /// dots, dashes and underscores).
    pub fn parse(name: &'a str) -> Option<Self> {
        if name.is_empty() || name.len() > MAX_TARGET_NAME_BYTES {
            return None;
        }
        let id = |text: &str| {
            !text.is_empty()
                && text
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        };
        let key = |text: &str| {
            !text.is_empty()
                && text
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        };
        match name {
            "search-field" => return Some(Self::SearchField),
            "settings-button" => return Some(Self::SettingsButton),
            "bulk-toggle" => return Some(Self::BulkToggle),
            "language-field" => return Some(Self::LanguageField),
            "timeline-rail" => return Some(Self::TimelineRail),
            _ => {}
        }
        let (prefix, rest) = name.split_once(':')?;
        match prefix {
            "tile"
                if rest.bytes().all(|byte| byte.is_ascii_digit())
                    && !rest.is_empty()
                    && (rest == "0" || !rest.starts_with('0')) =>
            {
                rest.parse().ok().map(Self::Tile)
            }
            "theme-card" if id(rest) => Some(Self::ThemeCard(rest)),
            "settings-nav" if id(rest) => Some(Self::SettingsNav(rest)),
            "button" if key(rest) => Some(Self::Button(rest)),
            "field" if id(rest) => Some(Self::Field(rest)),
            "control" if id(rest) => Some(Self::Control(rest)),
            _ => None,
        }
    }
}

/// Where the last frame drew a target, in pixels of the window (device pixels, the
/// ones the driver's input takes), cut to what its scrollers and clips let show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Located {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The answer to a `locate` request whose target the last frame drew.
pub fn locate_line(id: u64, name: &str, located: &Located) -> String {
    let round = |value: f64| (value * 100.0).round() / 100.0;
    line(json!({
        "id": id,
        "ok": true,
        "name": name,
        "bounds": {
            "x": round(located.x),
            "y": round(located.y),
            "width": round(located.width),
            "height": round(located.height),
        },
    }))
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
    /// A tag icon is being fetched or decoded (a failed fetch's retry delay is rest).
    TagIcons,
    /// A dialog fades in or out.
    ModalFade,
    /// A structural UI transition animates (disclosure, popover, dock, sidebar, settings page).
    UiTransition,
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
    pub const ALL: [Self; 14] = [
        Self::Backend,
        Self::Replies,
        Self::Timers,
        Self::Thumbnails,
        Self::Original,
        Self::TagIcons,
        Self::ModalFade,
        Self::UiTransition,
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
            Self::TagIcons => "tag-icons",
            Self::ModalFade => "modal-fade",
            Self::UiTransition => "ui-transition",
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
    /// The palette of the theme.
    pub palette: Palette,
    pub language: Language,
    /// The user's motion preference (`"system" | "reduce" | "full"`).
    pub motion: MotionPreference,
    /// Results of the query, as the item count shows them.
    pub results: usize,
    /// The first page of a query is on its way.
    pub results_loading: bool,
    /// The query failed and the gallery shows its error.
    pub results_failed: bool,
    pub scan_roots: usize,
    /// The text of the search field (the draft).
    pub search_text: String,
    /// The media kind the segmented control shows (`media_kind_value`).
    pub search_kind: &'static str,
    /// The filters the last valid submit applied.
    pub search_applied: FilterDescriptor,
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
    /// The operation that runs or ran last.
    pub operation: Option<OperationFacts>,
    /// The scan roots: path and startup scan.
    pub roots: Vec<(String, bool)>,
    /// What a root's `name` is relative to: the session's scratch root, which the
    /// adapter sets from [`DIALOG_ROOT_VARIABLE`]. A root outside it, or every root
    /// without it, is named by its last component, so a snapshot never carries an
    /// absolute path.
    pub roots_base: Option<String>,
    /// The notices the models hold ([`Notice`]).
    pub notices: Vec<Notice>,
    /// The onboarding tutorial modal's model state (`tutorial` of a snapshot).
    pub tutorial: TutorialFacts,
}

/// Model-side state of the onboarding tutorial modal (`tutorial` of a snapshot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TutorialFacts {
    pub open: bool,
    pub completed: bool,
    pub slide: usize,
    pub slides: usize,
}

/// Window-side playback state of the onboarding tutorial modal's GIF player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TutorialPlayerFacts {
    pub playing: bool,
    pub frame: usize,
}

/// A notice, alert or error line the window shows, by its locale key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Where it shows ([`notice_source`]).
    pub source: &'static str,
    /// `info`, `warning` or `error`.
    pub level: &'static str,
    pub key: &'static str,
}

impl Notice {
    pub const fn new(source: &'static str, level: &'static str, key: &'static str) -> Self {
        Self { source, level, key }
    }
}

/// The sources a notice can name.
pub mod notice_source {
    pub const GALLERY: &str = "gallery";
    pub const SEARCH: &str = "search";
    pub const SELECTION: &str = "selection";
    pub const DOCK: &str = "dock";
    pub const LIGHTBOX: &str = "lightbox";
    pub const VIDEO: &str = "video";
    pub const ALL: [&str; 6] = [GALLERY, SEARCH, SELECTION, DOCK, LIGHTBOX, VIDEO];
}

/// A settings operation (`operation` of a snapshot).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationFacts {
    /// The operation's name (`Settings::last_operation`).
    pub name: &'static str,
    pub running: bool,
    /// The progress its section shows, while it shows one.
    pub processed: Option<usize>,
    pub total: Option<usize>,
    /// The locale key of the section's line, unless it is an error
    /// (`StatusMessage::summary_key`).
    pub summary_key: Option<&'static str>,
    /// The locale key of the section's error line (`StatusMessage::error_key`).
    pub error_key: Option<&'static str>,
}

impl OperationFacts {
    fn of(settings: &Settings) -> Option<Self> {
        let (name, section) = settings.last_operation()?;
        let status = settings.status(section);
        Some(Self {
            name,
            running: settings.is_locked(),
            processed: status.progress.as_ref().map(|progress| progress.processed),
            total: status.progress.as_ref().map(|progress| progress.total),
            summary_key: status.message.summary_key(),
            error_key: status.message.error_key(),
        })
    }
}

/// The name of a scan root in a snapshot: relative to `base` when it lies inside it,
/// else its last component.
pub fn root_name(path: &str, base: Option<&str>) -> String {
    let path = std::path::Path::new(path);
    if let Some(relative) = base.and_then(|base| path.strip_prefix(base).ok()) {
        if !relative.as_os_str().is_empty() {
            return relative.to_string_lossy().into_owned();
        }
    }
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// The names of the dialogs a snapshot can list.
pub mod dialog {
    pub const TAG_LIST: &str = "tag-list";
    pub const LIGHTBOX: &str = "lightbox";
    pub const REMOVE_ROOT: &str = "remove-root";
    pub const CLEAR_LIBRARY: &str = "clear-library";
    /// The confirmation of "Render video and GIF thumbnails again".
    pub const RERENDER_THUMBNAILS: &str = "rerender-thumbnails";
    pub const DUPLICATES: &str = "duplicates";
    pub const DUPLICATE_DELETE: &str = "duplicate-delete";
    pub const RESTORE_CONFIRM: &str = "restore-confirm";
    /// The window's: the delete confirmation of the lightbox, the dock's larger
    /// order view, and the lightbox's notice after a deletion whose file was missing
    /// or whose staged file could not be cleaned up.
    pub const DELETE_ASSET: &str = "delete-asset";
    pub const ORDER_MODAL: &str = "order-modal";
    pub const MISSING_SOURCE: &str = "missing-source";
    pub const RECOVERY: &str = "recovery";
    pub const TUTORIAL: &str = "tutorial";
    pub const ALL: [&str; 13] = [
        TAG_LIST,
        LIGHTBOX,
        REMOVE_ROOT,
        CLEAR_LIBRARY,
        RERENDER_THUMBNAILS,
        DUPLICATES,
        DUPLICATE_DELETE,
        RESTORE_CONFIRM,
        DELETE_ASSET,
        ORDER_MODAL,
        MISSING_SOURCE,
        RECOVERY,
        TUTORIAL,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub struct LightboxFacts {
    pub asset_id: i64,
    /// The place of the asset in the result, once it is known.
    pub index: Option<usize>,
    pub file_name: String,
    pub kind: String,
    /// The tags the tag editor shows (`lightbox.asset` of a snapshot): the canonical tags, or
    /// the unsaved ones while a save is pending or after it failed (see the tag-failed notice).
    pub tags: Vec<String>,
    /// `tags` by the side panel's field (`lightbox.asset.buckets`): the general field,
    /// then one per category in position order (plan "tags v2").
    pub buckets: Vec<TagBucket>,
    pub favorite: bool,
    /// The media group's key and order.
    pub group: Option<(String, Option<f64>)>,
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
        if settings.rerender_confirm_open() {
            dialogs.push(dialog::RERENDER_THUMBNAILS);
        }
        if settings.duplicate_dialog_open() {
            dialogs.push(dialog::DUPLICATES);
        }
        if settings.pending_duplicate_delete().is_some() {
            dialogs.push(dialog::DUPLICATE_DELETE);
        }
        if settings.pending_import_db_source().is_some() {
            dialogs.push(dialog::RESTORE_CONFIRM);
        }
        if lightbox.is_open() {
            dialogs.push(dialog::LIGHTBOX);
        }
        if runtime.tutorial().is_open() {
            dialogs.push(dialog::TUTORIAL);
        }
        Self {
            view: runtime.view().into(),
            theme: runtime.theme(),
            palette: runtime.palette(),
            language: runtime.language(),
            motion: runtime.motion(),
            results: query.total(),
            results_loading: runtime.library_loading(),
            results_failed: runtime.gallery_load_failed(),
            scan_roots: runtime.scan_roots().len(),
            search_text: search.filter_input().to_owned(),
            search_kind: media_kind_value(search.media_kind()),
            search_applied: search.applied().clone(),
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
                tags: lightbox.tag_editor().to_vec(),
                buckets: tag_buckets_of(lightbox.tag_editor(), lightbox.library.vocabulary()),
                favorite: selected.summary.is_favorite,
                group: selected
                    .summary
                    .media_group_key
                    .clone()
                    .map(|key| (key, selected.summary.media_group_order)),
            }),
            dialogs,
            settings_locked: settings.is_locked(),
            operation: OperationFacts::of(settings),
            roots: runtime
                .scan_roots()
                .iter()
                .map(|root| (root.path.clone(), root.auto_scan_on_startup))
                .collect(),
            roots_base: None,
            notices: model_notices(runtime),
            tutorial: TutorialFacts {
                open: runtime.tutorial().is_open(),
                completed: runtime.tutorial_completed(),
                slide: runtime.tutorial().slide_index(),
                slides: runtime.tutorial().slide_count(),
            },
        }
    }
}

/// The notices the models hold, in the order the window shows them.
fn model_notices(runtime: &AppRuntime) -> Vec<Notice> {
    use notice_source::{DOCK, GALLERY, LIGHTBOX, SEARCH, SELECTION};
    let mut notices = Vec::new();
    let mut add = |on: bool, source, level, key| {
        if on {
            notices.push(Notice::new(source, level, key));
        }
    };
    add(
        runtime.gallery_load_failed(),
        GALLERY,
        "error",
        "gallery.loadError",
    );
    add(
        runtime.gallery_favorite_failed(),
        GALLERY,
        "error",
        "lightbox.favoriteSaveFailed",
    );
    if let Some(error) = runtime.search().validation_error() {
        add(true, SEARCH, "error", error.i18n_key());
    }
    let bulk = runtime.bulk();
    if let Some(notice) = bulk.selection_notice() {
        add(
            true,
            SELECTION,
            "warning",
            Dock::notice_description_key(notice),
        );
    }
    add(
        bulk.favorite_failed(),
        DOCK,
        "error",
        "bulk.favorite.failed",
    );
    add(
        bulk.tag_details_failed(),
        DOCK,
        "error",
        "bulk.panel.tagLoadFailed",
    );
    add(
        bulk.tag_save_failed(),
        DOCK,
        "error",
        "bulk.panel.tagSaveFailed",
    );
    add(
        bulk.group_failed(),
        DOCK,
        "error",
        "bulk.panel.groupSaveFailed",
    );
    add(
        bulk.metadata_failed(),
        DOCK,
        "error",
        "bulk.panel.metadataFailed",
    );
    let lightbox = runtime.lightbox();
    if let Some(shown) = Shown::of(&lightbox) {
        if let Some(key) = shown.navigation.notice_key() {
            let level = match shown.navigation {
                NavigationStatus::Failed => "error",
                NavigationStatus::Missing => "warning",
                _ => "info",
            };
            add(true, LIGHTBOX, level, key);
        }
        add(
            shown.asset_details_failed,
            LIGHTBOX,
            "warning",
            "lightbox.assetDetailsLoadFailed",
        );
        add(
            shown.tag_details_failed,
            LIGHTBOX,
            "error",
            "lightbox.tagDetailsLoadFailed",
        );
        add(
            shown.tag_failed,
            LIGHTBOX,
            "error",
            "bulk.panel.tagSaveFailed",
        );
        add(
            shown.favorite_failed,
            LIGHTBOX,
            "error",
            "lightbox.favoriteSaveFailed",
        );
        add(
            shown.group_failed,
            LIGHTBOX,
            "error",
            "lightbox.mediaGroupSaveFailed",
        );
    }
    notices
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
    /// The bytes the animations' frames and the tiles' decoders may hold (ADR 0068).
    pub animation_memory: (usize, usize),
    /// The text of the tooltip the last frame drew.
    pub tooltip: Option<String>,
    /// The overlay scrollbars of the scrollers that are drawn.
    pub scrollbars: Vec<ScrollbarFacts>,
    /// Frames the window has drawn.
    pub frames: u64,
    /// What rasterizes the window's frames, when the platform says.
    pub renderer: Option<RendererFacts>,
    /// The lightbox's side panel, zoom and delete confirmation, while it is open.
    pub lightbox_panel: Option<PanelFacts>,
    pub lightbox_zoom: Option<ZoomFacts>,
    pub lightbox_confirm: Option<ConfirmFacts>,
    /// The bulk dock, while the gallery shows it.
    pub dock: Option<DockFacts>,
    /// The selection rectangle being dragged or waiting for its commit, in the
    /// gallery's pixels.
    pub rectangle: Option<RectangleFacts>,
    /// The notices only the views hold; the snapshot lists them after the models'.
    pub notices: Vec<Notice>,
    /// The dialogs only the views hold ([`dialog`]); listed after the models'.
    pub dialogs: Vec<&'static str>,
    /// Dialog answers that still wait for their dialogs (`dialog` requests).
    pub dialog_answers: usize,
    /// Playback state of the onboarding tutorial GIF player while open.
    pub tutorial: Option<TutorialPlayerFacts>,
}

/// The side panel of the lightbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelFacts {
    /// Drawn in place and taking input.
    pub open: bool,
    /// The panel is a drawer over the media (a narrow window).
    pub drawer: bool,
}

/// The zoom of the lightbox's picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZoomFacts {
    pub factor: f64,
    pub pan_x: f64,
    pub pan_y: f64,
}

/// The delete confirmation of the lightbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfirmFacts {
    pub open: bool,
    /// The typed text is the confirmation word of the language.
    pub typed_ok: bool,
}

/// The bulk dock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockFacts {
    /// `tags` or `group`.
    pub tab: &'static str,
    pub tag_draft: String,
    /// The category the tag field works in (`None`: the tags without one).
    pub tag_category: Option<i64>,
    pub group_key: String,
    /// The file names of the order board (the larger view's while it is open), in
    /// their order; names not loaded yet are empty.
    pub board: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectangleFacts {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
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
    /// The playback-rate menu is open.
    pub speed_menu: bool,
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
    /// The id of the page shown, which the navigation marks.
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

/// The applied filters of the search (`search.applied`).
fn applied_json(applied: &FilterDescriptor) -> Value {
    json!({
        "include": applied.include,
        "exclude": applied.exclude,
        "meta": applied.meta_filter.as_ref().map_or(Value::Null, |meta| match meta {
            MetaFilter::HasNoTags { tag_count } => json!({ "tags": tag_count }),
            MetaFilter::GroupName { group_name } => json!({ "group": group_name }),
        }),
        "kind": media_kind_value(applied.media_kind),
        "favoritesOnly": applied.favorites_only,
    })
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
            "animationMemory".into(),
            json!({
                "frames": window.animation_memory.0,
                "tileDecoders": window.animation_memory.1,
            }),
        );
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
        root.insert("dialogAnswers".into(), json!(window.dialog_answers));
        if let Some(model) = &self.model {
            root.insert("theme".into(), json!(model.theme.css_name()));
            root.insert("palette".into(), json!(model.palette.css_name()));
            root.insert("language".into(), json!(model.language.code()));
            root.insert("motion".into(), json!(model.motion.css_name()));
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
                    "kind": model.search_kind,
                    "favoritesOnly": model.favorites_only,
                    "invalid": model.search_invalid,
                    "applied": applied_json(&model.search_applied),
                }),
            );
            root.insert(
                "selection".into(),
                json!({
                    "mode": model.selection_mode,
                    "count": model.selected,
                    "rectangle": window.rectangle.map_or(Value::Null, |rectangle| {
                        json!({
                            "left": number(rectangle.left),
                            "top": number(rectangle.top),
                            "width": number(rectangle.width),
                            "height": number(rectangle.height),
                        })
                    }),
                }),
            );
            let dialogs: Vec<&str> = model
                .dialogs
                .iter()
                .chain(&window.dialogs)
                .copied()
                .collect();
            root.insert("dialogs".into(), json!(dialogs));
            root.insert(
                "notices".into(),
                model
                    .notices
                    .iter()
                    .chain(&window.notices)
                    .map(|notice| {
                        json!({ "source": notice.source, "level": notice.level, "key": notice.key })
                    })
                    .collect(),
            );
            root.insert(
                "operation".into(),
                model.operation.as_ref().map_or(Value::Null, |operation| {
                    json!({
                        "name": operation.name,
                        "running": operation.running,
                        "processed": operation.processed,
                        "total": operation.total,
                        "summaryKey": operation.summary_key,
                        "errorKey": operation.error_key,
                    })
                }),
            );
            root.insert(
                "dock".into(),
                window.dock.as_ref().map_or(Value::Null, |dock| {
                    json!({
                        "tab": dock.tab,
                        "tagDraft": dock.tag_draft,
                        "tagCategory": dock.tag_category,
                        "groupKey": dock.group_key,
                        "board": dock.board,
                    })
                }),
            );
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
                        "roots": model
                            .roots
                            .iter()
                            .map(|(path, auto_scan)| json!({
                                "name": root_name(path, model.roots_base.as_deref()),
                                "autoScan": auto_scan,
                            }))
                            .collect::<Vec<_>>(),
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
                        "asset": {
                            "tags": lightbox.tags,
                            "buckets": lightbox
                                .buckets
                                .iter()
                                .map(|bucket| json!({
                                    "category": bucket.field.category(),
                                    "name": bucket.name,
                                    "tags": bucket.tags,
                                }))
                                .collect::<Vec<_>>(),
                            "favorite": lightbox.favorite,
                            "group": lightbox.group.as_ref().map_or(Value::Null, |(key, order)| {
                                json!({ "key": key, "order": order })
                            }),
                        },
                        "panel": window.lightbox_panel.map_or(Value::Null, |panel| {
                            json!({ "open": panel.open, "drawer": panel.drawer })
                        }),
                        "zoom": window.lightbox_zoom.map_or(Value::Null, |zoom| {
                            json!({
                                // Hundredths of the factor, whole pixels of the pan.
                                "factor": (zoom.factor * 100.0).round() / 100.0,
                                "panX": number(zoom.pan_x),
                                "panY": number(zoom.pan_y),
                            })
                        }),
                        "confirm": window.lightbox_confirm.map_or(Value::Null, |confirm| {
                            json!({ "open": confirm.open, "typedOk": confirm.typed_ok })
                        }),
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
                                "speedMenu": video.speed_menu,
                            })
                        }),
                    })
                }),
            );
            root.insert(
                "tutorial".into(),
                json!({
                    "open": model.tutorial.open,
                    "completed": model.tutorial.completed,
                    "slide": model.tutorial.slide,
                    "slides": model.tutorial.slides,
                    "playing": window.tutorial.is_some_and(|player| player.playing),
                    "frame": window.tutorial.map(|player| player.frame),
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
        busy_names, dialog_line, error_line, failure_line, frame_log_line, hello_line, locate_line,
        parse_request, reply_line, root_name, Busy, ConfirmFacts, DialogAnswer, DockFacts,
        GalleryFacts, IdleStep, IdleWatch, LightboxFacts, Located, Look, ModelFacts, Notice,
        OperationFacts, Outcome, PanelFacts, RectangleFacts, RendererFacts, Request, RequestError,
        Screen, ScrollbarFacts, SettingsFacts, Snapshot, Target, TimelineFacts, VideoFacts,
        WindowFacts, ZoomFacts, MAX_DIALOG_PATHS, MAX_REQUEST_BYTES, MAX_REQUEST_ID, REPLY_PREFIX,
    };
    use crate::lightbox::{TagBucket, TagField};
    use crate::{
        backend::{BackendError, FakeBackend},
        exec::ManualExecutor,
        i18n::Language,
        model::Driver,
        prefs::MemoryPrefsStore,
        runtime::{AppRuntime, RuntimeConfig, RuntimeInput, RuntimeRunner},
        search::SearchCommand,
        settings::SettingsCommand,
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
                .map(|request| request.id()),
            Ok(MAX_REQUEST_ID)
        );
    }

    /// The line limit is on bytes of the whole line: a request padded to exactly
    /// the limit is read, one byte more is refused before it is parsed.
    #[test]
    fn a_request_line_of_exactly_the_limit_is_read() {
        let request = r#"{"id":1,"request":"probe"}"#;
        let at_limit = format!("{request}{}", " ".repeat(MAX_REQUEST_BYTES - request.len()));
        assert_eq!(at_limit.len(), MAX_REQUEST_BYTES);
        assert_eq!(parse_request(&at_limit), Ok(Request::Probe { id: 1 }));

        let over = format!("{at_limit} ");
        assert_eq!(
            refusal(&over),
            RequestError {
                id: None,
                reason: "the request line is too long"
            }
        );
    }

    /// A known request with a member it does not take is told so; only a request
    /// that is not known is told to be unknown.
    #[test]
    fn a_member_a_request_does_not_take_is_named_apart_from_an_unknown_request() {
        for line in [
            r#"{"id":3,"request":"probe","timeoutMs":5}"#,
            r#"{"id":3,"request":"idle","timeoutMs":5,"input":"x"}"#,
            r#"{"id":3,"request":"dialog","cancel":true,"paths":["/a"]}"#,
            r#"{"id":3,"request":"locate","name":"tile:0","timeoutMs":5}"#,
        ] {
            assert_eq!(
                refusal(line),
                RequestError {
                    id: Some(3),
                    reason: "the request has a member it does not take"
                },
                "{line}"
            );
        }
        for line in [
            r#"{"id":3,"request":"click"}"#,
            r#"{"id":3,"request":7}"#,
            r#"{"id":3}"#,
        ] {
            assert_eq!(
                refusal(line),
                RequestError {
                    id: Some(3),
                    reason: "unknown request; expected probe, idle, dialog or locate"
                },
                "{line}"
            );
        }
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

    /// ADR 0063: the one request that changes something, and only what the next file
    /// or folder dialog answers.
    #[test]
    fn a_dialog_answer_is_parsed_and_everything_odd_about_it_refused() {
        assert_eq!(
            parse_request(r#"{"id":2,"request":"dialog","cancel":true}"#),
            Ok(Request::Dialog {
                id: 2,
                answer: DialogAnswer::Cancel
            })
        );
        assert_eq!(
            parse_request(r#"{"id":3,"request":"dialog","paths":["/s/media/a.csv","/s/b"]}"#),
            Ok(Request::Dialog {
                id: 3,
                answer: DialogAnswer::Paths(vec!["/s/media/a.csv".to_owned(), "/s/b".to_owned()])
            })
        );
        let many = format!(
            r#"{{"id":4,"request":"dialog","paths":[{}]}}"#,
            [r#""/s/x""#; MAX_DIALOG_PATHS + 1].join(",")
        );
        for line in [
            r#"{"id":4,"request":"dialog"}"#,
            r#"{"id":4,"request":"dialog","cancel":false}"#,
            r#"{"id":4,"request":"dialog","cancel":"yes"}"#,
            r#"{"id":4,"request":"dialog","paths":[]}"#,
            r#"{"id":4,"request":"dialog","paths":"/s/a"}"#,
            r#"{"id":4,"request":"dialog","paths":["relative/a"]}"#,
            r#"{"id":4,"request":"dialog","paths":[7]}"#,
            r#"{"id":4,"request":"dialog","paths":["/s/a"],"cancel":true}"#,
            r#"{"id":4,"request":"dialog","paths":["/s/a"],"kind":"save"}"#,
            many.as_str(),
        ] {
            assert_eq!(refusal(line).id, Some(4), "{line}");
        }
        assert_eq!(
            body(&dialog_line(5, 2)),
            json!({ "id": 5, "ok": true, "queued": 2 })
        );
    }

    /// ADR 0063: `locate` takes a name of the allowlist only, written as the views
    /// write it, and its answer is the bounds in window pixels.
    #[test]
    fn a_locate_request_takes_the_allowlist_and_nothing_else() {
        for (name, target) in [
            ("tile:0", Target::Tile(0)),
            ("tile:1204", Target::Tile(1204)),
            ("search-field", Target::SearchField),
            ("settings-button", Target::SettingsButton),
            ("bulk-toggle", Target::BulkToggle),
            ("theme-card:light", Target::ThemeCard("light")),
            ("language-field", Target::LanguageField),
            (
                "settings-nav:import-export",
                Target::SettingsNav("import-export"),
            ),
            (
                "button:settings.scan.rescanAll",
                Target::Button("settings.scan.rescanAll"),
            ),
            ("timeline-rail", Target::TimelineRail),
            ("field:lightbox-tag", Target::Field("lightbox-tag")),
            ("control:tags-row-dana", Target::Control("tags-row-dana")),
            (
                "control:tags-row-dana-gallery",
                Target::Control("tags-row-dana-gallery"),
            ),
            (
                "control:tags-category-2-rename-field",
                Target::Control("tags-category-2-rename-field"),
            ),
            (
                "control:tag-category-none",
                Target::Control("tag-category-none"),
            ),
            (
                "control:tag-editor-advanced",
                Target::Control("tag-editor-advanced"),
            ),
        ] {
            assert_eq!(Target::parse(name), Some(target), "{name}");
            assert_eq!(target.name(), name);
            assert_eq!(
                parse_request(&format!(r#"{{"id":6,"request":"locate","name":"{name}"}}"#)),
                Ok(Request::Locate {
                    id: 6,
                    name: name.to_owned()
                })
            );
        }
        let at_limit = format!(
            "button:{}",
            "a".repeat(super::MAX_TARGET_NAME_BYTES - "button:".len())
        );
        assert_eq!(at_limit.len(), super::MAX_TARGET_NAME_BYTES);
        assert_eq!(
            Target::parse(&at_limit),
            Some(Target::Button(&at_limit["button:".len()..]))
        );
        let long = format!("{at_limit}a");
        assert_eq!(long.len(), super::MAX_TARGET_NAME_BYTES + 1);
        for name in [
            "",
            "tile",
            "tile:",
            "tile:01",
            "tile:-1",
            "tile:1.5",
            "tile:99999999999999999999999",
            "search-field:1",
            "Search-field",
            "theme-card:",
            "theme-card:Dark",
            "settings-nav:../x",
            "button:",
            "button:a b",
            "button:a/b",
            "field:",
            "field:Lightbox",
            "control:",
            "control:Tags-row",
            "control:a b",
            "lightbox:close",
            long.as_str(),
        ] {
            assert_eq!(Target::parse(name), None, "{name:?}");
            let line = format!(r#"{{"id":7,"request":"locate","name":{}}}"#, json!(name));
            assert_eq!(refusal(&line).id, Some(7), "{line}");
        }
        for line in [
            r#"{"id":8,"request":"locate"}"#,
            r#"{"id":8,"request":"locate","name":3}"#,
            r#"{"id":8,"request":"locate","name":"tile:0","timeoutMs":5}"#,
        ] {
            assert_eq!(refusal(line).id, Some(8), "{line}");
        }
        assert_eq!(
            body(&locate_line(
                9,
                "tile:2",
                &Located {
                    x: 10.0,
                    y: 20.004,
                    width: 30.5,
                    height: 1.0 / 3.0
                }
            )),
            json!({
                "id": 9,
                "ok": true,
                "name": "tile:2",
                "bounds": { "x": 10.0, "y": 20.0, "width": 30.5, "height": 0.33 }
            })
        );
    }

    #[test]
    fn a_root_is_named_relative_to_the_scratch_root_or_by_its_last_component() {
        let base = Some("/tmp/scratch");
        assert_eq!(root_name("/tmp/scratch/media/a", base), "media/a");
        assert_eq!(root_name("/srv/library/Pictures", base), "Pictures");
        assert_eq!(
            root_name("/tmp/scratchy/x", base),
            "x",
            "a component, not a prefix"
        );
        assert_eq!(root_name("/tmp/scratch/media", None), "media");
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
            json!({
                "id": 4,
                "ok": false,
                "error": "unknown request; expected probe, idle, dialog or locate"
            })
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
    fn a_first_look_at_the_timeout_with_nothing_pending_names_the_drawing() {
        let mut watch = IdleWatch::new(TIMEOUT);

        assert_eq!(
            watch.look(TIMEOUT, &look(1, &[])),
            IdleStep::TimedOut(vec![Busy::Drawing])
        );
    }

    #[test]
    fn a_timeout_after_a_draw_names_the_pending_work_and_the_drawing() {
        let mut watch = IdleWatch::new(TIMEOUT);
        assert_eq!(watch.look(FRAME, &look(1, &[])), IdleStep::Wait);

        assert_eq!(
            watch.look(TIMEOUT, &look(2, &[Busy::Backend])),
            IdleStep::TimedOut(vec![Busy::Backend, Busy::Drawing])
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
        assert_eq!(Busy::UiTransition.name(), "ui-transition");
        assert_eq!(
            busy_names(&[
                Busy::Drawing,
                Busy::UiTransition,
                Busy::Backend,
                Busy::Drawing
            ]),
            ["backend", "ui-transition", "drawing"]
        );
    }

    fn runtime() -> Driver<AppRuntime, RuntimeRunner> {
        Driver::new(
            AppRuntime::new(RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: true,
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
        assert_eq!((facts.operation, facts.notices), (None, Vec::new()));
        assert_eq!(facts.search_kind, "all");
        assert!(
            facts.search_applied.include.is_empty(),
            "typed, not applied"
        );

        // A refused submit is a notice of the search, by its key.
        driver.handle(RuntimeInput::Search(SearchCommand::ApplyInput(
            "tags cat".to_owned(),
        )));
        let facts = ModelFacts::of(driver.model());
        assert_eq!(
            facts.notices,
            [Notice::new(
                "search",
                "error",
                "search.errors.metaTagRequiresSolo"
            )]
        );

        // An operation that runs is named, with its section's line.
        driver.handle(RuntimeInput::settings(SettingsCommand::RescanAll));
        let operation = ModelFacts::of(driver.model())
            .operation
            .expect("the rescan runs");
        assert_eq!((operation.name, operation.running), ("rescan", true));
        assert_eq!(operation.error_key, None);
    }

    /// A failed lookup of the shown asset's position is an error notice of the
    /// lightbox, a missing asset a warning; both by the key of the status.
    #[test]
    fn a_lightbox_navigation_failure_is_an_error_and_a_missing_asset_a_warning() {
        use crate::lightbox::LightboxCommand;
        use media_tagger_core::models::{
            AssetQueryPositionResult, AssetSummary, StartAssetQueryResult,
        };

        fn summary(id: i64) -> AssetSummary {
            AssetSummary {
                id,
                file_name: format!("{id}.png"),
                preview_path: None,
                kind: "image".into(),
                modified_at: 1,
                width: Some(100),
                height: Some(80),
                duration_ms: None,
                thumb_version: "0123456789abcdef".into(),
                is_favorite: false,
                media_group_key: None,
                media_group_order: None,
            }
        }
        fn navigation_notices(driver: &Driver<AppRuntime, RuntimeRunner>) -> Vec<Notice> {
            ModelFacts::of(driver.model())
                .notices
                .into_iter()
                .filter(|notice| notice.key.starts_with("lightbox.navigation."))
                .collect()
        }
        fn settle(driver: &mut Driver<AppRuntime, RuntimeRunner>, executor: &ManualExecutor) {
            while executor.run_all() > 0 || driver.pump() > 0 {}
        }

        let backend = Arc::new(FakeBackend::new());
        backend
            .on_start_asset_query(|_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: 3,
                    offset: 0,
                    items: (1..=3).map(summary).collect(),
                })
            })
            .on_get_asset_query_position(|_, _| Ok(AssetQueryPositionResult::Missing));
        let executor = Arc::new(ManualExecutor::new());
        let mut driver = Driver::new(
            AppRuntime::new(RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: true,
            }),
            RuntimeRunner::new(backend.clone(), Arc::new(MemoryPrefsStore::default())),
            executor.clone(),
        );
        driver.handle(RuntimeInput::RefreshLibrary);
        settle(&mut driver, &executor);
        driver.handle(RuntimeInput::lightbox(LightboxCommand::Select {
            asset: Box::new(summary(1)),
            index: None,
        }));
        settle(&mut driver, &executor);
        assert_eq!(navigation_notices(&driver), []);

        // The refreshed result no longer holds the shown asset.
        backend.on_start_asset_query(|_| {
            Ok(StartAssetQueryResult::Ready {
                session_id: 2,
                revision: 2,
                total: 0,
                offset: 0,
                items: Vec::new(),
            })
        });
        driver.handle(RuntimeInput::RefreshLibrary);
        settle(&mut driver, &executor);
        assert_eq!(
            navigation_notices(&driver),
            [Notice::new(
                "lightbox",
                "warning",
                "lightbox.navigation.missing"
            )]
        );

        backend.on_get_asset_query_position(|_, _| Err(BackendError::rejected("position")));
        driver.handle(RuntimeInput::lightbox(LightboxCommand::RetryNavigation));
        settle(&mut driver, &executor);
        assert_eq!(
            navigation_notices(&driver),
            [Notice::new(
                "lightbox",
                "error",
                "lightbox.navigation.failed"
            )]
        );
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
            tags: vec!["beach".to_owned(), "sunset".to_owned()],
            buckets: vec![
                TagBucket {
                    field: TagField::General,
                    name: None,
                    tags: vec!["beach".to_owned()],
                },
                TagBucket {
                    field: TagField::Category(2),
                    name: Some("Places".to_owned()),
                    tags: vec!["sunset".to_owned()],
                },
            ],
            favorite: true,
            group: Some(("trip".to_owned(), Some(2.0))),
        });
        model.operation = Some(OperationFacts {
            name: "rescan",
            running: true,
            processed: Some(3),
            total: Some(9),
            summary_key: Some("settings.progress.scanning"),
            error_key: None,
        });
        model.roots = vec![
            ("/scratch/session/media/holiday".to_owned(), true),
            ("/elsewhere/archive".to_owned(), false),
        ];
        model.roots_base = Some("/scratch/session".to_owned());
        model.notices = vec![Notice::new("gallery", "error", "gallery.loadError")];
        model.dialogs = vec![super::dialog::LIGHTBOX];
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
                    speed_menu: true,
                }),
                lightbox_frame: Some(2),
                animations: 3,
                animation_memory: (268_435_456, 134_217_728),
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
                lightbox_panel: Some(PanelFacts {
                    open: true,
                    drawer: false,
                }),
                lightbox_zoom: Some(ZoomFacts {
                    factor: 1.256,
                    pan_x: -12.4,
                    pan_y: 30.6,
                }),
                lightbox_confirm: Some(ConfirmFacts {
                    open: true,
                    typed_ok: false,
                }),
                dock: Some(DockFacts {
                    tab: "group",
                    tag_draft: "sea".to_owned(),
                    tag_category: Some(2),
                    group_key: "trip".to_owned(),
                    board: vec!["a.png".to_owned(), "b.png".to_owned()],
                }),
                rectangle: Some(RectangleFacts {
                    left: 10.2,
                    top: 20.0,
                    width: 100.6,
                    height: 50.0,
                }),
                notices: vec![Notice::new(
                    "lightbox",
                    "error",
                    "lightbox.favoriteSaveFailed",
                )],
                dialogs: vec![super::dialog::DELETE_ASSET],
                dialog_answers: 1,
                tutorial: Some(super::TutorialPlayerFacts {
                    playing: true,
                    frame: 3,
                }),
            },
        };

        assert_eq!(
            snapshot.to_json(),
            json!({
                "view": "gallery",
                "theme": "dark",
                "palette": "indigo",
                "language": "en",
                "motion": "system",
                "window": { "width": 1440, "height": 900, "active": true },
                "focus": ["UiLayers Shell", "Gallery"],
                "layers": { "open": 1, "modal": false },
                "dialogs": ["lightbox", "delete-asset"],
                "dialogAnswers": 1,
                "notices": [
                    { "source": "gallery", "level": "error", "key": "gallery.loadError" },
                    { "source": "lightbox", "level": "error", "key": "lightbox.favoriteSaveFailed" }
                ],
                "operation": {
                    "name": "rescan",
                    "running": true,
                    "processed": 3,
                    "total": 9,
                    "summaryKey": "settings.progress.scanning",
                    "errorKey": null
                },
                "library": { "results": 0, "loading": false, "failed": false, "scanRoots": 0 },
                "search": {
                    "text": "",
                    "kind": "all",
                    "favoritesOnly": false,
                    "invalid": false,
                    "applied": {
                        "include": [],
                        "exclude": [],
                        "meta": null,
                        "kind": "all",
                        "favoritesOnly": false
                    }
                },
                "selection": {
                    "mode": false,
                    "count": 0,
                    "rectangle": { "left": 10.0, "top": 20.0, "width": 101.0, "height": 50.0 }
                },
                "dock": {
                    "tab": "group",
                    "tagDraft": "sea",
                    "tagCategory": 2,
                    "groupKey": "trip",
                    "board": ["a.png", "b.png"]
                },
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
                "settings": {
                    "section": "scan",
                    "scrollTop": 4.0,
                    "locked": false,
                    "roots": [
                        { "name": "media/holiday", "autoScan": true },
                        { "name": "archive", "autoScan": false }
                    ]
                },
                "lightbox": {
                    "assetId": 4,
                    "index": 3,
                    "fileName": "clip.mp4",
                    "kind": "video",
                    "asset": {
                        "tags": ["beach", "sunset"],
                        "buckets": [
                            { "category": null, "name": null, "tags": ["beach"] },
                            { "category": 2, "name": "Places", "tags": ["sunset"] }
                        ],
                        "favorite": true,
                        "group": { "key": "trip", "order": 2.0 }
                    },
                    "panel": { "open": true, "drawer": false },
                    "zoom": { "factor": 1.26, "panX": -12.0, "panY": 31.0 },
                    "confirm": { "open": true, "typedOk": false },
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
                        "firstFrame": true,
                        "speedMenu": true
                    }
                },
                "tooltip": "Open settings",
                "scrollbars": [
                    { "name": "settings-page", "visible": true, "offset": 120.0, "maxOffset": 900.0 }
                ],
                "frames": 42,
                "animations": 3,
                "animationMemory": { "frames": 268_435_456, "tileDecoders": 134_217_728 },
                "renderer": {
                    "device": "llvmpipe (LLVM 23.1, 256 bits)",
                    "driver": "llvmpipe",
                    "software": true
                },
                "tutorial": {
                    "open": false,
                    "completed": true,
                    "slide": 0,
                    "slides": 12,
                    "playing": true,
                    "frame": 3
                }
            })
        );
    }

    #[test]
    fn tutorial_facts_report_open_state_and_dialog_entry() {
        let mut driver = Driver::new(
            AppRuntime::new(RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: false,
            }),
            RuntimeRunner::new(
                Arc::new(FakeBackend::new()),
                Arc::new(MemoryPrefsStore::default()),
            ),
            Arc::new(ManualExecutor::new()),
        );
        let facts = ModelFacts::of(driver.model());
        assert_eq!(facts.dialogs, [super::dialog::TUTORIAL]);
        assert!(facts.tutorial.open && !facts.tutorial.completed);
        assert_eq!((facts.tutorial.slide, facts.tutorial.slides), (0, 12));

        driver.handle(RuntimeInput::Tutorial(crate::tutorial::TutorialInput::Next));
        let facts = ModelFacts::of(driver.model());
        assert_eq!(facts.tutorial.slide, 1);

        driver.handle(RuntimeInput::Tutorial(
            crate::tutorial::TutorialInput::Dismiss,
        ));
        let facts = ModelFacts::of(driver.model());
        assert!(facts.dialogs.is_empty());
        assert!(!facts.tutorial.open && facts.tutorial.completed);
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
                "animationMemory": { "frames": 0, "tileDecoders": 0 },
                "renderer": null,
                "dialogAnswers": 0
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
