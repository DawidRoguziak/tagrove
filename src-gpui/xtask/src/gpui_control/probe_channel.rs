//! The application's own answers (ADR 0053, port of `createProbeChannel`, `parseProbeLine` and
//! `createLineSplitter`).
//!
//! The E2E binary started with `--control` reads one JSON request a line on its standard input
//! and answers on its standard output with lines that start with [`PROBE_PREFIX`]
//! (`media_tagger_client::probe`). Every other line of that stream is process log.
//!
//! [`ProbeChannel`] is the conversation as a state machine and owns no thread and no timer:
//! the caller gives it the time of each call (`now_ms`), writes the lines it hands out, feeds
//! it the lines of the application and asks it for what has run out of time. Each call
//! returns the [`Outcome`]s that settled, for the waiter of the request (the daemon of stage
//! 5b keeps the waiters). That is what lets a test own the clock.

use serde_json::{Map, Value};

use super::{
    args::IDLE_TIMEOUT_MAX_MS,
    dialog::{Dialog, DIALOG_PATHS_MAX},
    input::parse_target_name,
    invalid, js_json,
};
use crate::gpui_control::identity::EXPECTED_IDENTIFIER;

pub const PROBE_PREFIX: &str = "@tagrove-e2e ";
pub const PROBE_PROTOCOL: i64 = 1;
/// How much longer than the application's own timeout the controller waits for an answer.
pub const PROBE_MARGIN_MS: u64 = 5_000;
pub const PROBE_HELLO_TIMEOUT_MS: u64 = 30_000;

/// The JSON object of a line of the surface, or `None` for a line of the process log.
pub fn parse_probe_line(line: &str) -> Option<Map<String, Value>> {
    let body = line.strip_prefix(PROBE_PREFIX)?;
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

/// Splits a stream into lines whatever its chunks are; [`LineSplitter::end`] hands over a last
/// line without a line break.
#[derive(Debug, Default)]
pub struct LineSplitter {
    pending: String,
}

impl LineSplitter {
    pub fn push(&mut self, chunk: &str) -> Vec<String> {
        self.pending.push_str(chunk);
        let mut lines = Vec::new();
        while let Some(index) = self.pending.find('\n') {
            let line: String = self.pending.drain(..=index).collect();
            let line = &line[..line.len() - 1];
            lines.push(line.strip_suffix('\r').unwrap_or(line).to_owned());
        }
        lines
    }

    pub fn end(&mut self) -> Option<String> {
        let rest = std::mem::take(&mut self.pending);
        (!rest.is_empty()).then_some(rest)
    }
}

/// A request to the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Probe,
    /// Wait until the application is idle, for at most this long (1 to 120 000 ms).
    Idle {
        timeout_ms: i64,
    },
    /// The answer the next file or folder dialog gives instead of opening.
    Dialog(Dialog),
    /// Where a named target was drawn (the name has no `@`).
    Locate {
        name: String,
    },
}

impl Request {
    /// An idle request with the default timeout.
    pub fn idle() -> Self {
        Self::Idle {
            timeout_ms: super::args::IDLE_TIMEOUT_MS as i64,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Probe => "probe",
            Self::Idle { .. } => "idle",
            Self::Dialog(_) => "dialog",
            Self::Locate { .. } => "locate",
        }
    }

    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Probe => {}
            Self::Locate { name } => {
                parse_target_name(name)?;
                if name.starts_with('@') {
                    return Err(invalid("a located name has no @"));
                }
            }
            Self::Dialog(answer) => {
                let fine = match answer {
                    Dialog::Cancel => true,
                    Dialog::Paths(paths) => {
                        (1..=DIALOG_PATHS_MAX).contains(&paths.len())
                            && paths.iter().all(|path| path.starts_with('/'))
                    }
                };
                if !fine {
                    return Err(invalid("a dialog answer is cancel or absolute paths"));
                }
            }
            Self::Idle { timeout_ms } => {
                if *timeout_ms < 1 || *timeout_ms > IDLE_TIMEOUT_MAX_MS as i64 {
                    return Err(invalid(&format!(
                        "an idle timeout is from 1 to {IDLE_TIMEOUT_MAX_MS} ms"
                    )));
                }
            }
        }
        Ok(())
    }

    /// The line the application reads: `id`, `request`, then the rest, in this order.
    fn line(&self, id: u64) -> String {
        let mut body = Map::new();
        body.insert("id".to_owned(), Value::from(id));
        body.insert("request".to_owned(), Value::from(self.kind()));
        match self {
            Self::Probe => {}
            Self::Idle { timeout_ms } => {
                body.insert("timeoutMs".to_owned(), Value::from(*timeout_ms));
            }
            Self::Dialog(Dialog::Cancel) => {
                body.insert("cancel".to_owned(), Value::Bool(true));
            }
            Self::Dialog(Dialog::Paths(paths)) => {
                body.insert("paths".to_owned(), Value::from(paths.clone()));
            }
            Self::Locate { name } => {
                body.insert("name".to_owned(), Value::from(name.clone()));
            }
        }
        format!("{}\n", Value::Object(body))
    }

    fn budget_ms(&self, margin_ms: u64) -> u64 {
        match self {
            Self::Idle { timeout_ms } => *timeout_ms as u64 + margin_ms,
            _ => margin_ms,
        }
    }
}

/// What settled: the hello of the application, or the answer of a request.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Hello(Result<Value, String>),
    Reply {
        id: u64,
        result: Result<Value, String>,
    },
}

#[derive(Debug)]
struct Pending {
    id: u64,
    kind: &'static str,
    budget_ms: u64,
    deadline_ms: u64,
}

/// The surface of one application process.
#[derive(Debug)]
pub struct ProbeChannel {
    identifier: String,
    margin_ms: u64,
    hello_timeout_ms: u64,
    hello_deadline_ms: Option<u64>,
    next_id: u64,
    pending: Vec<Pending>,
    closed: Option<String>,
}

impl ProbeChannel {
    /// A channel created at `now_ms`: the application has `hello_timeout_ms` from now to say
    /// hello (not from the moment somebody starts waiting for it).
    pub fn new(identifier: &str, now_ms: u64) -> Self {
        Self::with_limits(identifier, now_ms, PROBE_MARGIN_MS, PROBE_HELLO_TIMEOUT_MS)
    }

    pub fn with_limits(
        identifier: &str,
        now_ms: u64,
        margin_ms: u64,
        hello_timeout_ms: u64,
    ) -> Self {
        Self {
            identifier: identifier.to_owned(),
            margin_ms,
            hello_timeout_ms,
            hello_deadline_ms: Some(now_ms + hello_timeout_ms),
            next_id: 0,
            pending: Vec::new(),
            closed: None,
        }
    }

    /// A channel of the E2E profile.
    pub fn for_e2e(now_ms: u64) -> Self {
        Self::new(EXPECTED_IDENTIFIER, now_ms)
    }

    /// The requests that wait for an answer.
    #[cfg(test)]
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// The time at which the next timer runs out (the hello, or a request): `None` when no
    /// timer runs.
    pub fn next_deadline_ms(&self) -> Option<u64> {
        self.pending
            .iter()
            .map(|pending| pending.deadline_ms)
            .chain(self.hello_deadline_ms)
            .min()
    }

    fn settle_hello(&mut self, result: Result<Value, String>) -> Option<Outcome> {
        self.hello_deadline_ms
            .take()
            .map(|_| Outcome::Hello(result))
    }

    fn settle(&mut self, id: u64, result: Result<Value, String>) -> Option<Outcome> {
        let index = self.pending.iter().position(|pending| pending.id == id)?;
        self.pending.remove(index);
        Some(Outcome::Reply { id, result })
    }

    /// One line of the application's standard output: `None` for a line of the process log,
    /// else the outcomes it settled (a line nobody waits for settles nothing).
    pub fn handle_line(&mut self, line: &str) -> Option<Vec<Outcome>> {
        let body = parse_probe_line(line)?;
        let mut outcomes = Vec::new();
        if let Some(hello) = body.get("hello") {
            let result = if hello.as_f64() != Some(PROBE_PROTOCOL as f64) {
                Err(format!(
                    "Unsupported control surface version {}; expected {PROBE_PROTOCOL}.",
                    js_json(hello)
                ))
            } else if body.get("identifier").and_then(Value::as_str) != Some(&self.identifier) {
                Err(format!(
                    "Refusing the control surface of {}; the session runs {}.",
                    body.get("identifier")
                        .map_or_else(|| "undefined".to_owned(), js_json),
                    self.identifier
                ))
            } else {
                Ok(Value::Object(body))
            };
            outcomes.extend(self.settle_hello(result));
            return Some(outcomes);
        }
        let id = body.get("id").and_then(|id| {
            id.as_u64().or_else(|| {
                id.as_f64()
                    .filter(|float| float.fract() == 0.0 && *float >= 0.0)
                    .map(|float| float as u64)
            })
        });
        if let Some(id) = id {
            let result = if body.get("ok") == Some(&Value::Bool(true)) {
                Ok(Value::Object(body))
            } else {
                let reason = match body.get("error") {
                    None | Some(Value::Null) => "no reason given".to_owned(),
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => js_json(other),
                };
                Err(format!("The application refused the request: {reason}"))
            };
            outcomes.extend(self.settle(id, result));
        }
        Some(outcomes)
    }

    /// Numbers `request`, hands its line to `send` and waits for the answer from `now_ms`
    /// on. Fails at once when the channel is closed, the request is outside the documented
    /// forms, or `send` fails; the number of the request otherwise.
    pub fn request(
        &mut self,
        request: &Request,
        now_ms: u64,
        send: &mut dyn FnMut(&str) -> Result<(), String>,
    ) -> Result<u64, String> {
        if let Some(reason) = &self.closed {
            return Err(reason.clone());
        }
        request.validate()?;
        self.next_id += 1;
        let id = self.next_id;
        let budget_ms = request.budget_ms(self.margin_ms);
        self.pending.push(Pending {
            id,
            kind: request.kind(),
            budget_ms,
            deadline_ms: now_ms + budget_ms,
        });
        if let Err(error) = send(&request.line(id)) {
            self.pending.retain(|pending| pending.id != id);
            return Err(error);
        }
        Ok(id)
    }

    /// The requests (and the hello) whose time has run out at `now_ms`, failed.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        if self
            .hello_deadline_ms
            .is_some_and(|deadline| deadline <= now_ms)
        {
            let timeout = self.hello_timeout_ms;
            outcomes.extend(self.settle_hello(Err(format!(
                "The application did not announce its control surface within {timeout} ms."
            ))));
        }
        let (expired, waiting): (Vec<Pending>, Vec<Pending>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|pending| pending.deadline_ms <= now_ms);
        self.pending = waiting;
        for pending in expired {
            outcomes.push(Outcome::Reply {
                id: pending.id,
                result: Err(format!(
                    "The application did not answer the {} request within {} ms.",
                    pending.kind, pending.budget_ms
                )),
            });
        }
        outcomes
    }

    /// The application is gone: nothing more is answered, and every later request fails with
    /// `reason`. Closing again changes nothing.
    pub fn close(&mut self, reason: &str) -> Vec<Outcome> {
        if self.closed.is_some() {
            return Vec::new();
        }
        self.closed = Some(reason.to_owned());
        let mut outcomes: Vec<Outcome> = self
            .settle_hello(Err(reason.to_owned()))
            .into_iter()
            .collect();
        for pending in std::mem::take(&mut self.pending) {
            outcomes.push(Outcome::Reply {
                id: pending.id,
                result: Err(reason.to_owned()),
            });
        }
        outcomes
    }

    /// Whether the channel was closed, and why.
    pub fn closed(&self) -> Option<&str> {
        self.closed.as_deref()
    }
}

#[cfg(test)]
mod tests;
