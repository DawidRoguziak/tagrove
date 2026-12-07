//! The options of `cargo xtask mutants` and the arguments of cargo-mutants they become (the
//! former `parseRunArgs` and `cargoMutantsArgs` of `scripts/mutants.mjs`). There is no
//! `--in-place` and no crate outside the core and the client (ADR 0073).

use super::{CRATES, SANDBOX};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOptions {
    /// Every mutant of the selected crates instead of the diff.
    pub all: bool,
    /// The diff's base: merge-base(<base>, HEAD).
    pub base: String,
    /// Short names (`core`, `client`), in the order given; both when none is given.
    pub crates: Vec<&'static str>,
    pub files: Vec<String>,
    pub res: Vec<String>,
    pub jobs: u32,
    pub list: bool,
    pub shard: Option<String>,
}

pub fn parse_run_args(argv: &[String]) -> Result<RunOptions, String> {
    let mut options = RunOptions {
        all: false,
        base: "main".to_owned(),
        crates: Vec::new(),
        files: Vec::new(),
        res: Vec::new(),
        jobs: 4,
        list: false,
        shard: None,
    };
    let mut rest = argv.iter();
    while let Some(arg) = rest.next() {
        let mut value = || match rest.next() {
            Some(next) if !next.starts_with("--") => Ok(next.clone()),
            _ => Err(format!("{arg} needs a value")),
        };
        match arg.as_str() {
            "--all" => options.all = true,
            "--list" => options.list = true,
            "--base" => options.base = value()?,
            "--file" => options.files.push(value()?),
            "--re" => options.res.push(value()?),
            "--shard" => {
                let shard = value()?;
                if !shard_is_valid(&shard) {
                    return Err("--shard takes k/n with 0 <= k < n".to_owned());
                }
                options.shard = Some(shard);
            }
            "--jobs" => {
                let jobs = js_number(&value()?);
                if jobs.fract() != 0.0 || !(1.0..=8.0).contains(&jobs) {
                    return Err("--jobs takes 1 to 8".to_owned());
                }
                options.jobs = jobs as u32;
            }
            "--crate" => {
                let name = value()?;
                let Some((short, _)) = CRATES.iter().find(|(short, _)| *short == name) else {
                    return Err(
                        "--crate takes core or client; the GPUI adapter is out of scope (ADR 0073)"
                            .to_owned(),
                    );
                };
                options.crates.push(short);
            }
            "--in-place" => {
                return Err(
                    "--in-place is refused: mutants never touch the working tree (ADR 0073)"
                        .to_owned(),
                )
            }
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    if options.crates.is_empty() {
        options.crates = CRATES.iter().map(|(short, _)| *short).collect();
    }
    Ok(options)
}

/// The full package name of a short crate name of [`CRATES`].
pub fn package_of(short: &str) -> &'static str {
    CRATES
        .iter()
        .find(|(name, _)| *name == short)
        .map(|(_, package)| *package)
        .unwrap_or_else(|| unreachable!("{short} is not a crate of CRATES"))
}

/// `k/n` of ASCII digits with `k < n`.
fn shard_is_valid(shard: &str) -> bool {
    let Some((k, n)) = shard.split_once('/') else {
        return false;
    };
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    digits(k) && digits(n) && js_number(k) < js_number(n)
}

/// JavaScript's `Number(text)` for what an option value can be: white space around it is
/// ignored, the empty string is 0, `0x`/`0o`/`0b` literals and decimal numbers with a fraction
/// or an exponent are read, anything else is NaN.
fn js_number(text: &str) -> f64 {
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if text.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix).map_or(f64::NAN, |value| value as f64);
        }
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned == "Infinity" {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (&unsigned[..at], Some(&unsigned[at + 1..])),
        None => (unsigned, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let mantissa_ok =
        digits(whole) && digits(fraction) && !(whole.is_empty() && fraction.is_empty());
    let exponent_ok = exponent.is_none_or(|exponent| {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !exponent.is_empty() && digits(exponent)
    });
    if mantissa_ok && exponent_ok {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// The arguments of `cargo mutants` inside the sandbox: its paths, the project's config, and
/// the filters of the options.
pub fn cargo_mutants_args(options: &RunOptions, diff_file: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "mutants".to_owned(),
        "--dir".to_owned(),
        SANDBOX.src.to_owned(),
        "--config".to_owned(),
        format!("{}/.config/mutants.toml", SANDBOX.src),
        "--output".to_owned(),
        format!("{}/run", SANDBOX.out),
        "--jobs".to_owned(),
        options.jobs.to_string(),
    ];
    for name in &options.crates {
        args.extend(["--package".to_owned(), package_of(name).to_owned()]);
    }
    for glob in &options.files {
        args.extend(["--file".to_owned(), glob.clone()]);
    }
    // One argument: a regex that starts with `-` (`-= with /=`) would otherwise be read by
    // cargo-mutants as an option of its own.
    for re in &options.res {
        args.push(format!("--re={re}"));
    }
    if let Some(shard) = &options.shard {
        args.extend(["--shard".to_owned(), shard.clone()]);
    }
    if let Some(diff_file) = diff_file {
        args.extend(["--in-diff".to_owned(), diff_file.to_owned()]);
    }
    if options.list {
        args.push("--list".to_owned());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<RunOptions, String> {
        parse_run_args(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
    }

    fn refused(args: &[&str], needle: &str) {
        let error = parse(args).expect_err("refused");
        assert!(error.contains(needle), "{args:?}: {error}");
    }

    #[test]
    fn run_options_defaults_and_in_place_the_adapter_and_unknown_options_are_refused() {
        assert_eq!(
            parse(&[]),
            Ok(RunOptions {
                all: false,
                base: "main".to_owned(),
                crates: vec!["core", "client"],
                files: Vec::new(),
                res: Vec::new(),
                jobs: 4,
                list: false,
                shard: None,
            })
        );
        assert_eq!(
            parse(&["--shard", "0/10"]).map(|options| options.shard),
            Ok(Some("0/10".to_owned()))
        );
        refused(&["--shard", "10/10"], "k/n");
        refused(&["--shard", "1"], "k/n");
        let options = parse(&[
            "--crate",
            "core",
            "--file",
            "src/db.rs",
            "--jobs",
            "3",
            "--list",
        ])
        .expect("ok");
        assert_eq!(
            (options.crates, options.files, options.jobs, options.list),
            (vec!["core"], vec!["src/db.rs".to_owned()], 3, true)
        );
        refused(&["--in-place"], "refused");
        refused(&["--crate", "gpui"], "out of scope");
        refused(&["--crate", "media_tagger_gpui"], "out of scope");
        refused(&["-p", "media_tagger_gpui"], "unknown option");
        refused(&["--jobs", "0"], "1 to 8");
        refused(&["--base"], "needs a value");
    }

    #[test]
    fn the_messages_are_those_of_the_javascript_runner() {
        assert_eq!(
            parse(&["--in-place"]),
            Err(
                "--in-place is refused: mutants never touch the working tree (ADR 0073)".to_owned()
            )
        );
        assert_eq!(
            parse(&["--crate", "gpui"]),
            Err(
                "--crate takes core or client; the GPUI adapter is out of scope (ADR 0073)"
                    .to_owned()
            )
        );
        assert_eq!(parse(&["-p"]), Err("unknown option -p".to_owned()));
        assert_eq!(
            parse(&["--file", "--all"]),
            Err("--file needs a value".to_owned())
        );
        assert_eq!(
            parse(&["--shard", "a/b"]),
            Err("--shard takes k/n with 0 <= k < n".to_owned())
        );
        assert_eq!(
            parse(&["--jobs", "9"]),
            Err("--jobs takes 1 to 8".to_owned())
        );
        assert_eq!(
            parse(&["--jobs", "2.5"]),
            Err("--jobs takes 1 to 8".to_owned())
        );
        assert_eq!(
            parse(&["--jobs", "x"]),
            Err("--jobs takes 1 to 8".to_owned())
        );
    }

    #[test]
    fn values_are_read_as_javascript_numbers() {
        for (text, jobs) in [
            ("3", 3),
            (" 3 ", 3),
            ("3.0", 3),
            ("0x3", 3),
            ("1e0", 1),
            ("+8", 8),
        ] {
            assert_eq!(
                parse(&["--jobs", text]).map(|options| options.jobs),
                Ok(jobs),
                "{text}"
            );
        }
        assert_eq!(js_number(""), 0.0);
        assert!(js_number("inf").is_nan());
        assert!(js_number("1.2.3").is_nan());
        assert_eq!(js_number("-Infinity"), f64::NEG_INFINITY);
        assert_eq!(
            parse(&["--shard", "09/10"]).map(|o| o.shard),
            Ok(Some("09/10".to_owned()))
        );
        refused(&["--shard", "2/02"], "k/n");
        refused(&["--shard", "1/2 "], "k/n");
    }

    #[test]
    fn cargo_mutants_runs_on_the_sandboxs_paths_with_the_projects_config() {
        let args = cargo_mutants_args(
            &parse(&["--crate", "client"]).expect("ok"),
            Some("/work/out/run-input/diff.patch"),
        );
        assert_eq!(args[0], "mutants");
        let value = |flag: &str| {
            let at = args.iter().position(|arg| arg == flag).expect(flag);
            args[at + 1].clone()
        };
        assert_eq!(value("--dir"), SANDBOX.src);
        assert_eq!(
            value("--config"),
            format!("{}/.config/mutants.toml", SANDBOX.src)
        );
        assert!(value("--output").starts_with(&format!("{}/", SANDBOX.out)));
        assert_eq!(value("--package"), "media_tagger_client");
        assert_eq!(value("--in-diff"), "/work/out/run-input/diff.patch");
        assert!(!args.iter().any(|arg| arg == "--in-place"));
        let filtered =
            cargo_mutants_args(&parse(&["--re", "parse_filter_tags"]).expect("ok"), None);
        assert!(filtered.iter().any(|arg| arg == "--re=parse_filter_tags"));
        let dashed =
            cargo_mutants_args(&parse(&["--re", "-= with /= in align"]).expect("ok"), None);
        assert!(dashed.iter().any(|arg| arg == "--re=-= with /= in align"));
        assert!(!dashed
            .iter()
            .any(|arg| arg == "--re" || arg.starts_with("-= ")));
        assert!(!cargo_mutants_args(&parse(&["--all"]).expect("ok"), None)
            .iter()
            .any(|arg| arg == "--in-diff"));
    }

    // The output of `cargoMutantsArgs` of scripts/mutants.mjs, recorded before it was removed.
    #[test]
    fn the_arguments_are_those_of_the_javascript_runner_in_the_same_order() {
        let options = parse(&[
            "--crate", "client", "--crate", "core", "--file", "a/**", "--re", "x", "--shard",
            "1/4", "--jobs", "2", "--list",
        ])
        .expect("ok");
        assert_eq!(
            cargo_mutants_args(&options, Some("/work/out/run-input/diff.patch")).join(" "),
            "mutants --dir /work/src --config /work/src/.config/mutants.toml --output /work/out/run --jobs 2 --package media_tagger_client --package media_tagger_core --file a/** --re=x --shard 1/4 --in-diff /work/out/run-input/diff.patch --list"
        );
        assert_eq!(
            cargo_mutants_args(&parse(&["--all"]).expect("ok"), None).join(" "),
            "mutants --dir /work/src --config /work/src/.config/mutants.toml --output /work/out/run --jobs 4 --package media_tagger_core --package media_tagger_client"
        );
    }

    #[test]
    fn the_config_cargo_mutants_is_given_exists_in_the_workspace() {
        assert!(std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../.config/mutants.toml"
        ))
        .is_file());
    }
}
