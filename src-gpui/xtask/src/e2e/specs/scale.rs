//! The scale spec (port of `e2e/gpui/specs/scale.js`), the scale tier of `cargo xtask
//! test:e2e:gpui` (WP-9 of the E2E coverage plan): a soak of the real video player and
//! measurements on a large generated library, through the real window. It runs only with
//! MEDIATAGGER_E2E_SCALE=1; a run of this tier alone is a measurement session (the release
//! build and a frame log, `select::session_start_arguments`).
//!
//! Results are observational (decision 4 of the plan): every measurement is written to
//! `artifacts/gpui-e2e/scale/<run>/<case>.json` and fails nothing, except the PERF-1 gate of
//! 200 ms, which applies only with MEDIATAGGER_E2E_PERF_STRICT=1. What the steps assert is that
//! the application did what was asked (counts, positions, a played video), not how fast. The
//! times of a round trip (`roundTripMs`) are not comparable with those of the JavaScript
//! runner: a command no longer starts a `node` process.

use std::{
    fs,
    path::PathBuf,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Map, Value};

use super::{
    super::{
        context::Cx,
        launcher::say,
        libmpv,
        select::{Check, Spec, Step, Tier},
        snap::{check, check_eq, Snap},
    },
    common::{close_lightbox, is_greater, js_round, locate, num, px, sleep_ms, Rect},
};
use crate::{
    fsx,
    gpui_control::{daemon::iso_time, js_json},
    measure::{
        frames::{frame_stats, parse_frame_log, percentile},
        number,
    },
    seed::large::LARGE_SEED_MAX,
    session_files,
};

pub const FILES_VARIABLE: &str = "MEDIATAGGER_E2E_SCALE_FILES";
pub const STRICT_VARIABLE: &str = "MEDIATAGGER_E2E_PERF_STRICT";
pub const DEFAULT_FILES: usize = 100_000;
// The large seed lies one second a file back from 2020-01-01T12:30:00Z, so from 45,001 files
// on it spans two months and the gallery draws its timeline rail, which the deep jumps press.
pub const MIN_FILES: usize = 50_000;
// PERF-1: a Shift-click that spans this many positions (the most that become IDs).
pub const RANGE: usize = 10_000;
pub const SHIFT_CLICK_LIMIT_MS: i64 = 200;
// VID-18: rate changes and reopenings of the soak.
pub const SOAK_CYCLES: usize = 30;
// The rates of the speed menu, in its order (PLAYBACK_RATES of the client).
pub const RATES: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
// PERF-4: the stops of the route, as shares of the rail's height; none is a stop of PERF-7.
pub const ROUTE_FRACTIONS: [f64; 8] = [0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.35, 0.4];
// PERF-6: wheel turns of a fling, alternately down and up.
pub const FLINGS: [i64; 6] = [50, -50, 50, -50, 50, -50];
// PERF-7: where the rail is pressed on an unseen part of the library, as a share of its height.
pub const DEEP_FRACTIONS: [f64; 3] = [0.6, 0.75, 0.9];
// Where the wheel turns: the middle of the gallery's tiles.
const WHEEL_POINT: [&str; 2] = ["720", "520"];
const POLL_MS: u64 = 1000;
const INDEX_TIMEOUT_MS: u128 = 30 * 60_000;
// The two MP4s of the control seed (gallery-default), in gallery order.
pub const SOAK_TILES: [usize; 2] = [5, 6];

pub static SCALE: Spec = Spec {
    name: "scale",
    tier: Tier::Scale,
    scenario: "shell-empty",
    steps: &[
        Step {
            name: "a generated library is indexed from the settings page",
            run: index,
        },
        Step {
            name: "PERF-7: the viewport's previews after a start and after deep jumps into an empty cache",
            run: perf_7,
        },
        Step {
            name: "PERF-4: previews on the first visit of a route and on the revisit of the same route",
            run: perf_4,
        },
        Step {
            name: "PERF-6: flings over warm previews settle, with the frame gaps of the frame log",
            run: perf_6,
        },
        Step {
            name: "PERF-1: a Shift-click of 10,000 positions deep in the library",
            run: perf_1,
        },
        Step {
            name: "VID-18: thirty rate changes and reopenings keep the video's frames advancing",
            run: vid_18,
        },
    ],
};

/// The number of files of the generated library: the variable, a whole number in range, or the
/// default.
pub fn scale_files_from(text: Option<&str>) -> Result<usize, String> {
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return Ok(DEFAULT_FILES);
    };
    let count = if text.bytes().all(|byte| byte.is_ascii_digit()) {
        text.parse::<usize>().ok()
    } else {
        None
    };
    match count {
        Some(count) if (MIN_FILES..=LARGE_SEED_MAX).contains(&count) => Ok(count),
        _ => Err(format!(
            "{FILES_VARIABLE} is a whole number from {MIN_FILES} to {LARGE_SEED_MAX}, not {}",
            fsx::json_string(text)
        )),
    }
}

fn scale_files() -> Result<usize, String> {
    scale_files_from(std::env::var(FILES_VARIABLE).ok().as_deref())
}

fn strict() -> bool {
    std::env::var(STRICT_VARIABLE).is_ok_and(|value| value == "1")
}

/// What the steps share: the run's results folder, the library and the grid's measures. The
/// state of the spec in the context starts empty with each run of the spec.
#[derive(Default)]
struct ScaleRun {
    directory: Option<PathBuf>,
    files: Option<usize>,
    geometry: Option<Geometry>,
}

/// The grid's measures at the top of the library.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Geometry {
    columns: usize,
    stride: f64,
    tile_height: f64,
    first_row_y: f64,
    step_px: f64,
}

impl Geometry {
    fn to_json(self) -> Value {
        json!({
            "columns": self.columns,
            "stride": number(self.stride),
            "tileHeight": number(self.tile_height),
            "firstRowY": number(self.first_row_y),
            "stepPx": number(self.step_px),
        })
    }
}

fn geometry(cx: &mut Cx<'_>) -> Check<Geometry> {
    cx.state::<ScaleRun>()
        .geometry
        .ok_or_else(|| "the grid was not measured".to_owned())
}

fn files(cx: &mut Cx<'_>) -> Check<usize> {
    cx.state::<ScaleRun>()
        .files
        .ok_or_else(|| "the library was not generated".to_owned())
}

/// The folder of this run's results: `artifacts/gpui-e2e/scale/<ISO time, ":" and "." as "-">`.
fn results_directory(cx: &mut Cx<'_>) -> Check<PathBuf> {
    let root = cx.root().to_path_buf();
    let run = cx.state::<ScaleRun>();
    if run.directory.is_none() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(0));
        run.directory = Some(
            root.join("artifacts")
                .join("gpui-e2e")
                .join("scale")
                .join(iso_time(now).replace([':', '.'], "-")),
        );
    }
    run.directory
        .clone()
        .ok_or_else(|| "no results folder".to_owned())
}

/// The case's measurements as `<case>.json`: `{case, files, ...value}`, two spaces and a final
/// newline; a line on standard output says where.
fn record(cx: &mut Cx<'_>, name: &str, value: Value) -> Check {
    let directory = results_directory(cx)?;
    let count = cx.state::<ScaleRun>().files;
    fs::create_dir_all(&directory)
        .map_err(|error| fsx::node_message(&error, "mkdir", &directory))?;
    let file = directory.join(format!("{name}.json"));
    let mut object = Map::new();
    object.insert("case".to_owned(), json!(name));
    object.insert(
        "files".to_owned(),
        count.map_or(Value::Null, |count| json!(count)),
    );
    if let Value::Object(members) = value {
        for (key, member) in members {
            object.insert(key, member);
        }
    }
    let text =
        serde_json::to_string_pretty(&Value::Object(object)).map_err(|error| error.to_string())?;
    fs::write(&file, format!("{text}\n"))
        .map_err(|error| fsx::node_message(&error, "open", &file))?;
    say(&format!(
        "# scale: {name} -> {}",
        fsx::relative(cx.root(), &file)
    ));
    Ok(())
}

/// One command and the time the round trip took in this process, besides the answer's
/// `waitedMs` (input sent until the application was idle again).
fn timed(cx: &mut Cx<'_>, name: &str, args: &[&str]) -> Check<(Snap, i64)> {
    let started = Instant::now();
    let value = cx.cmd(name, args)?;
    Ok((value, started.elapsed().as_millis() as i64))
}

/// Polls the snapshot until `ready(snapshot)` holds; for work longer than one wait may last.
fn until(
    cx: &mut Cx<'_>,
    what: &str,
    ready: impl Fn(&Snap) -> bool,
    timeout_ms: u128,
) -> Check<Snap> {
    let started = Instant::now();
    loop {
        let snapshot = cx.probe()?;
        if ready(&snapshot) {
            return Ok(snapshot);
        }
        if started.elapsed().as_millis() >= timeout_ms {
            return Err(format!(
                "{what} did not happen within {timeout_ms} ms; operation {}, library {}",
                js_json(snapshot.at("operation")),
                js_json(snapshot.at("library"))
            ));
        }
        sleep_ms(POLL_MS);
    }
}

/// `{n, mean, p50, p95, max}` of the finite values, or null for none.
pub fn spread(values: &[Option<f64>]) -> Value {
    let mut sorted: Vec<f64> = values
        .iter()
        .filter_map(|value| value.filter(|value| value.is_finite()))
        .collect();
    sorted.sort_by(f64::total_cmp);
    if sorted.is_empty() {
        return Value::Null;
    }
    let sum: f64 = sorted.iter().sum();
    json!({
        "n": sorted.len(),
        "mean": number(js_round(sum / sorted.len() as f64)),
        "p50": percentile(&sorted, 50.0).map_or(Value::Null, number),
        "p95": percentile(&sorted, 95.0).map_or(Value::Null, number),
        "max": sorted.last().copied().map_or(Value::Null, number),
    })
}

/// The frames the window drew between two snapshots, from the session's frame log; null in a
/// session without one (a run that mixes tiers).
fn frames_between(cx: &mut Cx<'_>, after: f64, up_to: f64) -> Check<Value> {
    let manifest = cx.manifest()?;
    let Some(log) = manifest
        .get("launch")
        .and_then(|launch| launch.get("frameLog"))
        .and_then(Value::as_str)
        .filter(|log| !log.is_empty())
    else {
        return Ok(Value::Null);
    };
    let text = fs::read_to_string(log)
        .map_err(|error| fsx::node_message(&error, "open", std::path::Path::new(log)))?;
    Ok(frame_stats(&parse_frame_log(&text)?, after, up_to, 16.7))
}

/// `snapshot.frames` for `frames_between`: the lower bound is 0 and the upper one infinite
/// where the fact is missing (the destructuring defaults of the JavaScript).
fn frames_of(snapshot: &Snap) -> Option<f64> {
    snapshot.f64("frames")
}

fn try_locate(cx: &mut Cx<'_>, name: &str) -> Option<Rect> {
    locate(cx, name).ok()
}

/// The grid's measures at the top of the library: columns, the distance of two rows, where the
/// first row lies when nothing is scrolled, and how far one step of the wheel scrolls.
fn measure_grid(cx: &mut Cx<'_>) -> Check<Geometry> {
    let top = cx.probe()?;
    let top_scroll = top.f64("gallery.scrollTop").unwrap_or(0.0);
    let first = locate(cx, "tile:0")?;
    let mut columns = 1;
    while columns < 64 {
        let next = locate(cx, &format!("tile:{columns}"))?;
        if (next.y - first.y).abs() > 1.0 {
            break;
        }
        columns += 1;
    }
    let below = locate(cx, &format!("tile:{columns}"))?;
    let stride = below.y - first.y;
    check!(
        is_greater(Some(stride), Some(0.0)),
        "rows lie apart: {}",
        num(stride)
    );
    let turned = cx
        .input("wheel", &[WHEEL_POINT[0], WHEEL_POINT[1], "3"])?
        .f64("gallery.scrollTop")
        .unwrap_or(f64::NAN);
    let step_px = (turned - top_scroll) / 3.0;
    check!(
        is_greater(Some(step_px), Some(0.0)),
        "the wheel scrolls the gallery: {} px a step",
        num(step_px)
    );
    cx.input("wheel", &[WHEEL_POINT[0], WHEEL_POINT[1], "-3"])?;
    Ok(Geometry {
        columns,
        stride,
        tile_height: first.height,
        first_row_y: first.y + top_scroll,
        step_px,
    })
}

/// The first result index whose row is drawn whole at the top of the viewport.
pub fn first_whole_index(columns: usize, stride: f64, scroll_top: f64) -> usize {
    ((scroll_top / stride - 1e-6).ceil().max(0.0) as usize) * columns
}

/// A press on the timeline rail at a share of its height: the gallery jumps to the result at
/// that share (index_at_fraction of the client). Returns the command's value and round trip.
fn rail_jump(cx: &mut Cx<'_>, fraction: f64) -> Check<(Snap, i64)> {
    let rail = locate(cx, "timeline-rail")?;
    let y = (rail.y + rail.height - 1.0).min((rail.y + 1.0).max(rail.y + fraction * rail.height));
    timed(cx, "click", &[&px(rail.x + rail.width / 2.0), &px(y)])
}

/// Back to the first result: a press at the rail's top and Home, which the rail has the focus
/// for after the press (the timeline's first month starts at the first result), then the wheel.
fn rail_top(cx: &mut Cx<'_>) -> Check {
    rail_jump(cx, 0.0)?;
    cx.input("keys", &["Home"])?;
    // Home lands on the first month's row; the wheel takes the rest of the way to the top.
    let top = cx.input("wheel", &[WHEEL_POINT[0], WHEEL_POINT[1], "-10"])?;
    check_eq!(
        top.at("gallery.scrollTop"),
        0,
        "the gallery is back at its first result"
    );
    Ok(())
}

/// Scrolls with the wheel until the row of `index` is the second whole row of the viewport (or
/// as close as the end of the library lets it), then requires its tile drawn whole.
fn bring_into_view(cx: &mut Cx<'_>, geometry: Geometry, index: usize) -> Check<Rect> {
    let row = (index / geometry.columns) as f64;
    for _ in 0..60 {
        let snapshot = cx.probe()?;
        let scroll_top = snapshot.f64("gallery.scrollTop").unwrap_or(0.0);
        let max_scroll = snapshot.f64("gallery.maxScroll").unwrap_or(0.0);
        let wanted = max_scroll.min(((row - 1.0) * geometry.stride).max(0.0));
        let delta = wanted - scroll_top;
        if delta.abs() < geometry.stride / 2.0 {
            break;
        }
        let mut steps = js_round(delta / geometry.step_px).clamp(-50.0, 50.0);
        if steps == 0.0 {
            steps = delta.signum();
        }
        cx.input("wheel", &[WHEEL_POINT[0], WHEEL_POINT[1], &num(steps)])?;
    }
    match try_locate(cx, &format!("tile:{index}")) {
        Some(tile) if (tile.height - geometry.tile_height).abs() < 1.0 => Ok(tile),
        other => Err(format!("tile {index} is drawn whole: {other:?}")),
    }
}

/// An input that starts work longer than an input's idle wait (20 s): the input is sent, and a
/// reply that the application was not idle in time is expected, not a failure. Whether it was
/// idle.
fn start_long_work(cx: &mut Cx<'_>, name: &str, args: &[&str]) -> Check<bool> {
    match cx.cmd(name, args) {
        Ok(_) => Ok(true),
        Err(error) if error.contains("not idle") => Ok(false),
        Err(error) => Err(error),
    }
}

fn shown_video(snapshot: &Snap) -> Check<Snap> {
    if snapshot.is_null("lightbox.video") {
        return Err(format!(
            "a video is shown: {}",
            js_json(snapshot.at("lightbox"))
        ));
    }
    Ok(snapshot.part("lightbox.video"))
}

/// Waits until the shown video plays a session whose first frame is drawn and its clock runs.
fn playing(cx: &mut Cx<'_>, opened: Snap) -> Check<Snap> {
    let mut snapshot = opened;
    let started = Instant::now();
    loop {
        let video = shown_video(&snapshot)?;
        let ready = video.str("state") == Some("playing") && video.bool("firstFrame") == Some(true);
        if ready || started.elapsed().as_millis() >= 15_000 {
            break;
        }
        sleep_ms(100);
        snapshot = cx.probe()?;
    }
    let video = shown_video(&snapshot)?;
    check_eq!(video.at("state"), "playing", "the video plays");
    check_eq!(
        video.at("firstFrame"),
        true,
        "a frame of libmpv is drawn, not the poster"
    );
    Ok(snapshot)
}

/// The window draws new frames of the video and its clock moves on.
fn advancing(cx: &mut Cx<'_>, before: &Snap) -> Check<Value> {
    sleep_ms(400);
    let after = cx.probe()?;
    let (earlier, later) = (shown_video(before)?, shown_video(&after)?);
    check_eq!(later.at("session"), (earlier.at("session")));
    check!(
        is_greater(after.f64("frames"), before.f64("frames")),
        "frames advance: {} -> {}",
        before.at("frames"),
        after.at("frames")
    );
    let moved = match (later.f64("time"), earlier.f64("time")) {
        (Some(later), Some(earlier)) => later > earlier || later < earlier - 1.0,
        _ => false,
    };
    check!(
        moved,
        "the clock moves: {} -> {}",
        earlier.at("time"),
        later.at("time")
    );
    Ok(json!({
        "framesDrawn": number(after.f64("frames").unwrap_or(0.0) - before.f64("frames").unwrap_or(0.0)),
        "from": earlier.at("time"),
        "to": later.at("time"),
    }))
}

fn launch_of(cx: &mut Cx<'_>, key: &str) -> Check<Value> {
    let manifest = cx.manifest()?;
    Ok(manifest
        .get("launch")
        .and_then(|launch| launch.get(key))
        .cloned()
        .unwrap_or(Value::Null))
}

fn thumbnail_files(cx: &mut Cx<'_>) -> Check<usize> {
    let manifest = cx.manifest()?;
    session_files::thumbnail_file_count(&manifest, None)
}

fn index(cx: &mut Cx<'_>) -> Check {
    let count = scale_files()?;
    cx.state::<ScaleRun>().files = Some(count);
    let mut snapshot = cx.probe()?;
    if snapshot.f64("library.scanRoots") != Some(0.0)
        || snapshot.f64("library.results") != Some(0.0)
    {
        cx.cmd("scenario", &["shell-empty"])?;
    }
    snapshot = cx.probe()?;
    check_eq!(
        json!({"results": snapshot.at("library.results"), "roots": snapshot.at("library.scanRoots")}),
        {"results": 0, "roots": 0}
    );
    let mut started = Instant::now();
    cx.seed(&format!("large:{count}"))?;
    let seed_ms = started.elapsed().as_millis() as i64;
    cx.input("click", &["@settings-button"])?;
    cx.input("click", &["@settings-nav:scan"])?;
    cx.cmd("dialog", &["media"])?;
    let added = start_long_work(cx, "click", &["@button:settings.scan.chooseFolder"])?;
    let folder = until(
        cx,
        "the folder's addition",
        |snapshot| {
            snapshot.str("operation.name") == Some("add-folder")
                && snapshot.bool("operation.running") == Some(false)
        },
        INDEX_TIMEOUT_MS,
    )?;
    check_eq!(
        folder.at("operation.errorKey"),
        null,
        "the folder was added: {}",
        js_json(folder.at("operation"))
    );
    let names: Vec<Value> = folder
        .at("settings.roots")
        .as_array()
        .map(|roots| {
            roots
                .iter()
                .map(|root| root.get("name").cloned().unwrap_or(Value::Null))
                .collect()
        })
        .unwrap_or_default();
    check_eq!(names, ["media"]);
    // Adding a folder indexes nothing; the scan of every root does.
    started = Instant::now();
    let click = start_long_work(cx, "click", &["@button:settings.scan.rescanAll"])?;
    let done = until(
        cx,
        "the scan of the library",
        |snapshot| {
            snapshot.str("operation.name") == Some("rescan")
                && snapshot.bool("operation.running") == Some(false)
        },
        INDEX_TIMEOUT_MS,
    )?;
    let scan_ms = started.elapsed().as_millis() as i64;
    check_eq!(
        done.at("operation.errorKey"),
        null,
        "the scan ended without an error: {}",
        js_json(done.at("operation"))
    );
    check_eq!(done.at("library.results"), count);
    cx.cmd("wait", &["idle", "120000"])?;
    let back = cx.input("keys", &["Escape"])?;
    check_eq!(back.at("view"), "gallery");
    let shown = until(
        cx,
        "the indexed library",
        |snapshot| {
            snapshot.f64("library.results") == Some(count as f64)
                && snapshot.f64("gallery.thumbnailsPending") == Some(0.0)
        },
        120_000,
    )?;
    check!(
        !shown.is_null("gallery.timeline") && shown.at("gallery.timeline") != &json!(false),
        "the library spans two months, so the rail is drawn"
    );
    let thumbnail_files = thumbnail_files(cx)?;
    let release = launch_of(cx, "release")?;
    record(
        cx,
        "index",
        json!({
            "seedMs": seed_ms,
            "scanMs": scan_ms,
            "addClickIdle": added,
            "scanClickIdle": click,
            "operation": done.at("operation"),
            "thumbnailFiles": thumbnail_files,
            "release": release,
        }),
    )
}

/// One jump of the rail, with what the deep-jump and route cases record of it.
fn jump_record(
    cx: &mut Cx<'_>,
    geometry: Geometry,
    fraction: f64,
    last_member: (&str, &str),
) -> Check<Value> {
    let thumbnails_before = thumbnail_files(cx)?;
    let frames_before = frames_of(&cx.probe()?).unwrap_or(0.0);
    let (value, ms) = rail_jump(cx, fraction)?;
    let snapshot = value.part("snapshot");
    check_eq!(
        snapshot.at("gallery.thumbnailsPending"),
        0,
        "idle means the viewport's previews are drawn"
    );
    let scroll_top = snapshot.f64("gallery.scrollTop").unwrap_or(0.0);
    let thumbnails_after = thumbnail_files(cx)?;
    let frames = frames_between(
        cx,
        frames_before,
        frames_of(&snapshot).unwrap_or(f64::INFINITY),
    )?;
    let mut record = Map::new();
    record.insert("fraction".to_owned(), number(fraction));
    record.insert(
        "firstIndex".to_owned(),
        json!(first_whole_index(
            geometry.columns,
            geometry.stride,
            scroll_top
        )),
    );
    record.insert("roundTripMs".to_owned(), json!(ms));
    record.insert("waitedMs".to_owned(), value.at("waitedMs").clone());
    record.insert(
        "newThumbnailFiles".to_owned(),
        json!(thumbnails_after as i64 - thumbnails_before as i64),
    );
    record.insert(last_member.0.to_owned(), snapshot.at(last_member.1).clone());
    record.insert("frames".to_owned(), frames);
    Ok(Value::Object(record))
}

fn waited(records: &[Value]) -> Value {
    spread(
        &records
            .iter()
            .map(|record| record.get("waitedMs").and_then(Value::as_f64))
            .collect::<Vec<_>>(),
    )
}

fn perf_7(cx: &mut Cx<'_>) -> Check {
    let restarted = cx.restart(Some(120_000))?;
    let after = cx.probe()?;
    let count = files(cx)?;
    check_eq!(after.at("library.results"), count);
    check_eq!(after.at("gallery.thumbnailsPending"), 0);
    let measured = measure_grid(cx)?;
    cx.state::<ScaleRun>().geometry = Some(measured);
    let mut jumps = Vec::new();
    for fraction in DEEP_FRACTIONS {
        jumps.push(jump_record(
            cx,
            measured,
            fraction,
            ("tiles", "gallery.tiles"),
        )?);
    }
    let waited_ms = waited(&jumps);
    record(
        cx,
        "perf-7",
        json!({
            "measurement": "launch: the controller's marks of a restart on the indexed library; jumps: a press on the timeline rail until the application is idle with no preview pending, roundTripMs with the driver's own cost",
            "launch": restarted.at("launch"),
            "geometry": measured.to_json(),
            "jumps": jumps,
            "waitedMs": waited_ms,
        }),
    )
}

fn perf_4(cx: &mut Cx<'_>) -> Check {
    let measured = geometry(cx)?;
    let mut passes: Vec<(&str, Vec<Value>)> = Vec::new();
    for pass in ["first", "revisit"] {
        let mut legs = Vec::new();
        for fraction in ROUTE_FRACTIONS {
            legs.push(jump_record(
                cx,
                measured,
                fraction,
                ("pictures", "gallery.pictures"),
            )?);
        }
        passes.push((pass, legs));
    }
    let member = |legs: &[Value], key: &str| -> Vec<Value> {
        legs.iter()
            .map(|leg| leg.get(key).cloned().unwrap_or(Value::Null))
            .collect()
    };
    let (first, revisit) = (&passes[0].1, &passes[1].1);
    check_eq!(
        member(revisit, "firstIndex"),
        (member(first, "firstIndex")),
        "the revisit goes over the same route"
    );
    check!(
        member(first, "newThumbnailFiles")
            .iter()
            .all(|count| count.as_i64().is_some_and(|count| count > 0)),
        "the first visit renders the previews of every stop"
    );
    check!(
        member(revisit, "newThumbnailFiles")
            .iter()
            .all(|count| count.as_i64() == Some(0)),
        "the revisit renders no preview again"
    );
    let passes_json: Vec<Value> = passes
        .iter()
        .map(|(pass, legs)| json!({"pass": pass, "legs": legs, "waitedMs": waited(legs)}))
        .collect();
    record(
        cx,
        "perf-4",
        json!({
            "measurement": "each stop: a press on the timeline rail until the application is idle with no preview pending; the first visit renders the previews, the revisit finds them (on disk and in the picture cache)",
            "passes": passes_json,
        }),
    )
}

fn perf_6(cx: &mut Cx<'_>) -> Check {
    rail_top(cx)?;
    // The first round warms the previews of the rows the flings cross; the second is measured.
    let mut flings: Vec<Value> = Vec::new();
    for round in ["warm-up", "measured"] {
        flings = Vec::new();
        for steps in FLINGS {
            let thumbnails_before = thumbnail_files(cx)?;
            let frames_before = frames_of(&cx.probe()?).unwrap_or(0.0);
            let (value, ms) = timed(
                cx,
                "wheel",
                &[WHEEL_POINT[0], WHEEL_POINT[1], &steps.to_string()],
            )?;
            let snapshot = value.part("snapshot");
            let thumbnails_after = thumbnail_files(cx)?;
            let frames = frames_between(
                cx,
                frames_before,
                frames_of(&snapshot).unwrap_or(f64::INFINITY),
            )?;
            flings.push(json!({
                "steps": steps,
                "settleMs": value.at("waitedMs"),
                "roundTripMs": ms,
                "scrollTop": snapshot.at("gallery.scrollTop"),
                "newThumbnailFiles": thumbnails_after as i64 - thumbnails_before as i64,
                "frames": frames,
            }));
        }
        if round == "measured" {
            check!(
                flings
                    .iter()
                    .all(|fling| fling["newThumbnailFiles"].as_i64() == Some(0)),
                "the measured flings cross warm previews only"
            );
        }
    }
    let release = launch_of(cx, "release")?;
    let frame_log = match launch_of(cx, "frameLog")? {
        Value::String(log) => json!(fsx::relative(cx.root(), std::path::Path::new(&log))),
        _ => Value::Null,
    };
    let settle: Vec<Option<f64>> = flings
        .iter()
        .map(|fling| fling["settleMs"].as_f64())
        .collect();
    let worst: Vec<Option<f64>> = flings
        .iter()
        .map(|fling| fling["frames"]["intervalMs"]["max"].as_f64())
        .collect();
    record(
        cx,
        "perf-6",
        json!({
            "measurement": "a fling: one xdotool call of n wheel steps over the first rows, after a round that rendered their previews; settleMs: from the end of the call until idle; frames from the frame log (tookMs: the UI thread's time a frame, intervalMs: gaps between frame starts)",
            "release": release,
            "frameLog": frame_log,
            "flings": flings,
            "settleMs": spread(&settle),
            "worstIntervalMs": spread(&worst),
        }),
    )
}

fn perf_1(cx: &mut Cx<'_>) -> Check {
    let measured = geometry(cx)?;
    let count = files(cx)?;
    let mode = cx.input("click", &["@bulk-toggle"])?;
    check_eq!(
        json!({"mode": mode.at("selection.mode"), "count": mode.at("selection.count")}),
        {"mode": true, "count": 0}
    );
    rail_jump(cx, 0.4)?;
    let deep = cx.probe()?;
    let anchor = first_whole_index(
        measured.columns,
        measured.stride,
        deep.f64("gallery.scrollTop").unwrap_or(0.0),
    );
    check!(
        is_greater(Some(anchor as f64), Some(count as f64 * 0.3)),
        "the anchor {anchor} lies deep in the library"
    );
    bring_into_view(cx, measured, anchor)?;
    let (single, single_ms) = timed(cx, "click", &[&format!("@tile:{anchor}")])?;
    check_eq!(single.at("snapshot.selection.count"), 1);
    let end = anchor + RANGE - 1;
    check!(end < count, "the range of {RANGE} ends inside the library");
    rail_jump(
        cx,
        (end as f64 - 4.0 * measured.columns as f64) / count as f64,
    )?;
    bring_into_view(cx, measured, end)?;
    let (shift, shift_ms) = timed(
        cx,
        "click",
        &[&format!("@tile:{end}"), "left", "1", "Shift"],
    )?;
    check_eq!(
        shift.at("snapshot.selection.count"),
        RANGE,
        "the range holds 10,000 results"
    );
    record(
        cx,
        "perf-1",
        json!({
            "measurement": "waitedMs: the Shift-click's xdotool call until the application is idle (the range read and its frame); a plain click's for comparison; roundTripMs with the driver's own cost",
            "anchor": anchor,
            "end": end,
            "singleClick": {"waitedMs": single.at("waitedMs"), "roundTripMs": single_ms},
            "shiftClick": {"waitedMs": shift.at("waitedMs"), "roundTripMs": shift_ms},
            "gateMs": SHIFT_CLICK_LIMIT_MS,
            "strict": strict(),
        }),
    )?;
    let cleared = cx.input("keys", &["Escape"])?;
    check_eq!(cleared.at("selection.count"), 0);
    cx.input("click", &["@bulk-toggle"])?;
    if strict() {
        check!(
            shift
                .f64("waitedMs")
                .is_some_and(|waited| waited < SHIFT_CLICK_LIMIT_MS as f64),
            "{STRICT_VARIABLE}=1: the Shift-click of {RANGE} positions took {} ms, over {SHIFT_CLICK_LIMIT_MS} ms",
            shift.at("waitedMs")
        );
    }
    Ok(())
}

fn vid_18(cx: &mut Cx<'_>) -> Check {
    if !libmpv::find_libmpv_here() {
        say("# skipped: scale: VID-18 needs libmpv, which was not found");
        return record(cx, "vid-18", json!({"skipped": "libmpv was not found"}));
    }
    cx.cmd("scenario", &["gallery-default"])?;
    let mut cycles: Vec<Value> = Vec::new();
    let mut open_times: Vec<Option<f64>> = Vec::new();
    let mut rate = 1.0;
    let mut session: Option<f64> = None;
    for cycle in 0..SOAK_CYCLES {
        let tile = SOAK_TILES[(cycle / 2) % SOAK_TILES.len()];
        let started = Instant::now();
        let clicked = cx.input("click", &[&format!("@tile:{tile}")])?;
        let opened = playing(cx, clicked)?;
        let open_ms = started.elapsed().as_millis() as i64;
        let current = shown_video(&opened)?;
        let current_session = current.f64("session");
        check!(
            session.is_none() || is_greater(current_session, session),
            "every opening is a new session"
        );
        check_eq!(
            current.at("rate"),
            rate,
            "the rate carries over to the next opening"
        );
        session = current_session;
        // The speed menu opens on the entry of the rate that plays; Tab and Shift+Tab move
        // through its entries in the order of RATES.
        let wanted = RATES[cycle % RATES.len()];
        let menu = cx.input("click", &["@button:lightbox.videoControls.playbackRate"])?;
        check_eq!(shown_video(&menu)?.at("speedMenu"), true);
        let index_of = |value: f64| {
            RATES
                .iter()
                .position(|each| *each == value)
                .map_or(-1, |i| i as i64)
        };
        let moves = index_of(wanted) - index_of(rate);
        for _ in 0..moves.abs() {
            if moves > 0 {
                cx.input("keys", &["Tab"])?;
            } else {
                cx.input("keys", &["Shift", "Tab"])?;
            }
        }
        let rated = cx.input("keys", &["Return"])?;
        let rated_video = shown_video(&rated)?;
        check_eq!(
            [
                rated_video.at("rate"),
                rated_video.at("speedMenu"),
                rated_video.at("session")
            ],
            [wanted, false, (current.at("session"))]
        );
        rate = wanted;
        let steady = playing(cx, rated)?;
        let moving = advancing(cx, &steady)?;
        // Every third cycle the lightbox closes with the speed menu open, layer by layer.
        if cycle % 3 == 0 {
            let again = cx.input("click", &["@button:lightbox.videoControls.playbackRate"])?;
            check_eq!(shown_video(&again)?.at("speedMenu"), true);
            let menu_closed = cx.input("keys", &["Escape"])?;
            check_eq!(
                shown_video(&menu_closed)?.at("speedMenu"),
                false,
                "Escape closes the menu first"
            );
        }
        // The speed menu was opened by the pointer, so its release gives the focus back to
        // the player, whose first Escape only gives it to the dialog (ADR 0088).
        let closed = close_lightbox(cx)?;
        check_eq!(
            closed.at("notices"),
            [],
            "no media error and no failed control"
        );
        let mut entry = Map::new();
        entry.insert("cycle".to_owned(), json!(cycle));
        entry.insert("tile".to_owned(), json!(tile));
        entry.insert("session".to_owned(), current.at("session").clone());
        entry.insert("rate".to_owned(), number(rate));
        entry.insert("openMs".to_owned(), json!(open_ms));
        if let Value::Object(members) = moving {
            entry.extend(members);
        }
        cycles.push(Value::Object(entry));
        open_times.push(Some(open_ms as f64));
    }
    record(
        cx,
        "vid-18",
        json!({
            "measurement": "each cycle: open an MP4, choose the next rate in the speed menu, see frames and the clock advance, close (every third with the menu open); openMs until playing with a drawn frame",
            "cycles": cycles,
            "openMs": spread(&open_times),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_of_the_library_is_a_whole_number_in_range_or_the_default() {
        assert_eq!(scale_files_from(None), Ok(100_000));
        assert_eq!(scale_files_from(Some("")), Ok(100_000));
        assert_eq!(scale_files_from(Some("50000")), Ok(50_000));
        assert_eq!(scale_files_from(Some("100000")), Ok(100_000));
        for text in [
            "49999", "100001", "5e4", "-60000", "60000.5", " 60000", "abc",
        ] {
            let error = scale_files_from(Some(text)).expect_err(text);
            assert_eq!(
                error,
                format!(
                    "MEDIATAGGER_E2E_SCALE_FILES is a whole number from 50000 to 100000, not {}",
                    fsx::json_string(text)
                )
            );
        }
    }

    #[test]
    fn the_first_whole_row_is_the_first_row_that_starts_at_or_below_the_top() {
        // Rows of 200 px, five columns: a scroll of 400 shows row 2 whole, 401 row 3.
        assert_eq!(first_whole_index(5, 200.0, 0.0), 0);
        assert_eq!(first_whole_index(5, 200.0, 400.0), 10);
        assert_eq!(first_whole_index(5, 200.0, 401.0), 15);
        assert_eq!(first_whole_index(5, 200.0, 399.9999999), 10);
    }

    #[test]
    fn a_spread_ignores_what_is_not_finite_and_is_null_for_nothing() {
        assert_eq!(spread(&[]), Value::Null);
        assert_eq!(spread(&[None, Some(f64::NAN)]), Value::Null);
        assert_eq!(
            spread(&[
                Some(10.0),
                None,
                Some(20.0),
                Some(31.0),
                Some(f64::INFINITY)
            ]),
            json!({"n": 3, "mean": 20, "p50": 20, "p95": 31, "max": 31})
        );
    }

    #[test]
    fn the_tiers_constants_are_the_ones_of_the_javascript_spec() {
        assert_eq!(RATES.len(), 6);
        assert_eq!(ROUTE_FRACTIONS.len(), 8);
        assert_eq!(FLINGS, [50, -50, 50, -50, 50, -50]);
        assert_eq!(DEEP_FRACTIONS, [0.6, 0.75, 0.9]);
        for stop in ROUTE_FRACTIONS {
            assert!(
                !DEEP_FRACTIONS.contains(&stop),
                "{stop} is a stop of PERF-7"
            );
        }
    }
}
