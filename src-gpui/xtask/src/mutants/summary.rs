//! `src-gpui/target-mutants/run/summary.json` and the counts printed after a run: what
//! `/review-changes --mutants` (step 4b) and `/deep-review` read. The schema, the key order and the
//! printed lines are those of the former `scripts/mutants.mjs`; do not change them.

use std::path::Path;

use serde_json::{json, Value};

use super::{options::package_of, options::RunOptions, Layout};

/// The output directory of cargo-mutants as the summary names it, relative to the root.
pub const OUTPUT: &str = "src-gpui/target-mutants/run/mutants.out";

/// The survivors of `missed.txt` as records: `crates/x/src/a.rs:12:5: replace > with >= in f`
/// gives the path under `src-gpui/`, the line, the column and the mutation; another line gives
/// only the mutation.
pub fn parse_missed(text: &str) -> Vec<Value> {
    text.split('\n')
        .filter(|line| !line.is_empty())
        .map(|line| match split_missed(line) {
            Some((path, line_number, column, mutation)) => json!({
                "path": format!("src-gpui/{path}"),
                "line": number(line_number),
                "column": number(column),
                "mutation": mutation,
            }),
            None => json!({
                "path": null,
                "line": null,
                "column": null,
                "mutation": line,
            }),
        })
        .collect()
}

/// `^([^:]+):(\d+):(\d+): (.*)$` with JavaScript's `.` (no line terminator).
fn split_missed(line: &str) -> Option<(&str, &str, &str, &str)> {
    let (path, rest) = line.split_once(':')?;
    let (line_number, rest) = rest.split_once(':')?;
    let (column, mutation) = rest.split_once(':')?;
    let mutation = mutation.strip_prefix(' ')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let terminator = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    (!path.is_empty() && digits(line_number) && digits(column) && !mutation.contains(terminator))
        .then_some((path, line_number, column, mutation))
}

/// A run of ASCII digits as a JSON number, as JavaScript's `Number` reads it.
fn number(digits: &str) -> Value {
    match digits.parse::<u64>() {
        Ok(value) => json!(value),
        Err(_) => json!(digits.parse::<f64>().unwrap_or(f64::NAN)),
    }
}

/// The record of a run whose output is in `<scratch>/run/mutants.out`, written to
/// `summary.json` and printed as counts and survivors.
pub fn summarize(
    layout: &Layout,
    options: &RunOptions,
    base: Option<&str>,
    code: u8,
) -> Result<(), String> {
    let out = Path::new(&layout.scratch).join("run/mutants.out");
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap_or_default();
    let lines = |name: &str| {
        read(name)
            .split('\n')
            .filter(|line| !line.is_empty())
            .count()
    };
    let missed = lines("missed.txt");
    let record = json!({
        "exit_code": code,
        "mode": if options.all { "all" } else { "diff" },
        "base": base,
        "crates": crates(options),
        "files": options.files,
        "caught": lines("caught.txt"),
        "missed": missed,
        "timeout": lines("timeout.txt"),
        "unviable": lines("unviable.txt"),
        "survivors": parse_missed(&read("missed.txt")),
        "output": OUTPUT,
    });
    write_summary(layout, &record)?;
    println!(
        "mutants: caught {}, missed {}, timeout {}, unviable {}",
        record["caught"], record["missed"], record["timeout"], record["unviable"]
    );
    if missed > 0 {
        println!("mutants: survivors (no test noticed them), {OUTPUT}/missed.txt:");
        print!("{}", read("missed.txt"));
    }
    Ok(())
}

/// The record of a diff run with nothing to mutate.
pub fn empty_record(options: &RunOptions, base: &str) -> Value {
    json!({
        "exit_code": 0,
        "mode": "diff",
        "base": base,
        "crates": crates(options),
        "files": options.files,
        "caught": 0,
        "missed": 0,
        "timeout": 0,
        "unviable": 0,
        "survivors": [],
        "output": null,
    })
}

fn crates(options: &RunOptions) -> Vec<&'static str> {
    options.crates.iter().map(|name| package_of(name)).collect()
}

/// `summary.json`: two-space indentation and a final newline, keys in the order above.
pub fn write_summary(layout: &Layout, record: &Value) -> Result<(), String> {
    let dir = Path::new(&layout.scratch).join("run");
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    let path = dir.join("summary.json");
    let text = serde_json::to_string_pretty(record).map_err(|error| error.to_string())?;
    std::fs::write(&path, format!("{text}\n"))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mutants::options::parse_run_args;

    #[test]
    fn parse_missed_turns_missed_txt_into_repository_paths_with_line_column_and_mutation() {
        assert_eq!(
            parse_missed(
                "crates/media_tagger_core/src/db.rs:12:5: replace > with >= in f\nodd line\n"
            ),
            vec![
                json!({
                    "path": "src-gpui/crates/media_tagger_core/src/db.rs",
                    "line": 12,
                    "column": 5,
                    "mutation": "replace > with >= in f",
                }),
                json!({"path": null, "line": null, "column": null, "mutation": "odd line"}),
            ]
        );
        assert!(parse_missed("").is_empty());
        assert_eq!(
            parse_missed("a.rs:1:2: x: y\r\n")[0]["path"],
            Value::Null,
            "JavaScript's . does not match the carriage return"
        );
        assert_eq!(parse_missed("a.rs:1:2: x: y")[0]["mutation"], "x: y");
        assert_eq!(parse_missed("a.rs:1:2:x")[0]["path"], Value::Null);
        assert_eq!(parse_missed(":1:2: x")[0]["path"], Value::Null);
    }

    #[test]
    fn the_summary_keeps_the_keys_in_the_order_the_skills_read_and_prints_the_counts() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let layout = Layout::of(directory.path().to_str().expect("utf-8"));
        let out = Path::new(&layout.scratch).join("run/mutants.out");
        std::fs::create_dir_all(&out).expect("create the output");
        std::fs::write(out.join("caught.txt"), "a\nb\n\nc\n").expect("caught");
        std::fs::write(
            out.join("missed.txt"),
            "crates/media_tagger_client/src/x.rs:3:9: replace == with != in g\n",
        )
        .expect("missed");
        let options = parse_run_args(&["--crate".to_owned(), "client".to_owned()]).expect("ok");

        summarize(&layout, &options, Some("abc"), 2).expect("the summary");

        let text = std::fs::read_to_string(Path::new(&layout.scratch).join("run/summary.json"))
            .expect("read the summary");
        assert_eq!(
            text,
            r#"{
  "exit_code": 2,
  "mode": "diff",
  "base": "abc",
  "crates": [
    "media_tagger_client"
  ],
  "files": [],
  "caught": 3,
  "missed": 1,
  "timeout": 0,
  "unviable": 0,
  "survivors": [
    {
      "path": "src-gpui/crates/media_tagger_client/src/x.rs",
      "line": 3,
      "column": 9,
      "mutation": "replace == with != in g"
    }
  ],
  "output": "src-gpui/target-mutants/run/mutants.out"
}
"#
        );
    }

    #[test]
    fn an_empty_diff_has_a_record_with_no_output() {
        let options = parse_run_args(&[]).expect("ok");
        assert_eq!(
            serde_json::to_string(&empty_record(&options, "f00")).expect("json"),
            r#"{"exit_code":0,"mode":"diff","base":"f00","crates":["media_tagger_core","media_tagger_client"],"files":[],"caught":0,"missed":0,"timeout":0,"unviable":0,"survivors":[],"output":null}"#
        );
    }
}
