//! The control surface of one running application (ADR 0053) as the daemon uses it: the state
//! machine of [`super::probe_channel::ProbeChannel`] behind a lock, the application's standard
//! input to write the requests to, and the threads that wait for an answer. Whoever waits also
//! runs the timers of the channel, so no thread exists only to count time.

use std::{
    collections::HashMap,
    io::Write,
    process::ChildStdin,
    sync::{Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use serde_json::Value;

use super::probe_channel::{Outcome, ProbeChannel, Request};

struct State {
    channel: ProbeChannel,
    stdin: Option<ChildStdin>,
    hello: Option<Result<Value, String>>,
    replies: HashMap<u64, Result<Value, String>>,
}

/// One application's surface.
pub struct Surface {
    epoch: Instant,
    state: Mutex<State>,
    changed: Condvar,
}

impl Surface {
    /// The surface of an application that was just started: the hello timer runs from now.
    pub fn new(stdin: Option<ChildStdin>) -> Self {
        Self {
            epoch: Instant::now(),
            state: Mutex::new(State {
                channel: ProbeChannel::for_e2e(0),
                stdin,
                hello: None,
                replies: HashMap::new(),
            }),
            changed: Condvar::new(),
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        match self.state.lock() {
            Ok(state) => state,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn settle(state: &mut State, outcomes: Vec<Outcome>) {
        for outcome in outcomes {
            match outcome {
                Outcome::Hello(result) => state.hello = Some(result),
                Outcome::Reply { id, result } => {
                    state.replies.insert(id, result);
                }
            }
        }
    }

    /// One line of the application's standard output; `false` for a line of the process log.
    pub fn handle_line(&self, line: &str) -> bool {
        let mut state = self.lock();
        let Some(outcomes) = state.channel.handle_line(line) else {
            return false;
        };
        Self::settle(&mut state, outcomes);
        drop(state);
        self.changed.notify_all();
        true
    }

    /// The application is gone or stopped: every waiter and every later request fails with
    /// `reason`. Closing again changes nothing.
    pub fn close(&self, reason: &str) {
        let mut state = self.lock();
        let outcomes = state.channel.close(reason);
        Self::settle(&mut state, outcomes);
        state.stdin = None;
        drop(state);
        self.changed.notify_all();
    }

    /// Whether the surface was closed.
    pub fn is_closed(&self) -> bool {
        self.lock().channel.closed().is_some()
    }

    /// Waits until `done` finds what it waits for in the state, running the timers of the
    /// channel meanwhile.
    fn wait_for<T>(&self, mut done: impl FnMut(&mut State) -> Option<T>) -> T {
        let mut state = self.lock();
        loop {
            let outcomes = state.channel.tick(self.now_ms());
            Self::settle(&mut state, outcomes);
            if let Some(found) = done(&mut state) {
                return found;
            }
            let wait =
                state
                    .channel
                    .next_deadline_ms()
                    .map_or(Duration::from_millis(1_000), |deadline| {
                        Duration::from_millis(
                            deadline.saturating_sub(self.now_ms()).clamp(1, 1_000),
                        )
                    });
            state = match self.changed.wait_timeout(state, wait) {
                Ok((state, _)) => state,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    /// The hello of the application, or why it did not come.
    pub fn hello(&self) -> Result<Value, String> {
        self.wait_for(|state| state.hello.clone())
    }

    /// Sends `request` and waits for its answer (or the end of its budget).
    pub fn request(&self, request: &Request) -> Result<Value, String> {
        let id = {
            let mut state = self.lock();
            let now = self.now_ms();
            let State { channel, stdin, .. } = &mut *state;
            channel.request(request, now, &mut |line| match stdin.as_mut() {
                Some(stdin) => stdin
                    .write_all(line.as_bytes())
                    .and_then(|()| stdin.flush())
                    .map_err(|error| format!("The application's input failed: {error}")),
                None => Err("The application's input is closed.".to_owned()),
            })?
        };
        self.wait_for(|state| state.replies.remove(&id))
    }
}

/// Decodes a byte stream as UTF-8 piece by piece without splitting a character: the bytes of a
/// character cut by the end of a piece wait for the next one.
#[derive(Debug, Default)]
pub struct Utf8Stream {
    pending: Vec<u8>,
}

impl Utf8Stream {
    /// The text of `bytes` after what was pending; invalid bytes become U+FFFD.
    pub fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut text = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(valid) => {
                    text.push_str(valid);
                    self.pending.clear();
                    return text;
                }
                Err(error) => {
                    let valid = error.valid_up_to();
                    text.push_str(std::str::from_utf8(&self.pending[..valid]).unwrap_or_default());
                    match error.error_len() {
                        // An incomplete character at the end: keep it for the next piece.
                        None => {
                            self.pending.drain(..valid);
                            return text;
                        }
                        Some(length) => {
                            text.push('\u{fffd}');
                            self.pending.drain(..valid + length);
                        }
                    }
                }
            }
        }
    }

    /// What is left at the end of the stream.
    pub fn end(&mut self) -> String {
        let rest = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_cut_between_two_pieces_is_decoded_whole() {
        let bytes = "zażółć @tagrove-e2e {}\n".as_bytes();
        for cut in 0..bytes.len() {
            let mut stream = Utf8Stream::default();
            let mut text = stream.push(&bytes[..cut]);
            text.push_str(&stream.push(&bytes[cut..]));
            text.push_str(&stream.end());
            assert_eq!(text, "zażółć @tagrove-e2e {}\n", "cut at {cut}");
        }
    }

    #[test]
    fn invalid_bytes_become_replacement_characters_and_an_unfinished_end_is_kept_to_the_end() {
        let mut stream = Utf8Stream::default();
        assert_eq!(stream.push(b"a\xffb\xc5"), "a\u{fffd}b");
        assert_eq!(stream.end(), "\u{fffd}");
    }

    #[test]
    fn a_request_is_answered_by_the_line_of_its_id_and_a_closed_surface_refuses() {
        let surface = std::sync::Arc::new(Surface::new(None));
        // Without an input the request fails at once, and nothing waits.
        let error = surface.request(&Request::Probe).expect_err("no input");
        assert_eq!(error, "The application's input is closed.");
        surface.close("The application was stopped.");
        assert!(surface.is_closed());
        assert_eq!(
            surface.request(&Request::Probe),
            Err("The application was stopped.".to_owned())
        );
        assert_eq!(
            surface.hello(),
            Err("The application was stopped.".to_owned())
        );
    }

    #[test]
    fn the_hello_comes_from_another_thread() {
        let surface = std::sync::Arc::new(Surface::new(None));
        let sender = std::sync::Arc::clone(&surface);
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            assert!(!sender.handle_line("plain log"));
            assert!(sender.handle_line(
                r#"@tagrove-e2e {"hello":1,"identifier":"com.example.mediatagger.gpui.e2e"}"#
            ));
        });
        let hello = surface.hello().expect("hello");
        assert_eq!(hello["hello"], 1);
        thread.join().expect("the sender");
    }
}
