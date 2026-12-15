//! The E2E control surface itself (ADR 0053): two threads on the process's standard
//! streams and one task on the UI thread between them.
//!
//! - A thread reads standard input line by line ([`read_lines`]) and hands each line
//!   to the UI thread; it never touches the application.
//! - The task on the UI thread parses a line (`media_tagger_client::probe`), serves
//!   one request at a time and hands the answer to the writer.
//! - A thread writes the answers to standard output, so a reader that stalls blocks
//!   that thread and never the UI thread.
//!
//! An `idle` request is answered from a frame callback: the application is looked at
//! when a frame starts, before the window draws it, until the rule of
//! `probe::IdleWatch` holds or the timeout passes.
//!
//! **The order of input and request.** The driver sends input through the X server
//! and only then writes its request, so the input's events are in this process's X
//! connection before the request is in its pipe. The task gives the event loop one
//! turn between taking a request and serving it ([`Turn`]): GPUI's X11 client
//! handles every event that has arrived after each task step on the UI thread
//! (`after_runnable` in `crates/gpui_linux/src/linux/platform.rs` and
//! `x11/client.rs` of the pinned commit), so the input is dispatched before the
//! first look. The harness runs the application on X11 only.

use std::{
    cell::{Cell, RefCell},
    future::Future,
    io::{BufRead, Read as _, Write},
    path::PathBuf,
    pin::Pin,
    rc::Rc,
    sync::mpsc,
    task::{Context as TaskContext, Poll},
    thread,
    time::{Duration, Instant},
};

use gpui::{AnyWindowHandle, App, AppContext as _, AsyncApp, Window};
use media_tagger_client::{
    exec::Activity,
    probe::{self, busy_names, Busy, IdleStep, IdleWatch, Outcome, Request, MAX_REQUEST_BYTES},
};

use super::{dialogs, facts};
use crate::{profile, runtime::WakeSignal, window::Opened};

/// How long after an `idle` request's timeout the answer is made without a frame: a
/// window that is offered no frame (unmapped, or its display gone) still answers.
pub const NO_FRAME_GRACE: Duration = Duration::from_millis(500);

/// The lines of the driver, and where the answers go.
pub struct Streams {
    pub requests: mpsc::Receiver<String>,
    /// Raised by whoever queues a line.
    pub arrived: WakeSignal,
    pub replies: mpsc::Sender<String>,
    /// The resolved directory a `dialog` answer's paths must lie in
    /// (`control::dialogs`); `None` refuses every `dialog` request.
    pub dialog_root: Option<PathBuf>,
}

/// Starts the surface on the process's standard streams for the window that was
/// just opened, and says so with the first line.
pub fn start(opened: Opened, activity: Activity, cx: &mut App) {
    let (requests_tx, requests) = mpsc::channel();
    let (replies, replies_rx) = mpsc::channel::<String>();
    let arrived = WakeSignal::new();
    let wake = arrived.clone();
    let reader = thread::Builder::new()
        .name("tagrove-e2e-requests".into())
        .spawn(move || {
            read_lines(std::io::stdin().lock(), |line| {
                let delivered = requests_tx.send(line).is_ok();
                wake.raise();
                delivered
            });
        });
    let writer = thread::Builder::new()
        .name("tagrove-e2e-replies".into())
        .spawn(move || write_lines(std::io::stdout(), &replies_rx));
    if reader.is_err() || writer.is_err() {
        eprintln!("Tagrove GPUI: the E2E control surface could not start its threads");
        return;
    }
    let _ = replies.send(probe::hello_line(profile::BUILT_IDENTIFIER));
    serve(
        opened.handle(),
        activity,
        Streams {
            requests,
            arrived,
            replies,
            dialog_root: dialogs::root().map(ToOwned::to_owned),
        },
        cx,
    );
}

/// Hands every line of `input` to `deliver` until the input ends or `deliver` says
/// nobody listens. A line is read up to a little over the longest request; the rest
/// of a longer one is skipped, and what was read of it is delivered so that it is
/// answered as too long.
pub fn read_lines(mut input: impl BufRead, mut deliver: impl FnMut(String) -> bool) {
    let limit = MAX_REQUEST_BYTES as u64 + 2;
    loop {
        let mut line = Vec::new();
        match input.by_ref().take(limit).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.last() != Some(&b'\n') && line.len() as u64 == limit {
            // Skip to the end of the line without keeping it.
            loop {
                let mut rest = Vec::new();
                match input.by_ref().take(4096).read_until(b'\n', &mut rest) {
                    Ok(0) | Err(_) => break,
                    Ok(_) if rest.last() == Some(&b'\n') => break,
                    Ok(_) => {}
                }
            }
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if !text.is_empty() && !deliver(text.to_owned()) {
            return;
        }
    }
}

/// Writes each answer as one line and flushes it; ends when the surface is gone or
/// nobody reads.
pub fn write_lines(mut output: impl Write, replies: &mpsc::Receiver<String>) {
    while let Ok(reply) = replies.recv() {
        if writeln!(output, "{reply}")
            .and_then(|()| output.flush())
            .is_err()
        {
            return;
        }
    }
}

/// One turn of the event loop: pending the first time it is asked, and woken at
/// once, so the task goes on as a new step after everything queued before it.
#[derive(Default)]
struct Turn(bool);

impl Future for Turn {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

#[derive(Clone)]
struct Server {
    window: AnyWindowHandle,
    activity: Activity,
    replies: mpsc::Sender<String>,
    dialog_root: Option<Rc<PathBuf>>,
}

impl Server {
    fn send(&self, line: String) {
        let _ = self.replies.send(line);
    }

    /// Answers request `id` with how it ended and the facts of the window now.
    fn answer(
        &self,
        id: u64,
        idle: bool,
        busy: &[Busy],
        waited: Duration,
        window: &Window,
        cx: &App,
    ) {
        let outcome = Outcome {
            idle,
            busy: busy_names(busy),
            waited,
        };
        self.send(probe::reply_line(
            id,
            &outcome,
            &facts::snapshot(window, cx),
        ));
    }
}

/// Serves the requests of `streams` for `window` until the streams end. The task
/// lives as long as the application.
pub fn serve(window: AnyWindowHandle, activity: Activity, streams: Streams, cx: &mut App) {
    let Streams {
        requests,
        arrived,
        replies,
        dialog_root,
    } = streams;
    let server = Server {
        window,
        activity,
        replies,
        dialog_root: dialog_root.map(Rc::new),
    };
    cx.spawn(async move |cx| loop {
        arrived.wait().await;
        while let Ok(line) = requests.try_recv() {
            match probe::parse_request(&line) {
                Ok(request) => {
                    // The input sent before this request is dispatched first.
                    Turn::default().await;
                    serve_one(request, &server, cx).await;
                }
                Err(error) => server.send(probe::error_line(&error)),
            }
        }
    })
    .detach();
}

async fn serve_one(request: Request, server: &Server, cx: &mut AsyncApp) {
    let started = Instant::now();
    let id = request.id();
    let gone = || server.send(probe::failure_line(id, "the main window is closed"));
    match request {
        Request::Dialog { answer, .. } => {
            let root = server.dialog_root.as_deref().map(PathBuf::as_path);
            server.send(match dialogs::queue(root, answer) {
                Ok(queued) => probe::dialog_line(id, queued),
                Err(reason) => probe::failure_line(id, reason),
            });
        }
        Request::Locate { name, .. } => {
            // From the frame the window drew last: the driver asks once the
            // application is idle, so that frame shows what the input led to.
            server.send(match super::state::located(&name) {
                Ok(located) => probe::locate_line(id, &name, &located),
                Err(reason) => probe::failure_line(id, reason),
            });
        }
        Request::Probe { .. } => {
            let answered = cx.update_window(server.window, |_, window, cx| {
                let look = facts::look(window, &server.activity, cx);
                server.answer(
                    id,
                    look.busy.is_empty(),
                    &look.busy,
                    started.elapsed(),
                    window,
                    cx,
                );
            });
            if answered.is_err() {
                gone();
            }
        }
        Request::Idle { timeout, .. } => {
            let wait = Rc::new(IdleWait {
                id,
                started,
                watch: RefCell::new(IdleWatch::new(timeout)),
                answered: Cell::new(false),
                done: WakeSignal::new(),
                server: server.clone(),
            });
            let first = wait.clone();
            if cx
                .update_window(server.window, |_, window, _| {
                    first.look_at_next_frame(window)
                })
                .is_err()
            {
                gone();
                return;
            }
            // A window that is offered no frame answers all the same.
            let late = wait.clone();
            let timer = cx.background_executor().timer(timeout + NO_FRAME_GRACE);
            let _no_frame = cx.spawn(async move |cx| {
                timer.await;
                let answered = cx.update_window(late.server.window, |_, window, cx| {
                    late.answer_without_a_frame(window, cx)
                });
                if answered.is_err() && !late.answered.replace(true) {
                    late.server
                        .send(probe::failure_line(late.id, "the main window is closed"));
                }
                late.done.raise();
            });
            wait.done.wait().await;
        }
    }
}

/// One `idle` request while it waits.
struct IdleWait {
    id: u64,
    started: Instant,
    watch: RefCell<IdleWatch>,
    answered: Cell<bool>,
    done: WakeSignal,
    server: Server,
}

impl IdleWait {
    fn look_at_next_frame(self: Rc<Self>, window: &Window) {
        window.on_next_frame(move |window, cx| self.look(window, cx));
    }

    /// The start of a frame: the window has not drawn it yet.
    fn look(self: Rc<Self>, window: &mut Window, cx: &mut App) {
        if self.answered.get() {
            return;
        }
        let look = facts::look(window, &self.server.activity, cx);
        let waited = self.started.elapsed();
        let step = self.watch.borrow_mut().look(waited, &look);
        match step {
            IdleStep::Wait => self.look_at_next_frame(window),
            IdleStep::Idle => self.finish(true, &[], window, cx),
            IdleStep::TimedOut(busy) => self.finish(false, &busy, window, cx),
        }
    }

    fn answer_without_a_frame(&self, window: &Window, cx: &App) {
        if self.answered.get() {
            return;
        }
        let look = facts::look(window, &self.server.activity, cx);
        let busy = self.watch.borrow().no_frame(&look);
        self.finish(false, &busy, window, cx);
    }

    fn finish(&self, idle: bool, busy: &[Busy], window: &Window, cx: &App) {
        if self.answered.replace(true) {
            return;
        }
        self.server
            .answer(self.id, idle, busy, self.started.elapsed(), window, cx);
        self.done.raise();
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::Cursor,
        sync::{mpsc, Arc},
        time::Duration,
    };

    use gpui::{AppContext as _, Modifiers, TestAppContext, VisualTestContext, WindowHandle};
    use media_tagger_client::{
        backend::FakeBackend,
        controls::{TOOLTIP_FOCUS_DELAY, TOOLTIP_SHOW_DELAY},
        exec::{Activity, Executor, ManualExecutor, Watched},
        i18n::Language,
        lightbox::LightboxCommand,
        prefs::MemoryPrefsStore,
        probe::{line_body, Json, MAX_REQUEST_BYTES},
        runtime::{RuntimeConfig, RuntimeInput},
        search::SearchCommand,
        settings::SettingsCommand,
        theme::ThemeName,
    };
    use media_tagger_core::models::{AssetSummary, StartAssetQueryResult};

    use super::{read_lines, serve, write_lines, Streams, NO_FRAME_GRACE};
    use crate::{
        profile,
        runtime::{RuntimeParts, WakeSignal},
        views::{
            gallery::OPEN_SETTINGS_ID,
            search::{CLEAR_ID, FAVORITES_ID, INPUT_SELECTOR},
            shell::ShellView,
        },
        window::{init_application, open_main_window},
    };

    fn asset(id: i64) -> AssetSummary {
        AssetSummary {
            id,
            file_name: format!("synthetic-{id}.png"),
            preview_path: None,
            kind: "image".to_owned(),
            modified_at: 1_600_000_000 - id,
            width: Some(64),
            height: Some(64),
            duration_ms: None,
            thumb_version: "0123456789abcdef".to_owned(),
            is_favorite: false,
            media_group_key: None,
            media_group_order: None,
        }
    }

    /// The main window over a scripted backend whose calls run when the test says so,
    /// and the surface on streams the test holds.
    struct Session {
        executor: Arc<ManualExecutor>,
        activity: Activity,
        window: WindowHandle<ShellView>,
        lines: mpsc::Sender<String>,
        arrived: WakeSignal,
        replies: mpsc::Receiver<String>,
    }

    fn open(results: i64, cx: &mut TestAppContext) -> (Session, VisualTestContext) {
        open_with((1..=results).map(asset).collect(), |_| {}, cx)
    }

    /// [`open`] with these rows, and the backend scripted further by `script`.
    fn open_with(
        rows: Vec<AssetSummary>,
        script: impl FnOnce(&FakeBackend),
        cx: &mut TestAppContext,
    ) -> (Session, VisualTestContext) {
        open_in(rows, script, None, cx)
    }

    /// [`open_with`], with the root of the dialog answers.
    fn open_in(
        rows: Vec<AssetSummary>,
        script: impl FnOnce(&FakeBackend),
        dialog_root: Option<std::path::PathBuf>,
        cx: &mut TestAppContext,
    ) -> (Session, VisualTestContext) {
        super::super::state::reset();
        let backend = Arc::new(FakeBackend::new());
        backend
            .on_start_asset_query(move |_| {
                Ok(StartAssetQueryResult::Ready {
                    session_id: 1,
                    revision: 1,
                    total: rows.len(),
                    offset: 0,
                    items: rows.clone(),
                })
            })
            .on_scan_startup_roots(|| Ok(None))
            .on_list_scan_roots(|| Ok(Vec::new()));
        script(&backend);
        let executor = Arc::new(ManualExecutor::new());
        let watched = Arc::new(Watched::new(executor.clone() as Arc<dyn Executor>));
        let activity = watched.activity();
        let parts = RuntimeParts {
            config: RuntimeConfig {
                theme: ThemeName::Dark,
                palette: Default::default(),
                language: Language::En,
                motion: Default::default(),
                tutorial_completed: true,
            },
            backend,
            prefs: Arc::new(MemoryPrefsStore::default()),
            executor: watched,
        };
        let window = cx
            .update(|cx| {
                init_application(ThemeName::Dark, cx)?;
                open_main_window(profile::E2E, parts, cx)
            })
            .expect("open the main window");
        let (lines, requests) = mpsc::channel();
        let (replies_tx, replies) = mpsc::channel();
        let arrived = WakeSignal::new();
        cx.update(|cx| {
            serve(
                window.into(),
                activity.clone(),
                Streams {
                    requests,
                    arrived: arrived.clone(),
                    replies: replies_tx,
                    dialog_root: dialog_root.clone(),
                },
                cx,
            )
        });
        let session = Session {
            executor,
            activity,
            window,
            lines,
            arrived,
            replies,
        };
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        session.settle(&mut cx);
        (session, cx)
    }

    impl Session {
        /// Runs the backend calls and lets the replies reach the UI thread.
        fn settle(&self, cx: &mut VisualTestContext) {
            loop {
                cx.run_until_parked();
                if self.executor.run_all() == 0 {
                    break;
                }
            }
            cx.run_until_parked();
        }

        fn request(&self, line: &str, cx: &mut VisualTestContext) {
            self.lines
                .send(line.to_owned())
                .expect("the surface listens");
            self.arrived.raise();
            cx.run_until_parked();
        }

        /// The start of one frame, as the platform offers it.
        fn frame(&self, cx: &mut VisualTestContext) {
            cx.update_window(self.window.into(), |_, window, cx| {
                window.simulate_next_frame(cx);
            })
            .expect("the window is open");
            cx.run_until_parked();
        }

        fn reply(&self) -> Option<Json> {
            let line = self.replies.try_recv().ok()?;
            Some(line_body(&line).expect("a line of the surface"))
        }

        /// Frames until the next reply, and how many it took.
        fn reply_after_frames(&self, cx: &mut VisualTestContext) -> (Json, usize) {
            for frames in 0..10 {
                if let Some(reply) = self.reply() {
                    return (reply, frames);
                }
                self.frame(cx);
            }
            panic!("no reply within ten frames");
        }

        /// What a probe answers now.
        fn probe(&self, cx: &mut VisualTestContext) -> Json {
            self.request(r#"{"id":1,"request":"probe"}"#, cx);
            let reply = self.reply().expect("a probe is answered at once");
            assert_eq!(reply["ok"], true, "{reply}");
            reply
        }

        /// One pointer move to the middle of the element with this debug selector, as
        /// one input command of the driver makes.
        fn move_to(&self, selector: &'static str, cx: &mut VisualTestContext) {
            let at = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("{selector} is not drawn"))
                .center();
            cx.simulate_mouse_move(at, None, Modifiers::none());
            cx.run_until_parked();
        }

        /// The delay of a tooltip passes on GPUI's clock.
        fn rest(&self, cx: &mut VisualTestContext) {
            cx.executor().advance_clock(TOOLTIP_SHOW_DELAY);
            cx.run_until_parked();
        }

        fn text(&self, key: &str, cx: &mut VisualTestContext) -> String {
            self.window
                .read_with(cx, |shell, cx| {
                    shell.runtime().read(cx).i18n().t(key).to_string()
                })
                .expect("the window is open")
        }

        /// An idle request sent after a move from an element whose tooltip shows onto
        /// `selector`: not answered while that element's tooltip waits for its delay,
        /// and answered with that tooltip once the delay has passed.
        fn idle_after_a_move_onto(
            &self,
            selector: &'static str,
            id: u64,
            cx: &mut VisualTestContext,
        ) -> Json {
            self.move_to(selector, cx);
            self.request(
                &format!(r#"{{"id":{id},"request":"idle","timeoutMs":60000}}"#),
                cx,
            );
            for _ in 0..4 {
                self.frame(cx);
            }
            assert!(
                self.reply().is_none(),
                "{selector}: idle before its tooltip showed"
            );
            self.rest(cx);
            let (reply, _) = self.reply_after_frames(cx);
            assert_eq!(reply["id"], id);
            assert_eq!(reply["idle"], true);
            reply
        }

        fn search(&self, text: &str, cx: &mut VisualTestContext) {
            let runtime = self
                .window
                .read_with(cx, |shell, _| shell.runtime().clone())
                .expect("the window is open");
            runtime.update(cx, |runtime, cx| {
                runtime.send(
                    RuntimeInput::Search(SearchCommand::Change(text.to_owned())),
                    cx,
                );
                runtime.send(RuntimeInput::Search(SearchCommand::Submit), cx);
            });
            cx.run_until_parked();
        }
    }

    #[gpui::test]
    fn a_probe_is_answered_at_once_with_what_the_window_shows(cx: &mut TestAppContext) {
        let (session, mut cx) = open(7, cx);

        session.request(r#"{"id":1,"request":"probe"}"#, &mut cx);

        let reply = session.reply().expect("answered without a frame");
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["ok"], true);
        // The scripted backend holds the thumbnails of the seven tiles.
        assert_eq!(reply["idle"], false);
        assert_eq!(reply["busy"].to_string(), r#"["thumbnails"]"#);
        let snapshot = &reply["snapshot"];
        assert_eq!(snapshot["view"], "gallery");
        assert_eq!(snapshot["library"]["results"], 7);
        assert_eq!(snapshot["gallery"]["tiles"], 7);
        assert_eq!(snapshot["gallery"]["thumbnailsPending"], 7);
        assert_eq!(snapshot["gallery"]["tileSize"], 188);
        assert_eq!(snapshot["selection"]["mode"], false);
        assert_eq!(snapshot["dialogs"].to_string(), "[]");
        assert!(snapshot["lightbox"].is_null());
        assert!(snapshot["settings"].is_null());
        assert_eq!(snapshot["window"]["width"], 1440);
        assert!(snapshot["frames"].as_u64().expect("a count") >= 1);
        assert_eq!(snapshot["focus"][0], "UiLayers Shell");
    }

    /// ADR 0063: `locate` answers where the last frame drew a named target, in window
    /// pixels, and refuses a target it did not draw.
    #[gpui::test]
    fn a_locate_request_answers_where_the_last_frame_drew_the_target(cx: &mut TestAppContext) {
        let (session, mut cx) = open(7, cx);
        session.frame(&mut cx);
        // Window pixels: logical pixels times the window's scale.
        let scale = f64::from(cx.update(|window, _| window.scale_factor()));
        let mut locate = |id: u64, name: &str| {
            session.request(
                &format!(r#"{{"id":{id},"request":"locate","name":"{name}"}}"#),
                &mut cx,
            );
            session.reply().expect("answered at once")
        };
        let bounds = |reply: &Json| {
            assert_eq!(reply["ok"], true, "{reply}");
            let field = |key: &str| reply["bounds"][key].as_f64().expect("a number");
            (field("x"), field("y"), field("width"), field("height"))
        };

        let search = locate(30, "search-field");
        assert_eq!(
            (search["id"].clone(), search["name"].clone()),
            (30.into(), "search-field".into())
        );
        let (x, y, width, height) = bounds(&search);
        assert!(
            x >= 0.0 && y >= 0.0 && width > 100.0 * scale && height > 10.0 * scale,
            "{search}"
        );
        assert!(
            x + width <= 1440.0 * scale && y + height <= 900.0 * scale,
            "{search}"
        );

        let first = bounds(&locate(31, "tile:0"));
        let second = bounds(&locate(32, "tile:1"));
        assert_eq!(first.2, first.3, "a tile is square");
        assert!(first.2 > 100.0 * scale, "a tile is about the tile size");
        assert_eq!(first.1, second.1, "one row");
        assert!(
            second.0 > first.0 + first.2,
            "the second tile right of the first"
        );
        for name in ["tile:6", "settings-button", "bulk-toggle"] {
            bounds(&locate(33, name));
        }

        for (id, name) in [
            (34, "tile:7"),
            (35, "theme-card:dark"),
            (36, "timeline-rail"),
        ] {
            let refused = locate(id, name);
            assert_eq!(
                (refused["id"].clone(), refused["ok"].clone()),
                (id.into(), false.into()),
                "{refused}"
            );
        }
    }

    #[gpui::test]
    fn an_idle_request_waits_for_the_backend_and_for_the_frame_that_draws_its_answer(
        cx: &mut TestAppContext,
    ) {
        let (session, mut cx) = open(0, cx);

        // A search is on its way to the backend, and the driver asks.
        session.search("cat", &mut cx);
        assert!(session.activity.tasks() > 0, "the query is held");
        session.request(r#"{"id":2,"request":"idle","timeoutMs":60000}"#, &mut cx);
        for _ in 0..4 {
            session.frame(&mut cx);
        }
        assert!(session.reply().is_none(), "a held call is not idle");

        // The backend answers; the window draws the result.
        session.settle(&mut cx);
        let (reply, frames) = session.reply_after_frames(&mut cx);

        assert_eq!(reply["id"], 2);
        assert_eq!(reply["idle"], true);
        assert_eq!(reply["busy"].to_string(), "[]");
        assert_eq!(reply["snapshot"]["search"]["text"], "cat");
        assert!(
            frames >= 2,
            "the look that found the drawn answer is only the mark: {frames}"
        );
    }

    #[gpui::test]
    fn an_idle_request_without_work_is_answered_by_the_second_frame(cx: &mut TestAppContext) {
        let (session, mut cx) = open(0, cx);
        // Whatever the launch left dirty is drawn.
        session.frame(&mut cx);

        session.request(r#"{"id":3,"request":"idle","timeoutMs":60000}"#, &mut cx);
        assert!(session.reply().is_none(), "not before a frame");
        let (reply, frames) = session.reply_after_frames(&mut cx);

        assert_eq!(reply["idle"], true);
        assert_eq!(frames, 2);
    }

    #[gpui::test]
    fn a_timeout_answers_with_what_is_pending(cx: &mut TestAppContext) {
        let (session, mut cx) = open(0, cx);
        session.search("dog", &mut cx);

        session.request(r#"{"id":4,"request":"idle","timeoutMs":1}"#, &mut cx);
        std::thread::sleep(Duration::from_millis(5));
        session.frame(&mut cx);

        let reply = session
            .reply()
            .expect("answered at the first look after the timeout");
        assert_eq!(reply["id"], 4);
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["idle"], false);
        assert_eq!(reply["busy"].to_string(), r#"["backend"]"#);
        // The facts are those of the window: the text is typed, the query not answered.
        assert_eq!(reply["snapshot"]["search"]["text"], "dog");
        assert_eq!(reply["snapshot"]["library"]["results"], 0);
    }

    #[gpui::test]
    fn a_window_that_is_offered_no_frame_still_answers(cx: &mut TestAppContext) {
        let (session, mut cx) = open(0, cx);

        session.request(r#"{"id":5,"request":"idle","timeoutMs":200}"#, &mut cx);
        cx.executor()
            .advance_clock(Duration::from_millis(200) + NO_FRAME_GRACE);
        cx.run_until_parked();

        let reply = session.reply().expect("answered without a frame");
        assert_eq!(reply["idle"], false);
        assert_eq!(reply["busy"].to_string(), r#"["no-frame"]"#);
        // A frame that comes afterwards answers nothing twice.
        session.frame(&mut cx);
        assert!(session.reply().is_none());
    }

    #[gpui::test]
    fn requests_are_answered_in_order_and_a_refused_line_does_not_stop_the_surface(
        cx: &mut TestAppContext,
    ) {
        let (session, mut cx) = open(0, cx);

        session.request(r#"{"id":6,"request":"click","x":1}"#, &mut cx);
        session.request("not json", &mut cx);
        session.request(r#"{"id":7,"request":"idle","timeoutMs":60000}"#, &mut cx);
        session.request(r#"{"id":8,"request":"probe"}"#, &mut cx);

        let refused = session.reply().expect("the refusal");
        assert_eq!(refused["id"], 6);
        assert_eq!(refused["ok"], false);
        assert!(session.reply().expect("the second refusal")["id"].is_null());
        // The probe waits behind the idle request.
        assert!(session.reply().is_none());
        let (idle, _) = session.reply_after_frames(&mut cx);
        assert_eq!(idle["id"], 7);
        cx.run_until_parked();
        assert_eq!(session.reply().expect("the probe")["id"], 8);
    }

    #[gpui::test]
    fn a_snapshot_follows_the_view_and_a_request_changes_nothing(cx: &mut TestAppContext) {
        let (session, mut cx) = open(0, cx);
        let runtime = session
            .window
            .read_with(&cx, |shell, _| shell.runtime().clone())
            .expect("the window is open");
        runtime.update(&mut cx, |runtime, cx| {
            runtime.send(RuntimeInput::OpenSettings, cx)
        });
        session.settle(&mut cx);
        let calls = session.executor.pending();

        session.request(r#"{"id":9,"request":"probe"}"#, &mut cx);
        session.request(r#"{"id":10,"request":"idle","timeoutMs":60000}"#, &mut cx);
        let probe = session.reply().expect("the probe");
        let (idle, _) = session.reply_after_frames(&mut cx);

        for reply in [&probe, &idle] {
            let snapshot = &reply["snapshot"];
            assert_eq!(snapshot["view"], "settings");
            assert!(snapshot["gallery"].is_null());
            assert_eq!(snapshot["settings"]["section"], "scan");
            assert_eq!(snapshot["scrollbars"][0]["name"], "settings-page");
            assert_eq!(snapshot["layers"]["open"], 1);
        }
        // Reading asked nothing of the backend and left the view where it was.
        assert_eq!(session.executor.pending(), calls);
        assert_eq!(session.activity.tasks(), 0);
    }

    /// Epic E20, "Sterownik E2E": a frame of the window that only moved an animation
    /// does not end idleness, so an idle request is answered while a GIF tile plays,
    /// and the snapshot counts the animations that play.
    #[gpui::test]
    fn an_idle_request_is_answered_while_a_gif_tile_plays(cx: &mut TestAppContext) {
        let media = tempfile::tempdir().expect("a temporary media directory");
        let path = media.path().join("synthetic.gif");
        let mut bytes = Vec::new();
        {
            let palette = [255, 0, 0, 0, 0, 255];
            let mut encoder = gif::Encoder::new(&mut bytes, 4, 4, &palette).expect("a GIF");
            encoder.set_repeat(gif::Repeat::Infinite).expect("a loop");
            for color in [0u8, 1] {
                encoder
                    .write_frame(&gif::Frame {
                        width: 4,
                        height: 4,
                        delay: 10,
                        buffer: std::borrow::Cow::Owned(vec![color; 16]),
                        ..gif::Frame::default()
                    })
                    .expect("a frame");
            }
        }
        std::fs::write(&path, bytes).expect("write the GIF");
        let mut gif = asset(1);
        gif.kind = "gif".to_owned();
        gif.file_name = "synthetic.gif".to_owned();
        gif.preview_path = Some(path.to_string_lossy().into_owned());
        let (session, mut cx) = open_with(
            vec![gif],
            |backend| {
                // No thumbnail: the tile's picture is not what this case waits for.
                backend.on_request_thumbnail(|_, responder| {
                    responder.respond(media_tagger_client::backend::ThumbnailReply::BadRequest)
                });
            },
            cx,
        );
        for _ in 0..3 {
            session.frame(&mut cx);
        }
        let snapshot = &session.probe(&mut cx)["snapshot"];
        assert_eq!(snapshot["animations"], 1, "{snapshot}");

        session.request(r#"{"id":11,"request":"idle","timeoutMs":60000}"#, &mut cx);
        let mut reply = None;
        for _ in 0..10 {
            // Every frame of the window draws the next frame of the GIF.
            cx.executor().advance_clock(Duration::from_millis(100));
            session.frame(&mut cx);
            reply = session.reply();
            if reply.is_some() {
                break;
            }
        }
        let reply = reply.expect("idle while the animation plays");
        assert_eq!(reply["id"], 11);
        assert_eq!(reply["idle"], true, "{reply}");
        assert_eq!(reply["snapshot"]["animations"], 1);
        assert!(super::super::state::media_draws() > 0);
    }

    /// The hooks of `ui::tooltip` where the views call them: GPUI keeps a tooltip for
    /// each element, so the one the pointer left is still the last one drawn when the
    /// next element's delay starts.
    #[gpui::test]
    fn a_move_from_a_shown_tooltip_onto_another_button_is_busy_until_that_one_shows(
        cx: &mut TestAppContext,
    ) {
        let (session, mut cx) = open(0, cx);
        let favorites = session.text("search.favoritesOnly.label", &mut cx);
        let settings = session.text("tooltips.settings", &mut cx);

        session.move_to(FAVORITES_ID, &mut cx);
        let waiting = session.probe(&mut cx);
        assert_eq!(waiting["busy"].to_string(), r#"["tooltip-delay"]"#);
        assert!(waiting["snapshot"]["tooltip"].is_null());
        session.rest(&mut cx);
        let shown = session.probe(&mut cx);
        assert_eq!(shown["busy"].to_string(), "[]");
        assert_eq!(shown["snapshot"]["tooltip"], favorites.as_str());
        // A move over the element whose tooltip shows is nothing to wait for.
        session.move_to(FAVORITES_ID, &mut cx);
        assert_eq!(session.probe(&mut cx)["busy"].to_string(), "[]");

        let reply = session.idle_after_a_move_onto(OPEN_SETTINGS_ID, 11, &mut cx);
        assert_eq!(reply["snapshot"]["tooltip"], settings.as_str());
        // And back, to an element that had its tooltip before.
        let reply = session.idle_after_a_move_onto(FAVORITES_ID, 12, &mut cx);
        assert_eq!(reply["snapshot"]["tooltip"], favorites.as_str());
    }

    /// Tab onto a control with a tooltip starts its focus delay: the surface waits for it
    /// as for a hover's, so `keys Tab` answers once the tooltip shows.
    #[gpui::test]
    fn a_tab_onto_a_control_with_a_tooltip_is_busy_until_its_tooltip_shows(
        cx: &mut TestAppContext,
    ) {
        let (session, mut cx) = open(0, cx);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        session.frame(&mut cx);
        let waiting = session.probe(&mut cx);
        assert_eq!(
            waiting["busy"].to_string(),
            r#"["tooltip-delay"]"#,
            "{waiting}"
        );
        assert!(waiting["snapshot"]["tooltip"].is_null(), "{waiting}");

        cx.executor().advance_clock(TOOLTIP_FOCUS_DELAY);
        cx.run_until_parked();
        session.frame(&mut cx);
        let shown = session.probe(&mut cx);
        assert_eq!(shown["busy"].to_string(), "[]", "{shown}");
        assert!(shown["snapshot"]["tooltip"].is_string(), "{shown}");
    }

    /// The search field has a tooltip and the button inside it one of its own: the
    /// field's stays drawn while the pointer rests on the button for its delay.
    #[gpui::test]
    fn a_move_from_a_shown_tooltip_onto_a_button_inside_its_element_is_busy_until_the_button_shows_its_own(
        cx: &mut TestAppContext,
    ) {
        let (session, mut cx) = open(0, cx);
        let field = session.text("tooltips.searchByTags", &mut cx);
        let clear = session.text("tooltips.clearSearch", &mut cx);

        // Reveal the Clear button inside the search field with a local draft edit (no
        // backend query; on a completely empty search bar the Clear button stays hidden).
        runtime_of(&session, &mut cx).update(&mut cx, |runtime, cx| {
            runtime.send(
                media_tagger_client::runtime::RuntimeInput::Search(
                    media_tagger_client::search::SearchCommand::Change("a".to_owned()),
                ),
                cx,
            );
        });
        session.frame(&mut cx);

        // The input inside the field frame has no tooltip of its own, so it shows the
        // field frame's tooltip.
        session.move_to(INPUT_SELECTOR, &mut cx);
        session.rest(&mut cx);
        assert_eq!(
            session.probe(&mut cx)["snapshot"]["tooltip"],
            field.as_str()
        );

        session.move_to(CLEAR_ID, &mut cx);
        session.frame(&mut cx);
        let waiting = session.probe(&mut cx);
        assert_eq!(waiting["busy"].to_string(), r#"["tooltip-delay"]"#);
        assert_eq!(
            waiting["snapshot"]["tooltip"],
            field.as_str(),
            "the field's tooltip is drawn until the button's shows"
        );
        let reply = session.idle_after_a_move_onto(CLEAR_ID, 13, &mut cx);
        assert_eq!(reply["snapshot"]["tooltip"], clear.as_str());
    }

    fn runtime_of(
        session: &Session,
        cx: &mut VisualTestContext,
    ) -> gpui::Entity<crate::runtime::Runtime> {
        session
            .window
            .read_with(cx, |shell, _| shell.runtime().clone())
            .expect("the window is open")
    }

    /// ADR 0063: an answer queued by a dialog request is what the next folder picker
    /// takes, without a dialog of the platform; a path outside the root is refused.
    #[gpui::test]
    fn a_queued_dialog_answer_is_taken_by_the_next_folder_picker(cx: &mut TestAppContext) {
        let scratch = tempfile::tempdir().expect("a scratch root");
        let root = scratch.path().canonicalize().expect("resolved");
        std::fs::create_dir(root.join("media")).expect("media");
        let added = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = added.clone();
        let (session, mut cx) = open_in(
            Vec::new(),
            move |backend| {
                backend.on_add_scan_root(move |path| {
                    seen.lock().expect("the list").push(path);
                    Ok(())
                });
            },
            Some(root.clone()),
            cx,
        );
        let media = root.join("media").display().to_string();

        session.request(r#"{"id":20,"request":"dialog","paths":["/etc"]}"#, &mut cx);
        let refused = session.reply().expect("the refusal");
        assert_eq!(
            (refused["id"].clone(), refused["ok"].clone()),
            (20.into(), false.into())
        );
        session.request(
            &format!(r#"{{"id":21,"request":"dialog","paths":["{media}"]}}"#),
            &mut cx,
        );
        let queued = session.reply().expect("queued");
        assert_eq!(
            (
                queued["id"].clone(),
                queued["ok"].clone(),
                queued["queued"].clone()
            ),
            (21.into(), true.into(), 1.into())
        );
        assert_eq!(session.probe(&mut cx)["snapshot"]["dialogAnswers"], 1);

        let runtime = runtime_of(&session, &mut cx);
        runtime.update(&mut cx, |runtime, cx| {
            runtime.send(RuntimeInput::settings(SettingsCommand::PickFolder), cx)
        });
        session.settle(&mut cx);

        assert!(!cx.did_prompt_for_paths(), "no dialog of the platform");
        assert_eq!(*added.lock().expect("the list"), [media]);
        let snapshot = &session.probe(&mut cx)["snapshot"];
        assert_eq!(snapshot["dialogAnswers"], 0);
        assert_eq!(snapshot["operation"]["name"], "add-folder", "{snapshot}");
        assert_eq!(snapshot["operation"]["running"], false, "{snapshot}");
    }

    #[gpui::test]
    fn without_a_root_every_dialog_answer_is_refused(cx: &mut TestAppContext) {
        let (session, mut cx) = open(0, cx);
        session.request(r#"{"id":22,"request":"dialog","cancel":true}"#, &mut cx);
        let reply = session.reply().expect("the refusal");
        assert_eq!(reply["ok"], false);
        assert_eq!(session.probe(&mut cx)["snapshot"]["dialogAnswers"], 0);
    }

    /// The lightbox's facts come from its model and its view: the asset as published,
    /// the panel, the zoom and the closed confirmation, and the notices of details
    /// that could not be read.
    #[gpui::test]
    fn an_open_lightbox_reports_its_asset_panel_zoom_and_confirmation(cx: &mut TestAppContext) {
        let mut row = asset(1);
        row.is_favorite = true;
        row.media_group_key = Some("trip".to_owned());
        row.media_group_order = Some(2.0);
        let (session, mut cx) = open_with(vec![row.clone()], |_| {}, cx);
        let runtime = runtime_of(&session, &mut cx);
        runtime.update(&mut cx, |runtime, cx| {
            runtime.send(
                RuntimeInput::lightbox(LightboxCommand::Select {
                    asset: Box::new(row),
                    index: Some(0),
                }),
                cx,
            )
        });
        session.settle(&mut cx);
        session.frame(&mut cx);

        let snapshot = &session.probe(&mut cx)["snapshot"];
        let lightbox = &snapshot["lightbox"];
        assert_eq!(lightbox["asset"]["favorite"], true, "{snapshot}");
        assert_eq!(lightbox["asset"]["group"]["key"], "trip");
        assert_eq!(lightbox["asset"]["group"]["order"], 2.0);
        assert_eq!(
            (
                lightbox["panel"]["open"].clone(),
                lightbox["panel"]["drawer"].clone()
            ),
            (true.into(), false.into())
        );
        assert_eq!(lightbox["zoom"]["factor"], 1.0, "{snapshot}");
        assert_eq!(
            (
                lightbox["confirm"]["open"].clone(),
                lightbox["confirm"]["typedOk"].clone()
            ),
            (false.into(), false.into())
        );
        assert_eq!(snapshot["dialogs"].to_string(), r#"["lightbox"]"#);
        // Nothing answers the details here: the panel says so.
        let keys: Vec<_> = snapshot["notices"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|notice| notice["key"].as_str().expect("a key").to_owned())
            .collect();
        assert!(
            keys.contains(&"lightbox.tagDetailsLoadFailed".to_owned()),
            "{keys:?}"
        );
    }

    #[test]
    fn request_lines_are_read_one_by_one_and_a_long_one_is_cut() {
        let long = "x".repeat(MAX_REQUEST_BYTES * 3);
        let input = format!("first\n\n  second  \r\n{long}\nlast");
        let mut lines = Vec::new();

        read_lines(Cursor::new(input), |line| {
            lines.push(line);
            true
        });

        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "first");
        assert_eq!(lines[1], "second");
        assert!(lines[2].len() > MAX_REQUEST_BYTES && lines[2].len() <= MAX_REQUEST_BYTES + 2);
        assert_eq!(lines[3], "last");
    }

    #[test]
    fn reading_stops_when_nobody_listens() {
        let mut seen = 0;
        read_lines(Cursor::new("one\ntwo\nthree\n"), |_| {
            seen += 1;
            false
        });
        assert_eq!(seen, 1);
    }

    #[test]
    fn replies_are_written_one_a_line_until_the_surface_is_gone() {
        let (sender, receiver) = mpsc::channel();
        sender.send("@tagrove-e2e {\"id\":1}".to_owned()).unwrap();
        sender.send("@tagrove-e2e {\"id\":2}".to_owned()).unwrap();
        drop(sender);
        let mut output = Vec::new();

        write_lines(&mut output, &receiver);

        assert_eq!(
            String::from_utf8(output).unwrap(),
            "@tagrove-e2e {\"id\":1}\n@tagrove-e2e {\"id\":2}\n"
        );
    }
}
