//! The scratch root of a session and the profile inside it (port of `assertScratchPath›,
//! `assertOwnedScratch›, `removeOwnedScratch›, `profileDirectory› and `resetScenarioState›).
//! The controller removes only a directory that carries its own mark: in the temporary
//! directory, with its prefix, no symbolic link, and an `owner› file that names the session.

use std::{
    fs,
    path::{Path, PathBuf},
};

use super::args::validate_session_id;
use crate::fsx;

/// The name every scratch root of a session begins with.
pub const SCRATCH_PREFIX: &str = "media-tagger-gpui-control-";
/// The one profile identifier of a session.
pub const EXPECTED_IDENTIFIER: &str = super::identity::EXPECTED_IDENTIFIER;

/// `scratch› when it is the path of a controller's scratch root: absolute, named with the
/// prefix. Looks at the text only.
pub fn assert_scratch_path(scratch: Option<&str>) -> Result<&str, String> {
    let Some(scratch) = scratch.filter(|scratch| scratch.starts_with('/')) else {
        return Err("Refusing: the session scratch path is not absolute.".to_owned());
    };
    if !Path::new(scratch)
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(SCRATCH_PREFIX))
    {
        return Err("Refusing: the session scratch path is not a GPUI controller root.".to_owned());
    }
    Ok(scratch)
}

/// The real path of the temporary directory (`realpath(os.tmpdir())›): the parent of every
/// scratch root.
pub fn real_tmpdir() -> Result<PathBuf, String> {
    let tmpdir = fsx::os_tmpdir();
    fs::canonicalize(&tmpdir).map_err(|error| fsx::node_message(&error, "realpath", &tmpdir))
}

/// The scratch root `root› when it is the owned scratch root of session `id› in `tmpdir› (the
/// real path of the temporary directory).
pub fn assert_owned_scratch(tmpdir: &Path, root: &Path, id: &str) -> Result<PathBuf, String> {
    let refuse = || {
        format!(
            "Refusing unsafe temporary directory cleanup: {}",
            root.display()
        )
    };
    let resolved = fsx::resolve(&std::env::current_dir().unwrap_or_default(), root);
    if resolved.parent() != Some(tmpdir)
        || !resolved
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(SCRATCH_PREFIX))
    {
        return Err(refuse());
    }
    let metadata = fs::symlink_metadata(&resolved)
        .map_err(|error| fsx::node_message(&error, "lstat", &resolved))?;
    if metadata.file_type().is_symlink() {
        return Err(refuse());
    }
    let owner_file = resolved.join("owner");
    let owner =
        fs::read(&owner_file).map_err(|error| fsx::node_message(&error, "open", &owner_file))?;
    let id = validate_session_id(Some(id))?;
    if owner != id.as_bytes() {
        return Err(refuse());
    }
    Ok(resolved)
}

/// Removes the owned scratch root of session `id›, and nothing else.
pub fn remove_owned_scratch(tmpdir: &Path, root: &Path, id: &str) -> Result<(), String> {
    let resolved = assert_owned_scratch(tmpdir, root, id)?;
    fs::remove_dir_all(&resolved).map_err(|error| fsx::node_message(&error, "rm", &resolved))
}

/// The profile directory of the GPUI E2E identifier inside the session scratch, the only app
/// data the controller ever removes.
pub fn profile_directory(scratch: &Path, identifier: &str) -> Result<PathBuf, String> {
    assert_scratch_path(scratch.to_str())?;
    let data_home = fsx::normalize(scratch).join("data");
    let directory = fsx::resolve(&data_home, Path::new(identifier));
    if identifier != EXPECTED_IDENTIFIER
        || directory.parent() != Some(data_home.as_path())
        || directory
            .file_name()
            .is_none_or(|name| name != EXPECTED_IDENTIFIER)
    {
        return Err(format!(
            "Refusing unsafe GPUI app data cleanup: {}",
            directory.display()
        ));
    }
    Ok(directory)
}

/// A scenario starts on a fresh profile and a fresh media directory. Both live in the owned
/// scratch root and nothing else is touched. Returns the profile and the media directory.
pub fn reset_scenario_state(
    tmpdir: &Path,
    scratch: &Path,
    id: &str,
    identifier: &str,
) -> Result<(PathBuf, PathBuf), String> {
    let root = assert_owned_scratch(tmpdir, scratch, id)?;
    let profile = profile_directory(&root, identifier)?;
    let media = root.join("media");
    remove_all(&profile)?;
    remove_all(&media)?;
    fs::create_dir(&media).map_err(|error| fsx::node_message(&error, "mkdir", &media))?;
    Ok((profile, media))
}

/// `rm -rf›: a missing path is not an error.
fn remove_all(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(fsx::node_message(&error, "rm", path)),
    }
}

#[cfg(test)]
mod tests;
