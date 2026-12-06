//! A fingerprint of a directory tree: files, bytes and one hash over the sorted lines (path,
//! size, modification time in nanoseconds), so a file that was added, removed, renamed,
//! resized or rewritten changes it. Contents are not read. A symbolic link is listed as a link
//! and never followed. The fingerprints of "before" and "after" must come from this
//! implementation: the order of the lines is the JavaScript one (by UTF-16 unit), which differs
//! from a byte order only for characters beyond the Basic Multilingual Plane.

use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::fsx;

/// A file (or link) of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The path below the root, with `/` between the parts.
    pub relative: String,
    pub size: u64,
    pub mtime_ns: i128,
    pub link: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Fingerprint {
    pub files: usize,
    /// The sum of the sizes, as a decimal string (`BigInt` in the JavaScript).
    pub bytes: String,
    pub sha256: String,
}

impl Fingerprint {
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("files".to_owned(), Value::from(self.files));
        object.insert("bytes".to_owned(), Value::from(self.bytes.clone()));
        object.insert("sha256".to_owned(), Value::from(self.sha256.clone()));
        Value::Object(object)
    }
}

/// `f` or `l`, the path, the size and the time, separated by tabs.
pub fn line(entry: &Entry) -> String {
    format!(
        "{}\t{}\t{}\t{}",
        if entry.link { "l" } else { "f" },
        entry.relative,
        entry.size,
        entry.mtime_ns
    )
}

/// Files, bytes and the hash of the sorted lines; the order of `entries` does not matter.
pub fn fingerprint_of(entries: &[Entry]) -> Fingerprint {
    let mut lines: Vec<String> = entries.iter().map(line).collect();
    lines.sort_by(|a, b| fsx::utf16_cmp(a, b));
    let mut hash = Sha256::new();
    for line in &lines {
        hash.update(line.as_bytes());
        hash.update(b"\n");
    }
    Fingerprint {
        files: entries.len(),
        bytes: entries
            .iter()
            .map(|entry| u128::from(entry.size))
            .sum::<u128>()
            .to_string(),
        sha256: hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    }
}

/// Every file below `root` (a directory is entered, a link to one is a link).
pub fn list_tree(root: &Path) -> Result<Vec<Entry>, String> {
    let base =
        fs::canonicalize(root).map_err(|error| fsx::node_message(&error, "realpath", root))?;
    let mut entries = Vec::new();
    let mut pending: Vec<(PathBuf, String)> = vec![(base, String::new())];
    while let Some((directory, relative)) = pending.pop() {
        let listing = fs::read_dir(&directory)
            .map_err(|error| fsx::node_message(&error, "scandir", &directory))?;
        for item in listing {
            let item = item.map_err(|error| fsx::node_message(&error, "scandir", &directory))?;
            let name = item.file_name().to_string_lossy().into_owned();
            let path = item.path();
            let below = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };
            let kind = item
                .file_type()
                .map_err(|error| fsx::node_message(&error, "lstat", &path))?;
            if kind.is_dir() {
                pending.push((path, below));
                continue;
            }
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| fsx::node_message(&error, "lstat", &path))?;
            entries.push(Entry {
                relative: below,
                size: metadata.len(),
                mtime_ns: i128::from(metadata.mtime()) * 1_000_000_000
                    + i128::from(metadata.mtime_nsec()),
                link: kind.is_symlink(),
            });
        }
    }
    Ok(entries)
}

pub fn fingerprint_tree(root: &Path) -> Result<Fingerprint, String> {
    Ok(fingerprint_of(&list_tree(root)?))
}
