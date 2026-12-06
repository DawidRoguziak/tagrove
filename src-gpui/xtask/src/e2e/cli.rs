//! The command line of `cargo xtask test:e2e:gpui` (port of `parseE2eArguments` of
//! `e2e/gpui/gpui-e2e-support.js`): `--list`, one `--tier`, or `--spec` names.

use super::select::Tier;
use crate::fsx::json_string;

pub const USAGE: &str =
    "Usage: cargo xtask test:e2e:gpui [--tier core|video|scale|all | --spec <name> ...] [--list]";

/// What `--tier` chose: one tier or all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierChoice {
    One(Tier),
    All,
}

impl TierChoice {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "all" => Some(Self::All),
            _ => Tier::parse(text).map(Self::One),
        }
    }
}

/// The options of a run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub list: bool,
    pub tier: Option<TierChoice>,
    /// In the order given, each once.
    pub specs: Vec<String>,
}

/// The options, or the error that names the arguments and the usage.
pub fn parse_arguments(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let unknown = || {
        let quoted: Vec<String> = args.iter().map(|arg| json_string(arg)).collect();
        format!("Unknown arguments [{}]. {USAGE}", quoted.join(","))
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        if argument == "--list" && !options.list {
            options.list = true;
        } else if argument == "--tier" && options.tier.is_none() {
            index += 1;
            let value = args.get(index).and_then(|value| TierChoice::parse(value));
            options.tier = Some(value.ok_or_else(unknown)?);
        } else if argument == "--spec" {
            index += 1;
            let value = match args.get(index) {
                Some(value) if !value.starts_with("--") => value,
                _ => return Err(unknown()),
            };
            validate_spec_name(value)?;
            if !options.specs.contains(value) {
                options.specs.push(value.clone());
            }
        } else {
            return Err(unknown());
        }
        index += 1;
    }
    if options.tier.is_some() && !options.specs.is_empty() {
        return Err(format!("--tier and --spec do not go together. {USAGE}"));
    }
    Ok(options)
}

/// A spec name: lower-case words of ASCII letters and digits joined by single hyphens, at most
/// 64 characters.
pub fn validate_spec_name(name: &str) -> Result<&str, String> {
    let words_ok = name.split('-').all(|word| {
        !word.is_empty()
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    });
    if name.encode_utf16().count() > 64 || !words_ok {
        return Err(format!(
            "Invalid spec name {}: lower-case words joined by hyphens.",
            json_string(name)
        ));
    }
    Ok(name)
}
