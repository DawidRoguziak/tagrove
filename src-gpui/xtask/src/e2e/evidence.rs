//! What the window showed and what the application logged when a step failed (port of
//! `evidence` of `e2e/gpui/gpui-e2e.js`): `<stem>.png` (a copy of the session's screenshot),
//! `<stem>.log` (the end of the process log the daemon returns) and `<stem>.json` (the spec,
//! the step, the error, what could not be taken and the snapshot) in the session's evidence
//! folder.

use std::{fs, path::Path};

use serde_json::{Map, Value};

use super::{context::Control, runner::evidence_stem};
use crate::fsx;

/// Takes the evidence of the failed step `index` of `spec` and returns where it is, relative
/// to `root`: `artifacts/gpui-control/<session>/failed-…-NN-slug.{png,log,json}`.
pub fn take_evidence(
    control: &mut dyn Control,
    root: &Path,
    directory: &Path,
    spec: &str,
    index: i64,
    step: &str,
    error: &str,
) -> Result<String, String> {
    let stem = directory.join(evidence_stem(index, step, Some(spec))?);
    let with = |extension: &str| {
        let mut name = stem.clone().into_os_string();
        name.push(extension);
        std::path::PathBuf::from(name)
    };
    let mut notes = Map::new();
    notes.insert("spec".to_owned(), Value::from(spec));
    notes.insert("step".to_owned(), Value::from(step));
    notes.insert("error".to_owned(), Value::from(error));
    match control.command("screenshot", &[]) {
        Ok(shot) => {
            if let Some(file) = shot
                .get("file")
                .and_then(Value::as_str)
                .filter(|file| !file.is_empty())
            {
                let target = with(".png");
                fs::copy(file, &target).map_err(|failure| {
                    fsx::node_message_two(&failure, "copyfile", Path::new(file), &target)
                })?;
            }
        }
        Err(failure) => {
            notes.insert("screenshotError".to_owned(), Value::from(failure));
        }
    }
    match control.command("logs", &[]) {
        Ok(logs) => {
            if let Some(process) = logs.get("process") {
                let text = match process {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                let target = with(".log");
                fs::write(&target, text)
                    .map_err(|failure| fsx::node_message(&failure, "open", &target))?;
            }
        }
        Err(failure) => {
            notes.insert("logsError".to_owned(), Value::from(failure));
        }
    }
    let snapshot = control
        .command("probe", &[])
        .ok()
        .and_then(|value| value.get("snapshot").cloned())
        .unwrap_or(Value::Null);
    notes.insert("snapshot".to_owned(), snapshot);
    let target = with(".json");
    let text = serde_json::to_string_pretty(&Value::Object(notes))
        .map_err(|failure| failure.to_string())?;
    fs::write(&target, format!("{text}\n"))
        .map_err(|failure| fsx::node_message(&failure, "open", &target))?;
    Ok(format!("{}.{{png,log,json}}", fsx::relative(root, &stem)))
}
