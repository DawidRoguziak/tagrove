use serde_json::{json, Value};

use super::*;
use crate::gpui_control::args::IDLE_TIMEOUT_MS;

// The conversation with the application's control surface on a clock the test owns (ADR 0053).
// Port of the probe-channel tests of gpui-input.test.js. The JavaScript owned promises and
// timers; the channel here is a state machine, so the test says what time it is at every call
// and reads the outcomes that settled.

fn probe_line(body: &Value) -> String {
    format!("{PROBE_PREFIX}{body}")
}

/// A channel created at time 0 and the lines written to the application.
struct Fixture {
    channel: ProbeChannel,
    sent: Vec<String>,
    now: u64,
}

impl Fixture {
    fn new() -> Self {
        Self {
            channel: ProbeChannel::for_e2e(0),
            sent: Vec::new(),
            now: 0,
        }
    }

    fn request(&mut self, request: &Request) -> Result<u64, String> {
        let sent = &mut self.sent;
        self.channel.request(request, self.now, &mut |line| {
            sent.push(line.to_owned());
            Ok(())
        })
    }

    fn answer(&mut self, body: Value) -> Vec<Outcome> {
        self.channel
            .handle_line(&probe_line(&body))
            .expect("a line of the surface")
    }

    fn advance(&mut self, ms: u64) -> Vec<Outcome> {
        self.now += ms;
        self.channel.tick(self.now)
    }
}

fn reply(id: u64, result: Result<Value, String>) -> Outcome {
    Outcome::Reply { id, result }
}

fn failed(outcome: &Outcome) -> &str {
    match outcome {
        Outcome::Reply {
            result: Err(error), ..
        }
        | Outcome::Hello(Err(error)) => error,
        other => panic!("{other:?} did not fail"),
    }
}

// gpui-input.test.js: "a line of the control surface is the prefix and one JSON object".
#[test]
fn a_line_of_the_control_surface_is_the_prefix_and_one_json_object() {
    let body =
        parse_probe_line(&format!("{PROBE_PREFIX}{{\"id\":1,\"ok\":true}}")).expect("a body");
    assert_eq!(Value::Object(body), json!({"id": 1, "ok": true}));
    for other in [
        "{\"id\":1}".to_owned(),
        format!("log {PROBE_PREFIX}{{\"id\":1}}"),
        format!("{PROBE_PREFIX}not json"),
        format!("{PROBE_PREFIX}[1]"),
        format!("{PROBE_PREFIX}null"),
        PROBE_PREFIX.trim().to_owned(),
        String::new(),
    ] {
        assert!(parse_probe_line(&other).is_none(), "{other:?}");
    }
}

// gpui-input.test.js: "a stream is split into lines whatever its chunks are".
#[test]
fn a_stream_is_split_into_lines_whatever_its_chunks_are() {
    let mut lines = Vec::new();
    let mut splitter = LineSplitter::default();
    lines.extend(splitter.push("first\nsec"));
    lines.extend(splitter.push("ond\r\n\nthi"));
    assert_eq!(lines, ["first", "second", ""]);
    lines.extend(splitter.push("rd"));
    lines.extend(splitter.end());
    assert_eq!(splitter.end(), None);
    assert_eq!(lines, ["first", "second", "", "third"]);
}

// gpui-input.test.js: "the application announces its surface, in this version and for the
// E2E profile".
#[test]
fn the_application_announces_its_surface_in_this_version_and_for_the_e2e_profile() {
    let mut ok = Fixture::new();
    let hello = json!({"hello": 1, "identifier": EXPECTED_IDENTIFIER});
    assert_eq!(ok.answer(hello.clone()), [Outcome::Hello(Ok(hello))]);
    assert_eq!(
        ok.channel.next_deadline_ms(),
        None,
        "the hello timer is cleared"
    );

    let mut newer = Fixture::new();
    let outcomes = newer.answer(json!({"hello": 2, "identifier": EXPECTED_IDENTIFIER}));
    assert_eq!(
        failed(&outcomes[0]),
        "Unsupported control surface version 2; expected 1."
    );

    let mut other = Fixture::new();
    let outcomes =
        other.answer(json!({"hello": 1, "identifier": "com.example.mediatagger.gpui.dev"}));
    assert_eq!(
        failed(&outcomes[0]),
        "Refusing the control surface of \"com.example.mediatagger.gpui.dev\"; the session runs com.example.mediatagger.gpui.e2e."
    );

    // A second hello settles nothing.
    let mut again = Fixture::new();
    again.answer(json!({"hello": 1, "identifier": EXPECTED_IDENTIFIER}));
    assert!(again.answer(json!({"hello": 2})).is_empty());

    let mut silent = Fixture::new();
    assert!(silent.advance(29_999).is_empty());
    let outcomes = silent.advance(1);
    assert_eq!(
        failed(&outcomes[0]),
        "The application did not announce its control surface within 30000 ms."
    );
    assert_eq!(silent.channel.next_deadline_ms(), None);
}

// gpui-input.test.js: "requests are numbered, sent as one line and answered by their own ID".
#[test]
fn requests_are_numbered_sent_as_one_line_and_answered_by_their_own_id() {
    let mut fixture = Fixture::new();
    let first = fixture
        .request(&Request::Idle { timeout_ms: 2500 })
        .expect("idle");
    let second = fixture.request(&Request::Probe).expect("probe");
    assert_eq!((first, second), (1, 2));
    assert_eq!(
        fixture.sent,
        [
            "{\"id\":1,\"request\":\"idle\",\"timeoutMs\":2500}\n",
            "{\"id\":2,\"request\":\"probe\"}\n"
        ]
    );
    assert_eq!(fixture.channel.pending(), 2);

    // The answers may come in any order, and a line of the log is not one of them.
    assert!(fixture
        .channel
        .handle_line("the application logged this")
        .is_none());
    let second_body =
        json!({"id": 2, "ok": true, "idle": true, "busy": [], "snapshot": {"view": "gallery"}});
    let first_body = json!({"id": 1, "ok": true, "idle": false, "busy": ["thumbnails"], "waitedMs": 2500, "snapshot": {}});
    assert_eq!(
        fixture.answer(second_body.clone()),
        [reply(2, Ok(second_body))]
    );
    assert_eq!(
        fixture.answer(first_body.clone()),
        [reply(1, Ok(first_body))]
    );
    assert_eq!(fixture.channel.pending(), 0);
    assert_eq!(
        fixture.channel.next_deadline_ms(),
        Some(30_000),
        "only the hello timer is left"
    );
    // An answer nobody waits for changes nothing.
    assert!(fixture.answer(json!({"id": 1, "ok": true})).is_empty());
    fixture.request(&Request::idle()).expect("idle");
    let line: Value = serde_json::from_str(fixture.sent.last().expect("a line")).expect("JSON");
    assert_eq!(line["timeoutMs"], json!(IDLE_TIMEOUT_MS));
    // An id of the reply that is a whole number written with a fraction is the same id.
    assert_eq!(
        fixture.answer(json!({"id": 3.0, "ok": true})),
        [reply(3, Ok(json!({"id": 3.0, "ok": true})))]
    );
    assert!(fixture
        .channel
        .close("done")
        .iter()
        .all(|outcome| failed(outcome) == "done"));
}

// gpui-input.test.js: "a dialog answer is sent with its paths or as cancelled, and nothing
// else".
#[test]
fn a_dialog_answer_is_sent_with_its_paths_or_as_cancelled_and_nothing_else() {
    let mut fixture = Fixture::new();
    fixture
        .request(&Request::Dialog(Dialog::Paths(vec![
            "/tmp/s/media/a.csv".to_owned()
        ])))
        .expect("paths");
    fixture
        .request(&Request::Dialog(Dialog::Cancel))
        .expect("cancel");
    assert_eq!(
        fixture.sent,
        [
            "{\"id\":1,\"request\":\"dialog\",\"paths\":[\"/tmp/s/media/a.csv\"]}\n",
            "{\"id\":2,\"request\":\"dialog\",\"cancel\":true}\n"
        ]
    );
    let queued_1 = json!({"id": 1, "ok": true, "queued": 1});
    let queued_2 = json!({"id": 2, "ok": true, "queued": 2});
    assert_eq!(fixture.answer(queued_1.clone()), [reply(1, Ok(queued_1))]);
    assert_eq!(fixture.answer(queued_2.clone()), [reply(2, Ok(queued_2))]);
    for odd in [
        Dialog::Paths(vec![]),
        Dialog::Paths(vec!["relative/a.csv".to_owned()]),
        Dialog::Paths(vec!["/a".to_owned(); 9]),
    ] {
        let error = fixture
            .request(&Request::Dialog(odd.clone()))
            .expect_err(&format!("{odd:?}"));
        assert!(
            error.contains("a dialog answer is cancel or absolute paths"),
            "{error}"
        );
    }
    assert_eq!(fixture.sent.len(), 2, "nothing invalid was sent");
}

// gpui-input.test.js: "a locate request names its target and nothing else".
#[test]
fn a_locate_request_names_its_target_and_nothing_else() {
    let mut fixture = Fixture::new();
    fixture
        .request(&Request::Locate {
            name: "tile:4".to_owned(),
        })
        .expect("locate");
    assert_eq!(
        fixture.sent,
        ["{\"id\":1,\"request\":\"locate\",\"name\":\"tile:4\"}\n"]
    );
    let located = json!({"id": 1, "ok": true, "name": "tile:4", "bounds": {"x": 1, "y": 2, "width": 3, "height": 4}});
    let outcomes = fixture.answer(located);
    let Outcome::Reply {
        result: Ok(body), ..
    } = &outcomes[0]
    else {
        panic!("{outcomes:?}");
    };
    assert_eq!(
        body["bounds"],
        json!({"x": 1, "y": 2, "width": 3, "height": 4})
    );
    fixture
        .request(&Request::Locate {
            name: "tile:9".to_owned(),
        })
        .expect("locate");
    let outcomes = fixture
        .answer(json!({"id": 2, "ok": false, "error": "the last frame did not draw that target"}));
    assert_eq!(
        failed(&outcomes[0]),
        "The application refused the request: the last frame did not draw that target"
    );
    for name in ["", "@tile:1", "tile:01", "nope"] {
        let error = fixture
            .request(&Request::Locate {
                name: name.to_owned(),
            })
            .expect_err(name);
        assert!(
            error.contains("target") || error.contains('@'),
            "{name:?}: {error}"
        );
    }
    assert_eq!(fixture.sent.len(), 2, "nothing invalid was sent");
}

// gpui-input.test.js: "a refused request and a request the channel does not know fail with
// their reason". (A request kind outside the four cannot be written: it is an enum.)
#[test]
fn a_refused_request_fails_with_its_reason_and_an_odd_timeout_is_not_sent() {
    let mut fixture = Fixture::new();
    fixture.request(&Request::Probe).expect("probe");
    let outcomes = fixture
        .answer(json!({"id": 1, "ok": false, "error": "unknown request; expected probe or idle"}));
    assert_eq!(
        failed(&outcomes[0]),
        "The application refused the request: unknown request; expected probe or idle"
    );
    // No reason given, or one that is not text.
    fixture.request(&Request::Probe).expect("probe");
    assert_eq!(
        failed(&fixture.answer(json!({"id": 2, "ok": false}))[0]),
        "The application refused the request: no reason given"
    );
    fixture.request(&Request::Probe).expect("probe");
    assert_eq!(
        failed(&fixture.answer(json!({"id": 3, "ok": "yes", "error": {"a": 1}}))[0]),
        "The application refused the request: {\"a\":1}"
    );
    for timeout_ms in [0, -1, 120_001] {
        let error = fixture
            .request(&Request::Idle { timeout_ms })
            .expect_err(&timeout_ms.to_string());
        assert!(
            error.contains("an idle timeout is from 1 to 120000 ms"),
            "{error}"
        );
    }
    assert_eq!(fixture.sent.len(), 3, "nothing invalid was sent");
}

// gpui-input.test.js: "an application that does not answer fails the request after its
// timeout and a margin".
#[test]
fn an_application_that_does_not_answer_fails_the_request_after_its_timeout_and_a_margin() {
    let mut fixture = Fixture::new();
    fixture
        .request(&Request::Idle { timeout_ms: 20_000 })
        .expect("idle");
    fixture.request(&Request::Probe).expect("probe");
    let outcomes = fixture.advance(PROBE_MARGIN_MS);
    assert_eq!(
        outcomes.len(),
        1,
        "the idle request has its own timeout on top"
    );
    assert_eq!(
        outcomes[0],
        reply(
            2,
            Err("The application did not answer the probe request within 5000 ms.".to_owned())
        )
    );
    let outcomes = fixture.advance(20_000);
    assert_eq!(
        outcomes,
        [reply(
            1,
            Err("The application did not answer the idle request within 25000 ms.".to_owned())
        )]
    );
    // A late answer finds nobody.
    assert!(fixture.answer(json!({"id": 1, "ok": true})).is_empty());
    assert_eq!(fixture.channel.pending(), 0);
    // The deadline of the next timer is known to whoever sleeps until it.
    let mut other = Fixture::new();
    other.request(&Request::Probe).expect("probe");
    assert_eq!(other.channel.next_deadline_ms(), Some(5_000));
}

// gpui-input.test.js: "an application that exits fails what waits and everything after".
#[test]
fn an_application_that_exits_fails_what_waits_and_everything_after() {
    let mut fixture = Fixture::new();
    fixture.request(&Request::idle()).expect("idle");

    let outcomes = fixture
        .channel
        .close("The application exited (1); see process.log");
    assert!(fixture.channel.close("again").is_empty());

    assert_eq!(outcomes.len(), 2);
    assert!(
        matches!(&outcomes[0], Outcome::Hello(Err(error)) if error.starts_with("The application exited (1)"))
    );
    assert!(
        matches!(&outcomes[1], Outcome::Reply { id: 1, result: Err(error) } if error.starts_with("The application exited (1)"))
    );
    let error = fixture
        .request(&Request::Probe)
        .expect_err("after the exit");
    assert!(error.starts_with("The application exited (1)"), "{error}");
    assert_eq!(fixture.channel.next_deadline_ms(), None);
    assert_eq!(
        fixture.channel.closed(),
        Some("The application exited (1); see process.log")
    );
}

// gpui-input.test.js: "a request that cannot be written fails at once".
#[test]
fn a_request_that_cannot_be_written_fails_at_once() {
    let mut channel = ProbeChannel::for_e2e(0);
    let error = channel
        .request(&Request::Probe, 0, &mut |_| Err("write EPIPE".to_owned()))
        .expect_err("a broken pipe");
    assert_eq!(error, "write EPIPE");
    assert_eq!(channel.pending(), 0);
    assert_eq!(
        channel.next_deadline_ms(),
        Some(30_000),
        "only the hello timer is left"
    );
}
