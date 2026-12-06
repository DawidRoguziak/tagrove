use std::{fs, os::unix::fs::symlink, path::Path};

use serde_json::json;

use super::{
    fingerprint::{fingerprint_of, fingerprint_tree, Entry},
    frames::{frame_stats, parse_frame_log, percentile, round, Frame},
    memory::{descendants, memory_of_tree, parse_parent, parse_proc_status, parse_pss},
    *,
};
use crate::fsx;

fn text(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("JSON")
}

/// The tree of the Node test (`measure-support.test.js`): two files, modified at the same
/// second.
fn tree() -> tempfile::TempDir {
    let root = tempfile::Builder::new()
        .prefix("media-tagger-measure-test-")
        .tempdir()
        .expect("temporary directory");
    fs::create_dir_all(root.path().join("a/b")).expect("create the folders");
    fs::write(root.path().join("a/one.png"), "1234").expect("write");
    fs::write(root.path().join("a/b/two.png"), "56").expect("write");
    for file in ["a/one.png", "a/b/two.png"] {
        fsx::set_times_at(&root.path().join(file), 1_600_000_000.0).expect("set times");
    }
    root
}

fn run_args(args: &[&str]) -> Result<Value, Failure> {
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    run(&args, Path::new("/nonexistent-proc"))
}

#[test]
fn a_fingerprint_counts_files_and_bytes_and_does_not_depend_on_the_listing_order() {
    let root = tree();
    let first = fingerprint_tree(root.path()).expect("fingerprint");
    assert_eq!((first.files, first.bytes.as_str()), (2, "6"));
    assert_eq!(first.sha256.len(), 64);
    assert_eq!(fingerprint_tree(root.path()).expect("again"), first);
    let entries = [
        Entry {
            relative: "a/one.png".to_owned(),
            size: 4,
            mtime_ns: 1_600_000_000_000_000_000,
            link: false,
        },
        Entry {
            relative: "a/b/two.png".to_owned(),
            size: 2,
            mtime_ns: 1_600_000_000_000_000_000,
            link: false,
        },
    ];
    assert_eq!(fingerprint_of(&entries), first);
    let reversed = [entries[1].clone(), entries[0].clone()];
    assert_eq!(fingerprint_of(&reversed), first);
    // The hash node printed for the same tree (a/one.png, a/b/two.png at 1600000000 s).
    assert_eq!(
        first.sha256,
        "d05afd00a2d4fbab0c3cf6a2bb46f5d6c09b5dfe5363ac5f6de617ddb448e115"
    );
    assert_eq!(
        text(&first.to_json()),
        "{\n  \"files\": 2,\n  \"bytes\": \"6\",\n  \"sha256\": \"d05afd00a2d4fbab0c3cf6a2bb46f5d6c09b5dfe5363ac5f6de617ddb448e115\"\n}"
    );
}

#[test]
fn a_changed_size_time_or_name_and_an_added_or_removed_file_change_the_fingerprint() {
    let root = tree();
    let base = root.path();
    let before = fingerprint_tree(base).expect("fingerprint");
    let one = base.join("a/one.png");
    let changed = |change: &dyn Fn(), undo: &dyn Fn()| {
        change();
        assert_ne!(fingerprint_tree(base).expect("after").sha256, before.sha256);
        undo();
        assert_eq!(fingerprint_tree(base).expect("undone"), before);
    };
    // Same size, later time: a rewrite in place.
    changed(
        &|| fsx::set_times_at(&one, 1_600_000_001.0).expect("touch"),
        &|| fsx::set_times_at(&one, 1_600_000_000.0).expect("touch"),
    );
    changed(
        &|| fs::rename(&one, base.join("a/uno.png")).expect("rename"),
        &|| fs::rename(base.join("a/uno.png"), &one).expect("rename back"),
    );
    changed(
        &|| fs::write(base.join("new.png"), "").expect("write"),
        &|| fs::remove_file(base.join("new.png")).expect("remove"),
    );
    changed(
        &|| {
            fs::write(&one, "12345").expect("write");
            fsx::set_times_at(&one, 1_600_000_000.0).expect("touch");
        },
        &|| {
            fs::write(&one, "1234").expect("write");
            fsx::set_times_at(&one, 1_600_000_000.0).expect("touch");
        },
    );
}

#[test]
fn a_symbolic_link_is_listed_as_a_link_and_not_followed() {
    let root = tree();
    let before = fingerprint_tree(root.path()).expect("fingerprint");
    symlink(root.path().join("a"), root.path().join("again")).expect("symlink");
    let after = fingerprint_tree(root.path()).expect("fingerprint");
    assert_eq!(after.files, before.files + 1);
    let links: Vec<_> = fingerprint::list_tree(root.path())
        .expect("list")
        .into_iter()
        .filter(|entry| entry.link)
        .collect();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].relative, "again");
    assert_eq!(fingerprint::line(&links[0]).split('\t').next(), Some("l"));
}

#[test]
fn a_missing_directory_is_an_error_worded_as_node_worded_it() {
    let error = fingerprint_tree(Path::new("/nonexistent-xtask-tree")).expect_err("missing");
    assert_eq!(
        error,
        "ENOENT: no such file or directory, realpath '/nonexistent-xtask-tree'"
    );
}

#[test]
fn the_frame_log_is_read_line_by_line_and_a_cut_last_line_is_dropped() {
    let frame = |frame: f64, start_us: f64, took_us: f64| Frame {
        frame,
        start_us,
        took_us,
    };
    assert_eq!(
        parse_frame_log("1 1000 250\n2 17600 300\n"),
        Ok(vec![frame(1.0, 1000.0, 250.0), frame(2.0, 17600.0, 300.0)])
    );
    assert_eq!(parse_frame_log(""), Ok(Vec::new()));
    assert_eq!(
        parse_frame_log("1 1000 250\n2 176").map(|frames| frames.len()),
        Ok(1)
    );
    assert!(parse_frame_log("1 1000 250\nframe two\n3 1 1\n")
        .expect_err("a bad line")
        .starts_with("Line 2 of the frame log is not a frame: \"frame two\""));
    assert!(parse_frame_log("1 1000\n")
        .expect_err("a short line")
        .starts_with("Line 1 of the frame log"));
    // Only ASCII digits and one space between the numbers count.
    assert!(parse_frame_log("1  2 3\n").is_err());
    assert!(parse_frame_log("1 2 3 \n").is_err());
}

#[test]
fn a_percentile_is_the_nearest_rank() {
    let values: Vec<f64> = (1..=10).map(f64::from).collect();
    assert_eq!(percentile(&values, 50.0), Some(5.0));
    assert_eq!(percentile(&values, 95.0), Some(10.0));
    assert_eq!(percentile(&values, 0.0), Some(1.0));
    assert_eq!(percentile(&[7.0], 99.0), Some(7.0));
    assert_eq!(percentile(&[], 50.0), None);
}

#[test]
fn frame_statistics_cover_the_frames_between_two_probes() {
    let frame = |frame: f64, start_us: f64, took_us: f64| Frame {
        frame,
        start_us,
        took_us,
    };
    let frames = [
        frame(1.0, 0.0, 40_000.0),
        frame(2.0, 100_000.0, 2_000.0),
        frame(3.0, 116_000.0, 4_000.0),
        frame(4.0, 132_000.0, 20_000.0),
        frame(5.0, 500_000.0, 1_000.0),
    ];
    assert_eq!(
        frame_stats(&frames, 1.0, 4.0, 16.7),
        json!({
            "frames": 3,
            "spanMs": 52,
            "tookMs": { "mean": 8.67, "p50": 4, "p95": 20, "p99": 20, "max": 20 },
            "over": 1,
            "intervalMs": { "mean": 16, "p50": 16, "p95": 16, "p99": 16, "max": 16 }
        })
    );
    assert_eq!(
        frame_stats(&frames, 0.0, f64::INFINITY, 16.7)["frames"],
        json!(5)
    );
    assert_eq!(
        frame_stats(&frames, 5.0, f64::INFINITY, 16.7),
        json!({
            "frames": 0,
            "spanMs": 0,
            "tookMs": { "mean": null, "p50": null, "p95": null, "p99": null, "max": null },
            "over": 0,
            "intervalMs": { "mean": null, "p50": null, "p95": null, "p99": null, "max": null }
        })
    );
}

/// What node printed for the same log (`measure.js frames <log> 0 3`, JSON as `JSON.stringify`
/// writes it: whole numbers without a fraction).
#[test]
fn the_statistics_print_as_node_printed_them() {
    let frames = parse_frame_log("1 1000 250\n2 17600 300\n3 17900 9000\n").expect("a log");
    assert_eq!(
        text(&frame_stats(&frames, 0.0, 3.0, 16.7)),
        r#"{
  "frames": 3,
  "spanMs": 25.9,
  "tookMs": {
    "mean": 3.18,
    "p50": 0.3,
    "p95": 9,
    "p99": 9,
    "max": 9
  },
  "over": 0,
  "intervalMs": {
    "mean": 8.45,
    "p50": 0.3,
    "p95": 16.6,
    "p99": 16.6,
    "max": 16.6
  }
}"#
    );
    assert_eq!(
        text(&frame_stats(&frames, 1.0, f64::INFINITY, 16.7)),
        r#"{
  "frames": 2,
  "spanMs": 9.3,
  "tookMs": {
    "mean": 4.65,
    "p50": 0.3,
    "p95": 9,
    "p99": 9,
    "max": 9
  },
  "over": 0,
  "intervalMs": {
    "mean": 0.3,
    "p50": 0.3,
    "p95": 0.3,
    "p99": 0.3,
    "max": 0.3
  }
}"#
    );
}

/// `toFixed` decides on the exact value of the double and takes the larger neighbour at a tie.
#[test]
fn rounding_is_javascripts_to_fixed() {
    assert_eq!(round(0.125, 2), 0.13);
    assert_eq!(round(2.675, 2), 2.67);
    assert_eq!(round(1.005, 2), 1.0);
    assert_eq!(round(0.25, 1), 0.3);
    assert_eq!(round(0.35, 1), 0.3);
    assert_eq!(round(10.235, 2), 10.23);
    assert_eq!(round(8.675, 2), 8.68);
    assert_eq!(round(25.95, 1), 25.9);
    // 190 values and the text node's `toFixed` gave for each.
    for line in include_str!("to_fixed.golden.tsv").lines() {
        let [value, digits, expected] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let digits: usize = digits.parse().expect("digits");
        let expected: f64 = expected.parse().expect("a number");
        assert_eq!(
            round(value.parse().expect("a number"), digits),
            expected,
            "{value}.toFixed({digits})"
        );
    }
}

#[test]
fn the_resident_figures_and_the_parent_of_a_process_are_read_from_its_proc_files() {
    let status = parse_proc_status(
        "Name:\tmedia_tagger_gpui\nUmask:\t0022\nVmHWM:\t  412345 kB\nVmRSS:\t  398765 kB\nRssAnon:\t  300000 kB\nRssFile:\t   90000 kB\nRssShmem:\t    8765 kB\nVmSwap:\t       0 kB\nThreads:\t40\n",
    );
    // The keys come in the order of the file.
    assert_eq!(
        text(&Value::Object(status)),
        "{\n  \"name\": \"media_tagger_gpui\",\n  \"VmHWM\": 412345,\n  \"VmRSS\": 398765,\n  \"RssAnon\": 300000,\n  \"RssFile\": 90000,\n  \"RssShmem\": 8765,\n  \"VmSwap\": 0\n}"
    );
    assert_eq!(parse_proc_status("Threads:\t1\n")["name"], Value::Null);
    assert_eq!(
        parse_pss("Rss:  10 kB\nPss:                1234 kB\nPss_Dirty: 5 kB\n"),
        Some(1234)
    );
    assert_eq!(parse_pss("Rss: 10 kB\n"), None);
    assert_eq!(
        parse_parent("4242 (Web Content) x) S 4100 4242 4242 0 -1"),
        Some(4100)
    );
    assert_eq!(parse_parent("1 (init) S 0 1 1"), Some(0));
    assert_eq!(parse_parent("garbage"), None);
}

#[test]
fn the_memory_of_a_process_counts_the_processes_it_started_and_no_others() {
    let proc = tempfile::Builder::new()
        .prefix("media-tagger-measure-proc-")
        .tempdir()
        .expect("temporary directory");
    let add = |pid: u32, parent: u32, name: &str, rss: u32, pss: Option<u32>| {
        let directory = proc.path().join(pid.to_string());
        fs::create_dir(&directory).expect("create the process");
        fs::write(
            directory.join("stat"),
            format!("{pid} ({name}) S {parent} 1 1"),
        )
        .expect("stat");
        fs::write(
            directory.join("status"),
            format!("Name:\t{name}\nVmRSS:\t{rss} kB\n"),
        )
        .expect("status");
        if let Some(pss) = pss {
            fs::write(directory.join("smaps_rollup"), format!("Pss:\t{pss} kB\n")).expect("smaps");
        }
    };
    add(10, 1, "media_tagger", 200, Some(150));
    add(11, 10, "WebKitWebProcess", 500, Some(400));
    add(12, 11, "helper", 30, None);
    add(20, 1, "other", 9000, Some(9000));
    fs::create_dir(proc.path().join("self")).expect("a non-numeric entry");

    let memory = memory_of_tree(10, proc.path());

    assert_eq!(
        memory,
        json!({
            "processes": [
                { "pid": 10, "name": "media_tagger", "VmRSS": 200, "Pss": 150 },
                { "pid": 11, "name": "WebKitWebProcess", "VmRSS": 500, "Pss": 400 },
                { "pid": 12, "name": "helper", "VmRSS": 30, "Pss": null }
            ],
            "totalRssKb": 730,
            "totalPssKb": 550
        })
    );
    assert_eq!(
        descendants(&[(2, Some(1)), (3, Some(2)), (4, Some(1))], 2),
        [2, 3]
    );
    // A process that is not there has no members besides itself, and none has a status.
    assert_eq!(
        memory_of_tree(999, proc.path()),
        json!({ "processes": [], "totalRssKb": 0, "totalPssKb": 0 })
    );
}

#[test]
fn the_command_line_reads_a_fingerprint_and_frame_statistics_and_refuses_anything_else() {
    let root = tree();
    let log = root.path().join("frames.log");
    fs::write(&log, "1 0 1000\n2 16000 3000\n3 32000 2000\n").expect("write the log");
    let log = log.to_string_lossy().into_owned();
    let directory = root.path().join("a").to_string_lossy().into_owned();

    assert_eq!(
        run_args(&["frames", &log, "1", "3"]).expect("frames")["frames"],
        json!(2)
    );
    assert_eq!(
        run_args(&["frames", &log]).expect("frames")["frames"],
        json!(3)
    );
    assert_eq!(
        run_args(&["fingerprint", &directory]).expect("fingerprint")["files"],
        json!(2)
    );
    for args in [
        &[][..],
        &["frames"],
        &["memory"],
        &["scan", "x"],
        &["fingerprint"],
        &["fingerprint", "a", "b"],
        &["frames", "a", "1", "2", "3"],
    ] {
        match run_args(args) {
            Err(Failure::Usage(message)) => {
                assert!(
                    message.starts_with("Usage: cargo xtask measure <command>"),
                    "{args:?}"
                )
            }
            other => panic!("{args:?}: {other:?}"),
        }
    }
    for args in [
        &["frames", &log, "one"][..],
        &["memory", "self"],
        &["frames", &log, "1", "x"],
        &["memory", "1234567890123456"],
    ] {
        match run_args(args) {
            Err(Failure::Usage(message)) => assert!(
                message.contains("must be a whole number\nUsage:"),
                "{args:?}: {message}"
            ),
            other => panic!("{args:?}: {other:?}"),
        }
    }
    // The log is read first: a missing one is an error before the numbers are looked at.
    match run_args(&["frames", "/nonexistent-xtask-log", "x"]) {
        Err(Failure::Read(message)) => assert!(message.starts_with("ENOENT"), "{message}"),
        other => panic!("{other:?}"),
    }
}
