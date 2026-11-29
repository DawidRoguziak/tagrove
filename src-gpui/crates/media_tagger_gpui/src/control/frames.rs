//! The frame log of the E2E control surface: one line for every frame the window
//! draws, for a measurement of the real window (ADR 0053; the line:
//! `media_tagger_client::probe::frame_log_line`).
//!
//! It is off unless the environment of a start with `--control` names a file in
//! `MEDIATAGGER_GPUI_FRAME_LOG`. Off, a frame costs one look at a thread-local that
//! holds nothing; on, it costs two clock reads and, after the time is measured, two
//! small unbuffered writes to the file (the line and its line break). Like the rest of
//! the surface it is compiled into a build for the E2E profile and into the crate's
//! own unit tests only, and it reads the clock and never the application.
//!
//! A frame starts when the window's root view begins to render and ends when the UI
//! thread is done with it: the callback GPUI runs after `Window::draw` and
//! `Window::present` have returned (`hooks::frame_drawn` defers it; both run inside
//! one update in the frame callback of `crates/gpui/src/window.rs` of the pinned
//! commit). The time between is layout, paint and the hand-over of the scene to the
//! renderer, which on a software rasterizer includes drawing it. The time between
//! the starts of two lines is the frame interval.
//!
//! Not every line is such a frame. GPUI also draws inside the dispatch of a key event
//! when the window is dirty (`crates/gpui/src/window.rs`, lines 6296 to 6298 of the
//! pinned commit), as it is when a key press notified a view and its release arrives
//! within the same frame period. That draw renders the root view, so it starts a
//! line, and the deferred callback runs once the event's handlers are done, so the
//! line ends there: its time has no present in it. Its present follows later in a
//! frame callback that draws nothing and writes no line (`window.rs`, lines 2054 to
//! 2058). A key press therefore writes at most one such early line, and the interval
//! to the next line is shorter than a frame period.

use std::{
    cell::RefCell,
    fs::File,
    io::Write,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use media_tagger_client::probe::{frame_log_line, FRAME_LOG_VARIABLE};

/// The log of one window: the frame that is being drawn, and where its line goes.
pub struct FrameLog<W> {
    out: W,
    open: Option<(u64, Duration, Instant)>,
}

impl<W: Write> FrameLog<W> {
    pub fn new(out: W) -> Self {
        Self { out, open: None }
    }

    /// Frame `frame` began to render at `wall` (since the Unix epoch), `now`.
    pub fn started(&mut self, frame: u64, wall: Duration, now: Instant) {
        self.open = Some((frame, wall, now));
    }

    /// The frame that began is drawn: its line is written. Without a frame that
    /// began, nothing is. A line that cannot be written is dropped; the log never
    /// fails the application.
    pub fn ended(&mut self, now: Instant) {
        if let Some((frame, wall, started)) = self.open.take() {
            let took = now.saturating_duration_since(started);
            let _ = writeln!(self.out, "{}", frame_log_line(frame, wall, took));
        }
    }
}

thread_local! {
    static LOG: RefCell<Option<FrameLog<File>>> = const { RefCell::new(None) };
}

/// Starts the log of this thread when the environment names its file. Called once,
/// where the control surface is composed; a file that cannot be made leaves the log
/// off and says so on standard error.
pub fn open_from_environment() {
    let Some(path) = std::env::var_os(FRAME_LOG_VARIABLE).filter(|path| !path.is_empty()) else {
        return;
    };
    match File::create(&path) {
        Ok(file) => LOG.with(|log| *log.borrow_mut() = Some(FrameLog::new(file))),
        Err(error) => eprintln!("Tagrove GPUI: no frame log ({error})"),
    }
}

/// Notes the start of `frame`. `true` when the log is on: the caller then says when
/// the frame is drawn ([`frame_ended`]).
pub fn frame_started(frame: u64) -> bool {
    LOG.with(|log| match log.borrow_mut().as_mut() {
        Some(log) => {
            let wall = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            log.started(frame, wall, Instant::now());
            true
        }
        None => false,
    })
}

pub fn frame_ended() {
    LOG.with(|log| {
        if let Some(log) = log.borrow_mut().as_mut() {
            log.ended(Instant::now());
        }
    });
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{frame_ended, frame_started, FrameLog};

    fn text(log: FrameLog<Vec<u8>>) -> String {
        String::from_utf8(log.out).expect("text")
    }

    #[test]
    fn a_frame_is_one_line_with_its_number_its_start_and_its_time() {
        let mut log = FrameLog::new(Vec::new());
        let start = Instant::now();

        log.started(7, Duration::from_micros(5_000_000), start);
        log.ended(start + Duration::from_micros(2_500));
        log.started(
            8,
            Duration::from_micros(5_016_000),
            start + Duration::from_millis(16),
        );
        log.ended(start + Duration::from_millis(20));

        assert_eq!(text(log), "7 5000000 2500\n8 5016000 4000\n");
    }

    #[test]
    fn an_end_without_a_start_and_a_second_end_write_nothing() {
        let mut log = FrameLog::new(Vec::new());
        let start = Instant::now();

        log.ended(start);
        log.started(1, Duration::ZERO, start);
        log.ended(start + Duration::from_micros(10));
        log.ended(start + Duration::from_micros(20));

        assert_eq!(text(log), "1 0 10\n");
    }

    /// A frame that began again before it ended (a draw that was abandoned) leaves
    /// one line, of the frame that was drawn.
    #[test]
    fn a_frame_that_begins_again_replaces_the_one_that_never_ended() {
        let mut log = FrameLog::new(Vec::new());
        let start = Instant::now();

        log.started(3, Duration::from_micros(100), start);
        log.started(
            4,
            Duration::from_micros(200),
            start + Duration::from_micros(100),
        );
        log.ended(start + Duration::from_micros(150));

        assert_eq!(text(log), "4 200 50\n");
    }

    /// Off is the default: a thread whose log was never opened notes nothing and
    /// asks for no callback.
    #[test]
    fn without_a_log_a_frame_is_not_noted() {
        assert!(!frame_started(1));
        frame_ended();
    }
}
