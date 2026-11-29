//! The answers of file and folder dialogs that a `dialog` request queues (ADR 0063).
//!
//! The pickers of the settings page open the desktop portal's dialog, which no input
//! on the session's private display can reach. A `dialog` request queues what the
//! next picker answers instead ([`queue`]); `Runtime::open_folder_picker` and
//! `Runtime::open_path_dialog` take it through [`super::hooks::dialog_answer`]
//! before they ask the platform.
//!
//! An answer's paths must lie inside the directory that
//! [`media_tagger_client::probe::DIALOG_ROOT_VARIABLE`] names: the scratch root of
//! the driver's session. Without that variable every answer is refused. A path is
//! taken whole or the answer is refused: absolute, without `.` or `..`, and inside
//! the root once the part of it that exists is resolved (so a link cannot lead out).

use std::{
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};

use media_tagger_client::probe::{DialogAnswer, DIALOG_ROOT_VARIABLE, MAX_DIALOG_ANSWERS};

use super::state;

/// The resolved root of the answers' paths, read once from the environment.
pub fn root() -> Option<&'static Path> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| {
        std::env::var_os(DIALOG_ROOT_VARIABLE)
            .map(PathBuf::from)
            .filter(|root| root.is_absolute())
            .and_then(|root| root.canonicalize().ok())
    })
    .as_deref()
}

/// `path` resolved, if it lies strictly inside `root` (itself resolved).
pub fn resolve_inside(root: &Path, path: &str) -> Result<PathBuf, &'static str> {
    // Checked on the text: `Path::components` drops a `.` inside a path.
    if path.split('/').any(|part| part == "." || part == "..") {
        return Err("a dialog path is absolute, without . or ..");
    }
    let path = Path::new(path);
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err("a dialog path is absolute, without . or ..");
    }
    // The deepest part that exists is resolved; the rest is appended as it is.
    let mut existing = path.to_path_buf();
    let mut rest = Vec::new();
    let resolved = loop {
        match existing.canonicalize() {
            Ok(resolved) => break resolved,
            Err(_) => {
                let Some(name) = existing.file_name().map(ToOwned::to_owned) else {
                    return Err("a dialog path must lie inside the session scratch");
                };
                rest.push(name);
                existing.pop();
            }
        }
    };
    let full = rest
        .iter()
        .rev()
        .fold(resolved, |full, name| full.join(name));
    if full.starts_with(root) && full != root {
        Ok(full)
    } else {
        Err("a dialog path must lie inside the session scratch")
    }
}

/// Checks `answer` against `root` and queues it with its paths resolved. Answers how
/// many answers wait now.
pub fn queue(root: Option<&Path>, answer: DialogAnswer) -> Result<usize, &'static str> {
    let Some(root) = root else {
        return Err("dialog answers need the session scratch root (MEDIATAGGER_E2E_DIALOG_ROOT)");
    };
    let answer = match answer {
        DialogAnswer::Cancel => DialogAnswer::Cancel,
        DialogAnswer::Paths(paths) => DialogAnswer::Paths(
            paths
                .iter()
                .map(|path| {
                    resolve_inside(root, path).map(|path| path.to_string_lossy().into_owned())
                })
                .collect::<Result<_, _>>()?,
        ),
    };
    if state::dialog_answers() >= MAX_DIALOG_ANSWERS {
        return Err("too many dialog answers wait for their dialogs");
    }
    state::push_dialog_answer(answer);
    Ok(state::dialog_answers())
}

#[cfg(test)]
mod tests {
    use media_tagger_client::probe::{DialogAnswer, MAX_DIALOG_ANSWERS};

    use super::{queue, resolve_inside};
    use crate::control::state;

    #[test]
    fn a_path_inside_the_root_is_resolved_and_one_outside_refused() {
        let scratch = tempfile::tempdir().expect("a scratch root");
        let root = scratch.path().canonicalize().expect("resolved");
        std::fs::create_dir(root.join("media")).expect("media");
        let inside = |path: &str| resolve_inside(&root, path);

        let csv = format!("{}/media/new/tags.csv", root.display());
        assert_eq!(
            inside(&csv),
            Ok(root.join("media/new/tags.csv")),
            "not there yet"
        );
        assert_eq!(
            inside(&format!("{}/media", root.display())),
            Ok(root.join("media"))
        );
        for refused in [
            root.display().to_string(),
            format!("{}/media/../../etc", root.display()),
            format!("{}/./media", root.display()),
            "/etc/passwd".to_owned(),
            "media/a.csv".to_owned(),
        ] {
            assert!(inside(&refused).is_err(), "{refused}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_inside_the_root_that_leads_out_is_refused() {
        let scratch = tempfile::tempdir().expect("a scratch root");
        let outside = tempfile::tempdir().expect("another directory");
        let root = scratch.path().canonicalize().expect("resolved");
        std::os::unix::fs::symlink(outside.path(), root.join("out")).expect("a link");

        assert!(resolve_inside(&root, &format!("{}/out/x.zip", root.display())).is_err());
    }

    #[test]
    fn answers_are_queued_in_order_up_to_the_limit_and_need_a_root() {
        state::reset();
        let scratch = tempfile::tempdir().expect("a scratch root");
        let root = scratch.path().canonicalize().expect("resolved");

        assert!(
            queue(None, DialogAnswer::Cancel).is_err(),
            "no root, no answer"
        );
        let path = format!("{}/a.csv", root.display());
        assert_eq!(
            queue(Some(&root), DialogAnswer::Paths(vec![path.clone()])),
            Ok(1)
        );
        assert!(
            queue(
                Some(&root),
                DialogAnswer::Paths(vec![path.clone(), "/etc".into()])
            )
            .is_err(),
            "an answer is taken whole"
        );
        for queued in 2..=MAX_DIALOG_ANSWERS {
            assert_eq!(queue(Some(&root), DialogAnswer::Cancel), Ok(queued));
        }
        assert!(queue(Some(&root), DialogAnswer::Cancel).is_err());

        assert_eq!(
            state::take_dialog_answer(),
            Some(DialogAnswer::Paths(vec![path]))
        );
        assert_eq!(state::take_dialog_answer(), Some(DialogAnswer::Cancel));
        assert_eq!(state::dialog_answers(), MAX_DIALOG_ANSWERS - 2);
    }
}
