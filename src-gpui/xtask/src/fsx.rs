//! File-system helpers the ports of the Node tools share: the error names Node prints, path
//! arithmetic that is lexical like Node's `path` module (the guards of the session
//! files depend on it), file times that may lie before the Unix epoch, and the temporary
//! directory the way Node finds it.

use std::{
    cmp::Ordering,
    fs::{File, FileTimes},
    io,
    path::{Component, Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// The errno name Node puts in front of a message (`ENOENT`), for the errors the tools can meet.
pub fn errno_name(error: &io::Error) -> Option<&'static str> {
    let (name, _) = errno_entry(error.raw_os_error()?)?;
    Some(name)
}

fn errno_entry(code: i32) -> Option<(&'static str, &'static str)> {
    Some(match code {
        libc::EPERM => ("EPERM", "operation not permitted"),
        libc::ENOENT => ("ENOENT", "no such file or directory"),
        libc::ESRCH => ("ESRCH", "no such process"),
        libc::EBADF => ("EBADF", "bad file descriptor"),
        libc::EACCES => ("EACCES", "permission denied"),
        libc::EEXIST => ("EEXIST", "file already exists"),
        libc::ENOTDIR => ("ENOTDIR", "not a directory"),
        libc::EISDIR => ("EISDIR", "illegal operation on a directory"),
        libc::EINVAL => ("EINVAL", "invalid argument"),
        libc::ENOSPC => ("ENOSPC", "no space left on device"),
        libc::ENOTEMPTY => ("ENOTEMPTY", "directory not empty"),
        libc::ELOOP => ("ELOOP", "too many symbolic links encountered"),
        libc::ECONNREFUSED => ("ECONNREFUSED", "connection refused"),
        _ => return None,
    })
}

/// An I/O error worded as Node words it: `ENOENT: no such file or directory, open '<path>'`.
/// An error without a known errno keeps Rust's own text.
pub fn node_message(error: &io::Error, syscall: &str, path: &Path) -> String {
    match error.raw_os_error().and_then(errno_entry) {
        Some((name, text)) => format!("{name}: {text}, {syscall} '{}'", path.display()),
        None => format!("{error}, {syscall} '{}'", path.display()),
    }
}

/// Like [`node_message`] for a call that names two paths (`copyfile 'a' -> 'b'`).
pub fn node_message_two(error: &io::Error, syscall: &str, from: &Path, to: &Path) -> String {
    match error.raw_os_error().and_then(errno_entry) {
        Some((name, text)) => format!(
            "{name}: {text}, {syscall} '{}' -> '{}'",
            from.display(),
            to.display()
        ),
        None => format!(
            "{error}, {syscall} '{}' -> '{}'",
            from.display(),
            to.display()
        ),
    }
}

/// The time `seconds` from the Unix epoch, before it when negative.
pub fn system_time(seconds: f64) -> SystemTime {
    if seconds >= 0.0 {
        UNIX_EPOCH + Duration::from_secs_f64(seconds)
    } else {
        UNIX_EPOCH - Duration::from_secs_f64(-seconds)
    }
}

/// Sets the access and the modification time of `file` to `seconds` since the epoch. A time
/// before the epoch is a real time here (`fs.utimes` with a plain negative number is the current
/// time; the seeds hand it a `Date`).
pub fn set_times(file: &File, seconds: f64) -> io::Result<()> {
    let time = system_time(seconds);
    file.set_times(FileTimes::new().set_accessed(time).set_modified(time))
}

/// [`set_times`] on the file at `path`.
pub fn set_times_at(path: &Path, seconds: f64) -> io::Result<()> {
    set_times(&File::open(path)?, seconds)
}

/// Node's `os.tmpdir()`: the first of `TMPDIR`, `TMP` and `TEMP` that is not empty, else `/tmp`,
/// without a trailing slash. (`std::env::temp_dir` reads `TMPDIR` alone.)
pub fn os_tmpdir() -> PathBuf {
    for name in ["TMPDIR", "TMP", "TEMP"] {
        if let Some(value) = std::env::var_os(name).filter(|value| !value.is_empty()) {
            let text = value.to_string_lossy().into_owned();
            let trimmed = if text.len() > 1 && text.ends_with('/') {
                text[..text.len() - 1].to_owned()
            } else {
                text
            };
            return PathBuf::from(trimmed);
        }
    }
    PathBuf::from("/tmp")
}

/// Node's `path.normalize` for a Unix path: `.` and empty segments dropped, `..` applied (kept
/// at the front of a relative path, dropped at the root), no trailing slash, `.` for nothing.
pub fn normalize(path: &Path) -> PathBuf {
    let absolute = path.has_root();
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir | Component::Prefix(_) | Component::CurDir => {}
            Component::ParentDir => {
                if parts.last().is_some_and(|last| last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..".into());
                }
            }
            Component::Normal(name) => parts.push(name.to_owned()),
        }
    }
    let mut result = PathBuf::new();
    if absolute {
        result.push("/");
    }
    for part in parts {
        result.push(part);
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

/// Node's `path.resolve(base, name)` for an absolute `base`: lexical, no file system.
pub fn resolve(base: &Path, name: &Path) -> PathBuf {
    if name.has_root() {
        normalize(name)
    } else {
        normalize(&base.join(name))
    }
}

/// Node's `path.relative(from, to)` for two absolute paths, lexical.
pub fn relative(from: &Path, to: &Path) -> String {
    let from = normalize(from);
    let to = normalize(to);
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = Vec::new();
    for _ in &from[common..] {
        parts.push("..".to_owned());
    }
    for component in &to[common..] {
        parts.push(component.as_os_str().to_string_lossy().into_owned());
    }
    parts.join("/")
}

/// Whether `target` lies strictly inside `root`, by the test the session guards use:
/// the relative path is not empty, does not start with `..` and is not absolute.
pub fn is_inside(root: &Path, target: &Path) -> bool {
    let relative = relative(root, target);
    !relative.is_empty() && !relative.starts_with("..") && !relative.starts_with('/')
}

/// The order of JavaScript's default string sort: by UTF-16 code unit.
pub fn utf16_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `JSON.stringify` of a string, for messages that quote one.
pub fn json_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| format!("\"{text}\""))
}

/// The names in `directory`, sorted bytewise as Node's `fs.readdir` returns them.
pub fn read_names(directory: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_normalized_resolved_and_made_relative_as_node_does() {
        let p = |text: &str| PathBuf::from(text);
        assert_eq!(normalize(&p("/a/b/../c/./d//")), p("/a/c/d"));
        assert_eq!(normalize(&p("/../x")), p("/x"));
        assert_eq!(normalize(&p("../a/../..")), p("../.."));
        assert_eq!(normalize(&p("")), p("."));
        assert_eq!(resolve(&p("/a/b"), &p("../c")), p("/a/c"));
        assert_eq!(resolve(&p("/a/b"), &p("/x/./y")), p("/x/y"));
        assert_eq!(relative(&p("/a/b"), &p("/a/b/c/d")), "c/d");
        assert_eq!(relative(&p("/a/b"), &p("/a/c")), "../c");
        assert_eq!(relative(&p("/a/b"), &p("/a/b")), "");
        assert_eq!(relative(&p("/a/b"), &p("/")), "../..");
    }

    #[test]
    fn inside_means_strictly_below_and_a_dotdot_name_counts_as_outside() {
        let root = Path::new("/s");
        assert!(is_inside(root, Path::new("/s/a")));
        assert!(!is_inside(root, Path::new("/s")));
        assert!(!is_inside(root, Path::new("/t/a")));
        assert!(!is_inside(root, Path::new("/s/../t")));
        // The quirk of the JavaScript test, kept: a first segment that begins with two dots.
        assert!(!is_inside(root, Path::new("/s/..hidden")));
    }

    #[test]
    fn errors_carry_the_names_node_prints() {
        let missing = std::fs::File::open("/nonexistent-xtask-path").expect_err("missing");
        assert_eq!(errno_name(&missing), Some("ENOENT"));
        assert_eq!(
            node_message(&missing, "open", Path::new("/x")),
            "ENOENT: no such file or directory, open '/x'"
        );
        let exists = io::Error::from_raw_os_error(libc::EEXIST);
        assert_eq!(
            node_message_two(&exists, "copyfile", Path::new("/a"), Path::new("/b")),
            "EEXIST: file already exists, copyfile '/a' -> '/b'"
        );
    }

    #[test]
    fn a_time_before_the_epoch_is_set_and_read_back() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("old");
        std::fs::write(&path, "x").expect("write");
        set_times_at(&path, -2_592_000.0 + 43_200.0).expect("set times");
        let modified = std::fs::metadata(&path)
            .expect("metadata")
            .modified()
            .expect("mtime");
        assert_eq!(
            UNIX_EPOCH
                .duration_since(modified)
                .expect("before the epoch"),
            Duration::from_secs(2_592_000 - 43_200)
        );
    }

    #[test]
    fn strings_sort_by_utf16_unit_like_javascript() {
        // U+10000 is the surrogate pair D800 DC00 in UTF-16, below U+E000.
        assert_eq!(utf16_cmp("\u{10000}", "\u{E000}"), Ordering::Less);
        assert_eq!("\u{10000}".cmp("\u{E000}"), Ordering::Greater);
        assert_eq!(json_string("a\"b\n"), "\"a\\\"b\\n\"");
    }
}
