//! The disk and the database of a `gpui:control` session, for the specs of `test:e2e:gpui`
//! (port of `e2e/gpui/session-files.js`; ADR 0063 "Disk and DB from Node"). Every path is
//! checked against the session manifest (`session.json`): it must lie in the session's own
//! scratch root (a marked directory of the temporary directory), never through a symbolic link
//! out of it, so a copy, corruption or time change can only reach disposable media. The
//! database is opened read-only, and only while the application is not running.
//!
//! Every refusal begins `Refusing a session file: `.

use std::{
    fs, io,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
};

use rusqlite::{types::ValueRef, Connection, OpenFlags};
use serde_json::{Map, Value};

use crate::{fixtures, fsx, seed};

pub const DATABASE_FILE: &str = "media.db";
/// The name every scratch root of a session begins with.
pub const SCRATCH_PREFIX: &str = "media-tagger-gpui-control-";
/// The one profile identifier of a session (`EXPECTED_IDENTIFIER` of the driver).
pub const EXPECTED_IDENTIFIER: &str = "com.example.mediatagger.gpui.e2e";
/// Files of the scratch root itself that hold the session together.
const PROTECTED: [&str; 3] = ["owner", "control.sock", "Xauthority"];

fn refuse(detail: impl std::fmt::Display) -> String {
    format!("Refusing a session file: {detail}")
}

/// The scratch root, media directory and profile of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub scratch: PathBuf,
    pub media: PathBuf,
    pub app_data: PathBuf,
}

/// The manifest (`session.json`) of a session's evidence folder.
pub fn read_manifest(evidence: &Path) -> Result<Value, String> {
    let file = evidence.join("session.json");
    let text =
        fs::read_to_string(&file).map_err(|error| fsx::node_message(&error, "open", &file))?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

/// The profile directory of the GPUI E2E identifier inside the session scratch, the only app
/// data the controller ever removes.
pub fn profile_directory(scratch: &Path, identifier: &str) -> Result<PathBuf, String> {
    if !scratch.is_absolute() {
        return Err("Refusing: the session scratch path is not absolute.".to_owned());
    }
    if !scratch
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(SCRATCH_PREFIX))
    {
        return Err("Refusing: the session scratch path is not a GPUI controller root.".to_owned());
    }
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

/// The scratch root, media directory and profile of a manifest, after the checks that make it
/// this session's own: in the temporary directory `tmpdir` (Node's `os.tmpdir()` when
/// `None`), the controller's prefix, no symbolic link, and the owner file naming the session.
pub fn session_roots(manifest: &Value, tmpdir: Option<&Path>) -> Result<Roots, String> {
    if manifest.get("status").and_then(Value::as_str) == Some("stopped") {
        return Err(refuse(
            "the session was stopped and its scratch root removed.",
        ));
    }
    let Some(scratch) = manifest
        .get("scratch")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .filter(|scratch| scratch.is_absolute())
    else {
        return Err(refuse("the manifest names no absolute scratch root."));
    };
    let tmpdir = tmpdir.map_or_else(fsx::os_tmpdir, Path::to_path_buf);
    let real_tmpdir = fs::canonicalize(&tmpdir)
        .map_err(|error| fsx::node_message(&error, "realpath", &tmpdir))?;
    let prefixed = scratch
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(SCRATCH_PREFIX));
    if scratch.parent() != Some(real_tmpdir.as_path()) || !prefixed {
        return Err(refuse(format!(
            "{} is not a gpui:control scratch root.",
            scratch.display()
        )));
    }
    let no_owner = |error: &io::Error| {
        refuse(format!(
            "{} has no owner mark ({}).",
            scratch.display(),
            fsx::errno_name(error).map_or_else(|| error.to_string(), str::to_owned)
        ))
    };
    let metadata = fs::symlink_metadata(&scratch).map_err(|error| no_owner(&error))?;
    if metadata.file_type().is_symlink() {
        return Err(refuse(format!("{} is a symbolic link.", scratch.display())));
    }
    let owner = fs::read(scratch.join("owner")).map_err(|error| no_owner(&error))?;
    if manifest
        .get("id")
        .and_then(Value::as_str)
        .map(str::as_bytes)
        != Some(owner.as_slice())
    {
        return Err(refuse(format!(
            "{} belongs to another session.",
            scratch.display()
        )));
    }
    let media = scratch.join("media");
    let app_data = profile_directory(&scratch, EXPECTED_IDENTIFIER)?;
    let same = |key: &str, expected: &Path| match manifest.get(key) {
        None => true,
        Some(value) => value.as_str().map(Path::new) == Some(expected),
    };
    if !same("media", &media) {
        return Err(refuse(
            "the manifest's media directory is not the one of its scratch root.",
        ));
    }
    if !same("appData", &app_data) {
        return Err(refuse(
            "the manifest's profile is not the one of its scratch root.",
        ));
    }
    Ok(Roots {
        scratch,
        media,
        app_data,
    })
}

/// The real location of `target`: its nearest existing ancestor resolved, the rest appended.
fn real_location(target: &Path) -> Result<PathBuf, String> {
    let mut existing = target.to_path_buf();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    loop {
        match fs::canonicalize(&existing) {
            Ok(real) => {
                let mut joined = real;
                for part in rest.iter().rev() {
                    joined.push(part);
                }
                return Ok(fsx::normalize(&joined));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let (Some(name), Some(parent)) = (existing.file_name(), existing.parent()) else {
                    return Err(fsx::node_message(&error, "realpath", &existing));
                };
                rest.push(name.to_owned());
                existing = parent.to_path_buf();
            }
            Err(error) => return Err(fsx::node_message(&error, "realpath", &existing)),
        }
    }
}

/// The absolute path of `relative`, resolved against the session's media directory. It is
/// refused unless it lies inside the session scratch, also after symbolic links, and is not the
/// scratch root or one of its control files. `../stash/a.mp4` (a copy beside the media) is fine.
pub fn media_path(
    manifest: &Value,
    relative: &str,
    tmpdir: Option<&Path>,
) -> Result<PathBuf, String> {
    if relative.is_empty() || relative.contains('\0') {
        return Err(refuse("a media path is a non-empty relative string."));
    }
    if relative.starts_with('/') {
        return Err(refuse(format!(
            "{relative} is absolute; give it relative to the media directory."
        )));
    }
    let Roots { scratch, media, .. } = session_roots(manifest, tmpdir)?;
    let target = fsx::resolve(&media, Path::new(relative));
    if !fsx::is_inside(&scratch, &target) || !fsx::is_inside(&scratch, &real_location(&target)?) {
        return Err(refuse(format!(
            "{relative} lies outside the session scratch."
        )));
    }
    if target.parent() == Some(scratch.as_path())
        && target
            .file_name()
            .is_some_and(|name| PROTECTED.contains(&name.to_string_lossy().as_ref()))
    {
        return Err(refuse(format!(
            "{relative} is a control file of the session."
        )));
    }
    Ok(target)
}

fn regular_file(file: &Path) -> Result<fs::Metadata, String> {
    let metadata =
        fs::symlink_metadata(file).map_err(|error| fsx::node_message(&error, "lstat", file))?;
    if !metadata.file_type().is_file() {
        return Err(refuse(format!("{} is not a regular file.", file.display())));
    }
    Ok(metadata)
}

/// Copies a file of the session to another place in it; refuses to replace one unless
/// `overwrite`.
pub fn copy_media(
    manifest: &Value,
    from: &str,
    to: &str,
    overwrite: bool,
    tmpdir: Option<&Path>,
) -> Result<PathBuf, String> {
    let source = media_path(manifest, from, tmpdir)?;
    let target = media_path(manifest, to, tmpdir)?;
    regular_file(&source)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|error| fsx::node_message(&error, "mkdir", parent))?;
    }
    if overwrite {
        fs::copy(&source, &target)
            .map_err(|error| fsx::node_message_two(&error, "copyfile", &source, &target))?;
    } else {
        fixtures::copy_new(&source, &target)?;
    }
    Ok(target)
}

/// How `corrupt_media` damages a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Corruption {
    pub offset: u64,
    pub length: u64,
    pub fill: u8,
    /// Cut the file to this many bytes instead.
    pub truncate: Option<u64>,
}

impl Default for Corruption {
    /// The first 64 bytes overwritten with zeros.
    fn default() -> Self {
        Self {
            offset: 0,
            length: 64,
            fill: 0,
            truncate: None,
        }
    }
}

/// Overwrites `length` bytes from `offset` (default: the first 64) with `fill`, so a decoder or
/// ffprobe can no longer read the file; with `truncate` the file is cut to that many bytes.
pub fn corrupt_media(
    manifest: &Value,
    relative: &str,
    corruption: Corruption,
    tmpdir: Option<&Path>,
) -> Result<PathBuf, String> {
    let file = media_path(manifest, relative, tmpdir)?;
    let size = regular_file(&file)?.len();
    let io = |error: io::Error| fsx::node_message(&error, "open", &file);
    if let Some(truncate) = corruption.truncate {
        if truncate >= size {
            return Err(refuse(format!(
                "truncate must be a whole number below the size {size}."
            )));
        }
        fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .and_then(|handle| handle.set_len(truncate))
            .map_err(io)?;
        return Ok(file);
    }
    if corruption.length < 1 {
        return Err(refuse(
            "offset and length are whole numbers, length at least 1.",
        ));
    }
    let count = i128::from(corruption.length).min(i128::from(size) - i128::from(corruption.offset));
    if count < 1 {
        return Err(refuse(format!(
            "offset {} is past the end of {relative}.",
            corruption.offset
        )));
    }
    let handle = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&file)
        .map_err(io)?;
    handle
        .write_all_at(&vec![corruption.fill; count as usize], corruption.offset)
        .map_err(io)?;
    Ok(file)
}

/// Sets the modification (and access) time of a file of the session, in seconds since the epoch.
pub fn touch_media(
    manifest: &Value,
    relative: &str,
    seconds: f64,
    tmpdir: Option<&Path>,
) -> Result<PathBuf, String> {
    if !seconds.is_finite() {
        return Err(refuse("the time is a number of seconds."));
    }
    let file = media_path(manifest, relative, tmpdir)?;
    regular_file(&file)?;
    fsx::set_times_at(&file, seconds).map_err(|error| fsx::node_message(&error, "utime", &file))?;
    Ok(file)
}

/// Writes the generated seed `large:<n>` into the session's media directory, for the specs of
/// the scale tier, which index it from the settings page of the running application. Only that
/// generator: a scenario's own seed comes with `scenario <id>`. The media directory must be this
/// session's and empty (a scenario with the `empty` seed). Returns the count.
pub fn seed_session_media(
    repo: &Path,
    manifest: &Value,
    seed_name: &str,
    tmpdir: Option<&Path>,
) -> Result<usize, String> {
    let Some(count) = seed::large::large_seed_count(seed_name)? else {
        return Err(refuse(format!(
            "only a large:<n> seed is written into a running session, not {}.",
            fsx::json_string(seed_name)
        )));
    };
    let Roots { media, .. } = session_roots(manifest, tmpdir)?;
    let metadata =
        fs::symlink_metadata(&media).map_err(|error| fsx::node_message(&error, "lstat", &media))?;
    if !metadata.is_dir() {
        return Err(refuse(format!("{} is not a directory.", media.display())));
    }
    seed::seed_media(repo, &media, seed_name, None)?;
    Ok(count)
}

/// The thumbnail files of the session's profile (`<profile>/thumbs`), read-only: how many
/// finished JPEGs there are (a `.tmp.jpg` is one being written), for the scale tier's cache
/// measurements. 0 while the folder does not exist.
pub fn thumbnail_file_count(manifest: &Value, tmpdir: Option<&Path>) -> Result<usize, String> {
    let Roots { app_data, .. } = session_roots(manifest, tmpdir)?;
    let thumbs = app_data.join("thumbs");
    match fsx::read_names(&thumbs) {
        Ok(names) => Ok(names
            .iter()
            .filter(|name| name.ends_with(".jpg") && !name.ends_with(".tmp.jpg"))
            .count()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(fsx::node_message(&error, "scandir", &thumbs)),
    }
}

/// Whether a process exists (a process of another user counts as alive).
pub fn process_alive(pid: i64) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists and may be signalled.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The session's `media.db`, opened read-only. Refused while the application of the manifest
/// may be running: a test reads what the application left behind, never beside it. (Not
/// `immutable`: the database is in WAL mode.)
pub fn read_db(
    manifest: &Value,
    is_alive: &dyn Fn(i64) -> bool,
    tmpdir: Option<&Path>,
) -> Result<Connection, String> {
    let Roots { app_data, .. } = session_roots(manifest, tmpdir)?;
    let pid = manifest
        .get("appPid")
        .and_then(Value::as_f64)
        .filter(|pid| pid.fract() == 0.0);
    if let Some(pid) = pid {
        if is_alive(pid as i64) {
            return Err(refuse(format!(
                "the application (pid {}) is running; read the database only once it has stopped.",
                pid as i64
            )));
        }
    }
    let file = app_data.join(DATABASE_FILE);
    regular_file(&file)?;
    Connection::open_with_flags(
        &file,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| error.to_string())
}

fn parameter(value: &Value) -> Result<rusqlite::types::Value, String> {
    use rusqlite::types::Value as Sql;
    Ok(match value {
        Value::Null => Sql::Null,
        Value::Bool(flag) => Sql::Integer(i64::from(*flag)),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => Sql::Integer(integer),
            None => Sql::Real(number.as_f64().unwrap_or(f64::NAN)),
        },
        Value::String(text) => Sql::Text(text.clone()),
        other => return Err(format!("not an SQL parameter: {other}")),
    })
}

/// One row as an object: `NULL` is `null`, an integer a number, a real a number, text a string,
/// a blob an array of bytes.
fn row_object(row: &rusqlite::Row<'_>, names: &[String]) -> rusqlite::Result<Map<String, Value>> {
    let mut object = Map::new();
    for (index, name) in names.iter().enumerate() {
        let value = match row.get_ref(index)? {
            ValueRef::Null => Value::Null,
            ValueRef::Integer(integer) => Value::from(integer),
            ValueRef::Real(real) => Value::from(real),
            ValueRef::Text(text) => Value::from(String::from_utf8_lossy(text).into_owned()),
            ValueRef::Blob(bytes) => Value::from(bytes.to_vec()),
        };
        object.insert(name.clone(), value);
    }
    Ok(object)
}

/// The rows of `sql` on the read-only database of the session, as objects.
pub fn query_db(
    manifest: &Value,
    sql: &str,
    parameters: &[Value],
    is_alive: &dyn Fn(i64) -> bool,
    tmpdir: Option<&Path>,
) -> Result<Vec<Map<String, Value>>, String> {
    let connection = read_db(manifest, is_alive, tmpdir)?;
    let mut statement = connection.prepare(sql).map_err(|error| error.to_string())?;
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let bound: Vec<rusqlite::types::Value> =
        parameters.iter().map(parameter).collect::<Result<_, _>>()?;
    let rows = statement
        .query_map(rusqlite::params_from_iter(bound), |row| {
            row_object(row, &names)
        })
        .map_err(|error| error.to_string())?;
    rows.collect::<Result<_, _>>()
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests;
