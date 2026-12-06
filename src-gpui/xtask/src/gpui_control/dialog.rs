//! `dialog cancel› and `dialog <path>…›: what the next file or folder dialog of the application
//! answers instead of opening (ADR 0063), and the answer made absolute inside the session's
//! scratch root (port of `parseDialog› and `dialogAnswer›).

use std::path::Path;

use super::{invalid, scratch::assert_scratch_path};
use crate::fsx;

/// The most paths one dialog answer carries (MAX_DIALOG_PATHS of the application).
pub const DIALOG_PATHS_MAX: usize = 8;

/// An answer of a dialog: cancelled, or the paths it picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    Cancel,
    Paths(Vec<String>),
}

/// `dialog cancel› or `dialog <path> [path…]›. A path is relative to the session's scratch
/// root, without `.› or `..› segments; the application checks the resolved path again.
pub fn parse_dialog(args: &[String]) -> Result<Dialog, String> {
    if args.is_empty() || args.len() > DIALOG_PATHS_MAX {
        return Err(invalid(&format!(
            "dialog takes cancel, or 1 to {DIALOG_PATHS_MAX} paths"
        )));
    }
    if args[0] == "cancel" {
        if args.len() != 1 {
            return Err(invalid("dialog cancel takes nothing else"));
        }
        return Ok(Dialog::Cancel);
    }
    for arg in args {
        if arg.is_empty()
            || arg.contains('\0')
            || arg.starts_with('/')
            || arg
                .split(['\\', '/'])
                .any(|part| part == "." || part == "..")
        {
            return Err(invalid(
                "a dialog path is relative to the session scratch, without . or ..",
            ));
        }
    }
    Ok(Dialog::Paths(args.to_vec()))
}

/// The answer of [`parse_dialog›] with its paths made absolute inside the session's scratch
/// root.
pub fn dialog_answer(scratch: &str, parsed: &Dialog) -> Result<Dialog, String> {
    let root = assert_scratch_path(Some(scratch))?;
    let Dialog::Paths(relative) = parsed else {
        return Ok(Dialog::Cancel);
    };
    let mut paths = Vec::new();
    for relative in relative {
        let absolute = fsx::resolve(Path::new(root), Path::new(relative));
        let absolute = absolute.to_string_lossy().into_owned();
        if !absolute.starts_with(&format!("{root}/")) {
            return Err("Refusing: a dialog path is outside the session scratch.".to_owned());
        }
        paths.push(absolute);
    }
    Ok(Dialog::Paths(paths))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpui_control::scratch::SCRATCH_PREFIX;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    // gpui-control-support.test.js: "a dialog command answers with cancel or paths inside the
    // session scratch only".
    #[test]
    fn a_dialog_command_answers_with_cancel_or_paths_inside_the_session_scratch_only() {
        let scratch = format!("/tmp/{SCRATCH_PREFIX}abc");
        assert_eq!(parse_dialog(&strings(&["cancel"])), Ok(Dialog::Cancel));
        assert_eq!(
            parse_dialog(&strings(&["media/a.csv", "media/b"])),
            Ok(Dialog::Paths(strings(&["media/a.csv", "media/b"])))
        );
        let parsed = parse_dialog(&strings(&["media/backup.zip"])).expect("a path");
        assert_eq!(
            dialog_answer(&scratch, &parsed),
            Ok(Dialog::Paths(vec![format!("{scratch}/media/backup.zip")]))
        );
        assert_eq!(dialog_answer(&scratch, &Dialog::Cancel), Ok(Dialog::Cancel));
        let nine = vec!["media/a".to_owned(); 9];
        for args in [
            strings(&[]),
            strings(&["cancel", "media/a"]),
            strings(&["/etc/passwd"]),
            strings(&["../outside"]),
            strings(&["media/../../outside"]),
            strings(&["./media"]),
            strings(&[""]),
            strings(&["media\\..\\x"]),
            strings(&["a\0b"]),
            nine,
        ] {
            let error = parse_dialog(&args).expect_err(&format!("{args:?}"));
            assert!(error.starts_with("Invalid control command"), "{error}");
        }
        let error = dialog_answer("/srv/someone", &Dialog::Paths(strings(&["a"])))
            .expect_err("not a scratch root");
        assert!(
            error.starts_with("Refusing: the session scratch path"),
            "{error}"
        );
        let error = crate::gpui_control::args::validate_command("dialog", &strings(&["/etc"]))
            .expect_err("absolute");
        assert!(error.contains("Invalid"), "{error}");
        assert!(
            crate::gpui_control::args::validate_command("dialog", &strings(&["media/a.csv"]))
                .is_ok()
        );
    }
}
