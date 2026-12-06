//! The resident memory of a process and of every process it started, read from `/proc`.

use std::{fs, path::Path};

use serde_json::{Map, Value};

use super::number;

const KB_FIELDS: [&str; 6] = ["VmRSS", "VmHWM", "RssAnon", "RssFile", "RssShmem", "VmSwap"];

/// `Number.parseInt(text, 10)`: leading white space, a sign, digits; `None` is `NaN`.
fn parse_int(text: &str) -> Option<i64> {
    let text = text.trim_start();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = digits.bytes().take_while(u8::is_ascii_digit).count();
    let value: i64 = digits[..end].parse().ok()?;
    Some(if negative { -value } else { value })
}

/// `/proc/<pid>/status`: the name and the resident figures in kB, in the order of the file
/// (`Name` first). A figure that is no number is `null`.
pub fn parse_proc_status(text: &str) -> Map<String, Value> {
    let mut status = Map::new();
    status.insert("name".to_owned(), Value::Null);
    for line in text.split('\n') {
        // `^(\w+):\s+(.*)$`
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        if key.is_empty()
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            || !rest.starts_with(char::is_whitespace)
        {
            continue;
        }
        let value = rest.trim_start();
        if key == "Name" {
            status.insert("name".to_owned(), Value::from(value.trim().to_owned()));
        } else if KB_FIELDS.contains(&key) {
            status.insert(
                key.to_owned(),
                parse_int(value).map_or(Value::Null, |kb| number(kb as f64)),
            );
        }
    }
    status
}

/// `/proc/<pid>/smaps_rollup`: the proportional set size in kB, where shared pages count by
/// their share; `None` when the file has no such line.
pub fn parse_pss(text: &str) -> Option<i64> {
    text.split('\n').find_map(|line| {
        let digits = line
            .strip_prefix("Pss:")?
            .trim_start()
            .strip_suffix(" kB")?;
        let whole = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
        whole.then(|| digits.parse().ok()).flatten()
    })
}

/// The parent of a process from `/proc/<pid>/stat`, whose second field may hold spaces and
/// brackets.
pub fn parse_parent(stat: &str) -> Option<u64> {
    let start = stat.rfind(')').map_or(1, |at| at + 2);
    let rest = stat.get(start..).unwrap_or("");
    let field = rest.split(' ').nth(1)?;
    // `Number(field)`: empty is 0, anything but a plain whole number is not an integer here.
    if field.trim().is_empty() {
        return Some(0);
    }
    field.parse().ok()
}

/// `root` and every process below it, parents first (a breadth-first walk).
pub fn descendants(parents: &[(u64, Option<u64>)], root: u64) -> Vec<u64> {
    let mut found = Vec::new();
    let mut pending = std::collections::VecDeque::from([root]);
    while let Some(pid) = pending.pop_front() {
        found.push(pid);
        for (child, parent) in parents {
            if *parent == Some(pid) {
                pending.push_back(*child);
            }
        }
    }
    found
}

/// The resident memory of `pid` and of every process it started, read from `proc_root`.
pub fn memory_of_tree(pid: u64, proc_root: &Path) -> Value {
    let mut names: Vec<String> = fs::read_dir(proc_root)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let mut parents: Vec<(u64, Option<u64>)> = Vec::new();
    for name in names {
        if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let Ok(number) = name.parse::<u64>() else {
            continue;
        };
        // The process may end while the table is read.
        if let Ok(stat) = fs::read(proc_root.join(&name).join("stat")) {
            parents.push((number, parse_parent(&String::from_utf8_lossy(&stat))));
        }
    }
    let mut processes = Vec::new();
    let (mut rss, mut pss_total) = (0.0, 0.0);
    for member in descendants(&parents, pid) {
        let directory = proc_root.join(member.to_string());
        let Ok(status) = fs::read(directory.join("status")) else {
            continue;
        };
        let mut object = Map::new();
        object.insert("pid".to_owned(), Value::from(member));
        let status = parse_proc_status(&String::from_utf8_lossy(&status));
        rss += status.get("VmRSS").and_then(Value::as_f64).unwrap_or(0.0);
        object.extend(status);
        let pss = fs::read(directory.join("smaps_rollup"))
            .ok()
            .and_then(|text| parse_pss(&String::from_utf8_lossy(&text)));
        pss_total += pss.unwrap_or(0) as f64;
        object.insert(
            "Pss".to_owned(),
            pss.map_or(Value::Null, |kb| number(kb as f64)),
        );
        processes.push(Value::Object(object));
    }
    let mut result = Map::new();
    result.insert("processes".to_owned(), Value::Array(processes));
    result.insert("totalRssKb".to_owned(), number(rss));
    result.insert("totalPssKb".to_owned(), number(pss_total));
    Value::Object(result)
}
