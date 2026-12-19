//! Edges of bundle export, inspection and restore that the tests of `backup_service` leave
//! open: the ZIP end records checked before the archive is opened, the archive, entry and
//! manifest limits at their boundaries, SQLite sidecars carried in a bundle, the path checks
//! of restored roots, assets and thumbnails, and what an import or a start does with the
//! artifacts of an earlier restore.

use std::{
    fs,
    io::{Cursor, Seek, SeekFrom, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};

use tempfile::tempdir;

use super::{
    check_declared_central_directory, export_db_bundle, import_db_bundle, inspect_db_bundle,
    is_windows_absolute, mapped_path, path_is_within_root, path_strings_equal,
    recover_interrupted_restore, sqlite_sidecar_path, stored_relative_path, validate_archive,
    validate_archive_with_limits, validate_bundle_source, validate_existing_path_within_root,
    validate_manifest, validate_root_mappings, validate_sqlite_header, write_archive_entry_to_file,
    BundleManifest, RestoreJournal, RestorePhase, BUNDLE_APPLICATION_ID, MAX_ARCHIVE_BYTES,
    MAX_CENTRAL_DIRECTORY_BYTES, MAX_MANIFEST_BYTES,
};
use crate::{db, models::DbRootMapping, test_support::app_state_at};

const TOO_MANY: &str = "Backup archive contains too many entries";
const IMPLAUSIBLE: &str = "Backup archive has an implausible central directory size";
const INVALID_ZIP64: &str = "Backup archive has an invalid ZIP64 end of central directory";

fn declared(bytes: &[u8], max_entries: u64) -> Result<(), String> {
    check_declared_central_directory(&mut Cursor::new(bytes), max_entries)
        .map_err(|error| error.to_string())
}

/// A ZIP32 end of central directory record.
#[derive(Clone, Copy)]
struct End32 {
    disk: u16,
    disk_with_directory: u16,
    files_on_disk: u16,
    files: u16,
    directory_size: u32,
    directory_offset: u32,
    comment_len: u16,
}

impl End32 {
    /// A consistent record of `files` entries of 56 bytes each at the start of the file.
    fn declaring(files: u16) -> Self {
        Self {
            disk: 0,
            disk_with_directory: 0,
            files_on_disk: files,
            files,
            directory_size: u32::from(files) * 56,
            directory_offset: 0,
            comment_len: 0,
        }
    }

    fn bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(22);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&self.disk.to_le_bytes());
        out.extend_from_slice(&self.disk_with_directory.to_le_bytes());
        out.extend_from_slice(&self.files_on_disk.to_le_bytes());
        out.extend_from_slice(&self.files.to_le_bytes());
        out.extend_from_slice(&self.directory_size.to_le_bytes());
        out.extend_from_slice(&self.directory_offset.to_le_bytes());
        out.extend_from_slice(&self.comment_len.to_le_bytes());
        out
    }
}

/// `prefix` zero bytes standing for the central directory, `end`, then `after`.
fn zip32(prefix: usize, end: End32, after: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; prefix];
    bytes.extend(end.bytes());
    bytes.extend_from_slice(after);
    bytes
}

/// The end of a ZIP64 archive: `prefix` bytes standing for the central directory, the
/// ZIP64 end record with `extensible` bytes of extensible data, its locator and the ZIP32
/// end record with the `short_*` fields.
#[derive(Clone, Copy)]
struct End64 {
    prefix: u64,
    disk: u32,
    disk_with_directory: u32,
    files_on_disk: u64,
    files: u64,
    directory_size: u64,
    directory_offset: u64,
    extensible: usize,
    locator_disks: u32,
    short_files: u16,
    short_size: u32,
    short_offset: u32,
}

impl End64 {
    /// A consistent record of `files` entries of 56 bytes each directly before it, with
    /// every field of the ZIP32 end record at its sentinel.
    fn declaring(files: u64) -> Self {
        Self {
            prefix: files * 56,
            disk: 0,
            disk_with_directory: 0,
            files_on_disk: files,
            files,
            directory_size: files * 56,
            directory_offset: 0,
            extensible: 0,
            locator_disks: 1,
            short_files: u16::MAX,
            short_size: u32::MAX,
            short_offset: u32::MAX,
        }
    }

    /// Everything after the prefix.
    fn tail(self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x0606_4b50u32.to_le_bytes());
        out.extend_from_slice(&(44 + self.extensible as u64).to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&45u16.to_le_bytes());
        out.extend_from_slice(&self.disk.to_le_bytes());
        out.extend_from_slice(&self.disk_with_directory.to_le_bytes());
        out.extend_from_slice(&self.files_on_disk.to_le_bytes());
        out.extend_from_slice(&self.files.to_le_bytes());
        out.extend_from_slice(&self.directory_size.to_le_bytes());
        out.extend_from_slice(&self.directory_offset.to_le_bytes());
        out.extend(std::iter::repeat_n(0u8, self.extensible));
        out.extend_from_slice(&0x0706_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&self.prefix.to_le_bytes());
        out.extend_from_slice(&self.locator_disks.to_le_bytes());
        out.extend(
            End32 {
                disk: 0,
                disk_with_directory: 0,
                files_on_disk: self.short_files,
                files: self.short_files,
                directory_size: self.short_size,
                directory_offset: self.short_offset,
                comment_len: 0,
            }
            .bytes(),
        );
        out
    }

    fn bytes(self) -> Vec<u8> {
        let mut bytes = vec![0u8; self.prefix as usize];
        bytes.extend(self.tail());
        bytes
    }
}

#[test]
fn zip32_end_records_are_checked_against_the_entry_and_directory_limits() {
    assert_eq!(
        declared(&zip32(100, End32::declaring(1_000), &[]), 1_000),
        Ok(())
    );
    assert_eq!(
        declared(&zip32(100, End32::declaring(1_001), &[]), 1_000).unwrap_err(),
        TOO_MANY
    );

    let sized = |directory_size| {
        zip32(
            100,
            End32 {
                directory_size,
                ..End32::declaring(1)
            },
            &[],
        )
    };
    let limit = MAX_CENTRAL_DIRECTORY_BYTES as u32;
    assert_eq!(declared(&sized(limit), 1_000), Ok(()));
    assert_eq!(declared(&sized(limit + 1), 1_000).unwrap_err(), IMPLAUSIBLE);
}

#[test]
fn zip32_end_records_the_zip_crate_skips_are_not_checked() {
    let forged = End32::declaring(1_001);
    for skipped in [
        End32 { disk: 1, ..forged },
        End32 {
            disk_with_directory: 1,
            ..forged
        },
        End32 {
            files_on_disk: 1_000,
            ..forged
        },
        // A directory that would start at the end record itself.
        End32 {
            directory_offset: 100,
            ..forged
        },
    ] {
        assert_eq!(declared(&zip32(100, skipped, &[]), 1_000), Ok(()));
    }
    // An empty archive's directory starts where its end record does, and that record is
    // still checked.
    let empty = End32 {
        files_on_disk: 0,
        files: 0,
        directory_size: 0x8000_0000,
        ..forged
    };
    assert_eq!(
        declared(&zip32(0, empty, &[]), 1_000).unwrap_err(),
        IMPLAUSIBLE
    );
}

#[test]
fn end_records_are_checked_where_the_zip_crate_searches_for_them() {
    let forged = End32::declaring(1_001);
    // Before the longest comment a ZIP can have.
    let longest = zip32(
        100,
        End32 {
            comment_len: u16::MAX,
            ..forged
        },
        &vec![b'c'; usize::from(u16::MAX)],
    );
    assert_eq!(declared(&longest, 1_000).unwrap_err(), TOO_MANY);
    // With a short comment, and with bytes after a record without one.
    let commented = zip32(
        100,
        End32 {
            comment_len: 10,
            ..forged
        },
        &[b'c'; 10],
    );
    assert_eq!(declared(&commented, 1_000).unwrap_err(), TOO_MANY);
    assert_eq!(
        declared(&zip32(100, forged, &[b'c'; 10]), 1_000).unwrap_err(),
        TOO_MANY
    );

    // A record whose comment would run past the end of the file, and one further from the
    // end than the crate searches (as inside an entry's data), are not end records.
    let truncated = zip32(
        100,
        End32 {
            comment_len: 30,
            ..forged
        },
        &[b'c'; 10],
    );
    assert_eq!(declared(&truncated, 1_000), Ok(()));
    assert_eq!(
        declared(&zip32(100, forged, &vec![0u8; 70_000]), 1_000),
        Ok(())
    );
}

#[test]
fn a_zip64_end_record_is_read_whichever_32_bit_field_overflowed() {
    // Only the directory offset overflowed: the ZIP64 count is the one checked.
    let offset_only = End64 {
        short_files: 1_001,
        short_size: 1_001 * 56,
        ..End64::declaring(1_001)
    };
    assert_eq!(declared(&offset_only.bytes(), 1_000).unwrap_err(), TOO_MANY);
    // Only the directory size overflowed: the ZIP64 size is the one checked.
    let size_only = End64 {
        short_files: 10,
        short_offset: 0,
        ..End64::declaring(10)
    };
    assert_eq!(declared(&size_only.bytes(), 1_000), Ok(()));
    // Only the entry count overflowed: the ZIP64 count, not 65,535, is the one checked.
    let files = 100_000;
    let count_only = End64 {
        prefix: files * 46,
        directory_size: files * 46,
        short_size: (files * 46) as u32,
        short_offset: 0,
        ..End64::declaring(files)
    };
    assert_eq!(declared(&count_only.bytes(), 70_000).unwrap_err(), TOO_MANY);
}

#[test]
fn zip64_extensible_data_is_accepted_up_to_64_kib() {
    let with = |extensible| {
        End64 {
            extensible,
            ..End64::declaring(10)
        }
        .bytes()
    };
    assert_eq!(declared(&with(64 * 1024), 1_000), Ok(()));
    assert_eq!(
        declared(&with(64 * 1024 + 1), 1_000).unwrap_err(),
        INVALID_ZIP64
    );
}

#[test]
fn zip64_end_records_of_another_disk_or_with_unequal_counts_are_invalid() {
    let valid = End64::declaring(10);
    assert_eq!(declared(&valid.bytes(), 1_000), Ok(()));
    for invalid in [
        End64 { disk: 1, ..valid },
        End64 {
            disk_with_directory: 1,
            ..valid
        },
        End64 {
            files_on_disk: 9,
            ..valid
        },
    ] {
        assert_eq!(
            declared(&invalid.bytes(), 1_000).unwrap_err(),
            INVALID_ZIP64
        );
    }
}

#[test]
fn a_zip64_locator_is_followed_unless_it_names_several_disks() {
    let forged = End64::declaring(1_001);
    for locator_disks in [0, 1] {
        let end = End64 {
            locator_disks,
            ..forged
        };
        assert_eq!(declared(&end.bytes(), 1_000).unwrap_err(), TOO_MANY);
    }
    let split = End64 {
        locator_disks: 2,
        ..forged
    };
    assert_eq!(declared(&split.bytes(), 1_000), Ok(()));
}

#[test]
fn a_zip64_directory_must_end_before_its_end_record_and_hold_its_entries() {
    let valid = End64::declaring(10);
    let overlapping = End64 {
        directory_offset: 100,
        ..valid
    };
    assert_eq!(
        declared(&overlapping.bytes(), 1_000).unwrap_err(),
        IMPLAUSIBLE
    );
    // A central directory header is at least 46 bytes long.
    let smallest = End64 {
        directory_size: 10 * 46,
        ..valid
    };
    assert_eq!(declared(&smallest.bytes(), 1_000), Ok(()));
    let too_small = End64 {
        directory_size: 10 * 46 - 1,
        ..valid
    };
    assert_eq!(
        declared(&too_small.bytes(), 1_000).unwrap_err(),
        IMPLAUSIBLE
    );
}

#[test]
fn a_zip64_directory_of_exactly_one_gib_is_accepted() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("sparse.zip");
    for (size, expected) in [
        (MAX_CENTRAL_DIRECTORY_BYTES, Ok(())),
        (
            MAX_CENTRAL_DIRECTORY_BYTES + 1,
            Err(IMPLAUSIBLE.to_string()),
        ),
    ] {
        // A sparse file: the directory is a hole of `size` bytes before the end records.
        let end = End64 {
            prefix: size,
            directory_size: size,
            ..End64::declaring(10)
        };
        let mut file = fs::File::create(&path).unwrap();
        file.seek(SeekFrom::Start(size)).unwrap();
        file.write_all(&end.tail()).unwrap();
        drop(file);
        let result = check_declared_central_directory(&mut fs::File::open(&path).unwrap(), 1_000)
            .map_err(|error| error.to_string());
        assert_eq!(result, expected, "directory of {size} bytes");
    }
}

fn stored() -> zip::write::SimpleFileOptions {
    zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, content) in entries {
        zip.start_file(*name, stored()).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap();
}

fn open(path: &Path) -> zip::ZipArchive<fs::File> {
    zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap()
}

fn validate(path: &Path) -> Result<(), String> {
    validate_archive(&mut open(path))
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Rewrites the compressed and uncompressed sizes the central directory records for `name`.
fn patch_central_sizes(path: &Path, name: &str, compressed: u32, uncompressed: u32) {
    let mut bytes = fs::read(path).unwrap();
    let header = (0..bytes.len() - 46)
        .find(|&at| {
            bytes[at..at + 4] == 0x0201_4b50u32.to_le_bytes()
                && bytes[at + 46..].starts_with(name.as_bytes())
        })
        .expect("central directory header");
    bytes[header + 20..header + 24].copy_from_slice(&compressed.to_le_bytes());
    bytes[header + 24..header + 28].copy_from_slice(&uncompressed.to_le_bytes());
    fs::write(path, bytes).unwrap();
}

fn manifest(roots: &[&str]) -> BundleManifest {
    BundleManifest {
        format_version: 2,
        application_id: Some(BUNDLE_APPLICATION_ID.to_string()),
        schema_version: Some(db::SCHEMA_VERSION as u32),
        source_platform: "linux".to_string(),
        roots: roots.iter().map(|root| root.to_string()).collect(),
        source_thumbs_dir: "/profile/thumbs".to_string(),
    }
}

#[test]
fn an_archive_exactly_at_its_limits_is_accepted() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bundle.zip");
    write_zip(&path, &[("media.db", b"database")]);
    let check = |entries, entry_bytes, expanded_bytes| {
        validate_archive_with_limits(&mut open(&path), entries, entry_bytes, expanded_bytes)
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    assert_eq!(check(1, 8, 8), Ok(()));
    assert_eq!(check(0, 8, 8).unwrap_err(), TOO_MANY);
    assert_eq!(
        check(1, 7, 8).unwrap_err(),
        "Backup entry exceeds the size limit: media.db"
    );
    assert_eq!(
        check(1, 8, 7).unwrap_err(),
        "Backup archive exceeds the expanded size limit"
    );
}

#[test]
fn empty_entries_pass_the_compression_ratio_check() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bundle.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    zip.start_file("media.db", stored()).unwrap();
    zip.write_all(b"database").unwrap();
    zip.start_file("thumbs/stored.jpg", stored()).unwrap();
    zip.start_file(
        "thumbs/deflated.jpg",
        zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated),
    )
    .unwrap();
    zip.finish().unwrap();
    assert_eq!(validate(&path), Ok(()));
}

#[test]
fn the_compression_ratio_limit_is_one_thousand_to_one() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bundle.zip");
    for (compressed, uncompressed, accepted) in [(1, 1_000, true), (1, 1_001, false), (0, 1, false)]
    {
        write_zip(&path, &[("media.db", b"d")]);
        patch_central_sizes(&path, "media.db", compressed, uncompressed);
        let result = validate(&path);
        if accepted {
            assert_eq!(result, Ok(()), "{compressed}:{uncompressed}");
        } else {
            assert_eq!(
                result.unwrap_err(),
                "Backup entry exceeds the compression ratio limit: media.db",
                "{compressed}:{uncompressed}"
            );
        }
    }
}

#[test]
fn a_symbolic_link_entry_rejects_the_archive() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bundle.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    zip.start_file("media.db", stored()).unwrap();
    zip.write_all(b"database").unwrap();
    zip.add_symlink("thumbs/link.jpg", "/elsewhere/photo.jpg", stored())
        .unwrap();
    zip.finish().unwrap();
    assert_eq!(
        validate(&path).unwrap_err(),
        "Backup archive contains a symbolic-link entry"
    );
}

#[test]
fn a_manifest_of_exactly_one_mib_is_accepted() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bundle.zip");
    for (len, expected) in [
        (MAX_MANIFEST_BYTES, Ok(())),
        (
            MAX_MANIFEST_BYTES + 1,
            Err("Backup manifest exceeds the size limit".to_string()),
        ),
    ] {
        // JSON allows the padding as trailing whitespace.
        let mut json = serde_json::to_vec(&manifest(&[])).unwrap();
        json.resize(len as usize, b' ');
        write_zip(
            &path,
            &[("manifest.json", &json), ("media.db", b"database")],
        );
        assert_eq!(validate(&path), expected, "manifest of {len} bytes");
    }
}

#[test]
fn entries_longer_than_their_recorded_size_are_rejected() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("bundle.zip");
    // A stored database entry whose data runs past the size the directory records.
    write_zip(&path, &[("media.db", b"0123456789")]);
    patch_central_sizes(&path, "media.db", 10, 5);
    let mut archive = open(&path);
    let destination = dir.path().join("restored.db");
    // The zip crate reports the byte past the recorded size; the reader asks for it.
    assert!(
        write_archive_entry_to_file(&mut archive.by_index(0).unwrap(), &destination, 5).is_err()
    );

    // The same for a manifest of the largest size.
    let mut json = serde_json::to_vec(&manifest(&[])).unwrap();
    json.resize(MAX_MANIFEST_BYTES as usize + 1, b' ');
    write_zip(
        &path,
        &[("manifest.json", &json), ("media.db", b"database")],
    );
    patch_central_sizes(
        &path,
        "manifest.json",
        json.len() as u32,
        MAX_MANIFEST_BYTES as u32,
    );
    assert!(validate(&path).is_err());
}

#[test]
fn manifest_identity_versions_and_roots_are_validated() {
    let check =
        |manifest: BundleManifest| validate_manifest(&manifest).map_err(|error| error.to_string());
    let legacy = BundleManifest {
        format_version: 1,
        application_id: None,
        schema_version: None,
        ..manifest(&["/media"])
    };
    assert_eq!(check(legacy.clone()), Ok(()));
    for identified in [
        BundleManifest {
            application_id: Some(BUNDLE_APPLICATION_ID.to_string()),
            ..legacy.clone()
        },
        BundleManifest {
            schema_version: Some(1),
            ..legacy
        },
    ] {
        assert_eq!(
            check(identified).unwrap_err(),
            "Legacy backup manifest contains unsupported identity fields"
        );
    }

    let version = |format_version| BundleManifest {
        format_version,
        ..manifest(&[])
    };
    assert_eq!(
        check(version(3)).unwrap_err(),
        "Backup format version 3 is newer than supported"
    );
    assert_eq!(
        check(version(0)).unwrap_err(),
        "Unsupported backup format version 0"
    );

    for roots in [&["/media", "/media"][..], &["/media", "  "][..]] {
        assert_eq!(
            check(manifest(roots)).unwrap_err(),
            "Backup manifest contains invalid or duplicate scan roots",
            "{roots:?}"
        );
    }
}

#[test]
fn sqlite_headers_are_checked_for_length_and_page_size() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("media.db");
    let too_short = "Backup media.db is smaller than a valid SQLite database";
    let invalid = "Backup media.db has an invalid SQLite page size or file length";
    // (encoded page size, file length, expected error)
    for (page_size, len, expected) in [
        (512u16, 512usize, None),
        (512, 511, Some(too_short)),
        (512, 1_024, None),
        (512, 1_000, Some(invalid)),
        (1_000, 2_000, Some(invalid)),
        // 1 encodes 65,536.
        (1, 65_536, None),
    ] {
        let mut bytes = vec![0u8; len];
        bytes[..16].copy_from_slice(b"SQLite format 3\0");
        bytes[16..18].copy_from_slice(&page_size.to_be_bytes());
        fs::write(&path, bytes).unwrap();
        assert_eq!(
            validate_sqlite_header(&path).map_err(|error| error.to_string()),
            expected.map_or(Ok(()), |error| Err(error.to_string())),
            "page size {page_size}, {len} bytes"
        );
    }
}

#[test]
fn windows_absolute_paths_are_recognized() {
    for path in [r"C:\Pictures", "c:/pictures", r"\\server\share"] {
        assert!(is_windows_absolute(path), "{path}");
    }
    for path in [
        "/media",
        "C:",
        "C:pictures",
        "1:/pictures",
        "ab/c",
        "relative",
    ] {
        assert!(!is_windows_absolute(path), "{path}");
    }
}

#[test]
fn root_containment_and_equality_follow_the_path_style() {
    assert!(path_is_within_root("/media/album/a.jpg", "/media/"));
    assert!(path_is_within_root("/media", "/media"));
    assert!(!path_is_within_root("/media-other/a.jpg", "/media"));
    assert!(!path_is_within_root("/elsewhere/a.jpg", "/media"));
    assert!(!path_is_within_root("/Media/a.jpg", "/media"));
    assert!(path_is_within_root(r"C:\Pictures\a.jpg", "c:/pictures"));
    // A drive root is too short to look like a Windows path on its own.
    assert!(path_is_within_root(r"c:\a.jpg", r"C:\"));

    assert!(path_strings_equal(r"C:\Pictures\", "c:/pictures"));
    assert!(!path_strings_equal("C:/Pictures", "C:/Pictures2"));
}

#[test]
fn thumbnail_paths_are_made_relative_to_their_source_folder() {
    let relative = |path, root| stored_relative_path(path, root);
    assert_eq!(
        relative("/profile/thumbs/ab/c.jpg", "/profile/thumbs/"),
        Some("ab/c.jpg".to_string())
    );
    assert_eq!(relative("/profile/thumbs", "/profile/thumbs"), None);
    assert_eq!(relative("/profile/thumbs2/c.jpg", "/profile/thumbs"), None);
    assert_eq!(
        relative(r"C:\Profile\Thumbs\AB\c.jpg", "c:/profile/thumbs"),
        Some("ab/c.jpg".to_string())
    );
    assert_eq!(relative(r"c:\c.jpg", r"C:\"), Some("c.jpg".to_string()));
}

#[test]
fn a_root_mapping_matches_whole_folder_names_only() {
    let mappings = vec![DbRootMapping {
        source_root: r"C:\Pictures".to_string(),
        target_root: "/mapped".to_string(),
    }];
    assert_eq!(
        mapped_path(r"c:\pictures", &mappings),
        Some("/mapped".to_string())
    );
    assert_eq!(mapped_path(r"C:\Pictures2\a.jpg", &mappings), None);
}

#[test]
fn a_root_mapping_must_target_an_existing_absolute_directory() {
    let dir = tempdir().unwrap();
    let folder = dir.path().join("folder");
    let file = dir.path().join("file.jpg");
    fs::create_dir_all(&folder).unwrap();
    fs::write(&file, b"file").unwrap();
    let roots = vec![r"C:\Pictures".to_string()];
    let check = |target: &Path| {
        validate_root_mappings(
            &roots,
            &[DbRootMapping {
                source_root: r"C:\Pictures".to_string(),
                target_root: target.to_string_lossy().into_owned(),
            }],
        )
        .map_err(|error| error.to_string())
    };
    assert_eq!(check(&folder), Ok(()));
    for target in [file, dir.path().join("missing"), PathBuf::from("relative")] {
        let error = check(&target).unwrap_err();
        assert!(
            error.starts_with("Mapped scan root is not an existing absolute directory"),
            "{error}"
        );
    }
}

#[test]
fn restored_asset_paths_may_not_leave_their_root_through_a_symbolic_link() {
    let dir = tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let root = base.join("root");
    let outside = base.join("outside");
    fs::create_dir_all(root.join("real")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(root.join("real/a.jpg"), b"a").unwrap();
    fs::write(root.join("file.jpg"), b"f").unwrap();
    symlink(root.join("real"), root.join("inner")).unwrap();
    symlink(&outside, root.join("escape")).unwrap();
    symlink(base.join("gone"), root.join("dangling")).unwrap();
    let canonical_root = root.canonicalize().unwrap();
    let check = |path: PathBuf| {
        validate_existing_path_within_root(
            path.to_str().unwrap(),
            root.to_str().unwrap(),
            Some(canonical_root.as_path()),
        )
        .map_err(|error| error.to_string())
    };

    // A link to a folder inside the root is followed and accepted, as is a missing file.
    assert_eq!(
        check(root.join("inner/a.jpg")),
        Ok(Some(root.join("real/a.jpg")))
    );
    assert_eq!(check(root.join("real/missing.jpg")), Ok(None));
    // A link out of the root is refused even when the file below it does not exist.
    let escape = check(root.join("escape/missing.jpg")).unwrap_err();
    assert!(
        escape.contains("escapes its scan root through a symlink"),
        "{escape}"
    );
    let dangling = check(root.join("dangling/a.jpg")).unwrap_err();
    assert!(dangling.contains("unresolved symbolic link"), "{dangling}");
    // A file used as a folder, and a folder where a file is expected.
    assert!(check(root.join("file.jpg/b.jpg")).is_err());
    let folder = check(root.join("real")).unwrap_err();
    assert!(folder.contains("not a regular file"), "{folder}");
}

#[test]
fn a_bundle_source_must_be_a_file_within_the_size_limit() {
    let dir = tempdir().unwrap();
    let check = |path: &Path| {
        validate_bundle_source(path.to_str().unwrap())
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    let not_a_file = "DB import archive path does not exist or is not a file";
    assert_eq!(check(dir.path()).unwrap_err(), not_a_file);
    assert_eq!(
        check(&dir.path().join("missing.zip")).unwrap_err(),
        not_a_file
    );

    // Sparse files of exactly the limit and of one byte more.
    let path = dir.path().join("large.zip");
    let file = fs::File::create(&path).unwrap();
    file.set_len(MAX_ARCHIVE_BYTES).unwrap();
    assert_eq!(check(&path), Ok(()));
    file.set_len(MAX_ARCHIVE_BYTES + 1).unwrap();
    assert_eq!(
        check(&path).unwrap_err(),
        "Backup archive exceeds the compressed size limit"
    );
}

/// A profile with an initialized, empty library.
fn profile(dir: &Path) -> (PathBuf, PathBuf) {
    let db_path = dir.join("media.db");
    let thumbs_dir = dir.join("thumbs");
    fs::create_dir_all(&thumbs_dir).unwrap();
    db::init_schema(&db::open_connection(&db_path).unwrap()).unwrap();
    (db_path, thumbs_dir)
}

/// Exports a bundle of a library with `root` and no assets.
fn bundle_with_root(dir: &Path, root: &Path) -> PathBuf {
    let (db_path, thumbs_dir) = profile(&dir.join("bundle-source"));
    db::add_scan_root(
        &db::open_connection(&db_path).unwrap(),
        root.to_str().unwrap(),
    )
    .unwrap();
    let source = app_state_at(&db_path, &thumbs_dir, 1);
    let archive = dir.join("bundle.zip");
    export_db_bundle(
        archive.to_string_lossy().into_owned(),
        &source,
        &source.database.maintenance().unwrap(),
    )
    .unwrap();
    archive
}

#[test]
fn a_bundle_of_this_platform_needs_no_root_mapping() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("media");
    fs::create_dir_all(&root).unwrap();
    let archive = bundle_with_root(tmp.path(), &root);
    let (db_path, thumbs_dir) = profile(&tmp.path().join("profile"));
    let state = app_state_at(&db_path, &thumbs_dir, 1);

    let inspection = inspect_db_bundle(archive.to_string_lossy().into_owned(), &state).unwrap();
    assert_eq!(inspection.roots, vec![root.to_string_lossy().into_owned()]);
    assert!(!inspection.requires_mapping);
}

#[test]
fn an_import_is_refused_while_any_restore_artifact_remains() {
    for artifact in [
        "media.db.restore-previous",
        "thumbs.restore-previous",
        "restore-journal.json",
    ] {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("media");
        fs::create_dir_all(&root).unwrap();
        let archive = bundle_with_root(tmp.path(), &root);
        let profile_dir = tmp.path().join("profile");
        let (db_path, thumbs_dir) = profile(&profile_dir);
        fs::write(profile_dir.join(artifact), b"left by an earlier restore").unwrap();
        let state = app_state_at(&db_path, &thumbs_dir, 1);

        let error = import_db_bundle(
            archive.to_string_lossy().into_owned(),
            Vec::new(),
            &state,
            &state.database.maintenance().unwrap(),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Restore recovery artifacts already exist"),
            "{artifact}: {error}"
        );
        assert!(profile_dir.join(artifact).exists(), "{artifact}");
        assert!(!profile_dir.join("restore-staging").exists(), "{artifact}");
    }
}

#[test]
fn a_committed_journal_needs_both_halves_of_the_live_generation() {
    for (live_db, live_thumbs) in [(true, false), (false, true)] {
        let tmp = tempdir().unwrap();
        let profile_dir = tmp.path();
        if live_db {
            fs::write(profile_dir.join("media.db"), b"live").unwrap();
        }
        if live_thumbs {
            fs::create_dir_all(profile_dir.join("thumbs")).unwrap();
        }
        fs::write(profile_dir.join("media.db.restore-previous"), b"previous").unwrap();
        let journal = RestoreJournal {
            phase: RestorePhase::Committed,
            previous_db_existed: true,
            previous_thumbs_existed: true,
        };
        fs::write(
            profile_dir.join("restore-journal.json"),
            serde_json::to_vec(&journal).unwrap(),
        )
        .unwrap();

        let error = recover_interrupted_restore(profile_dir).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Committed restore journal points to an incomplete live generation"
        );
        // Nothing is removed: the previous generation stays for a manual recovery.
        assert!(profile_dir.join("restore-journal.json").exists());
        assert!(profile_dir.join("media.db.restore-previous").exists());
    }
}

/// A bundle whose database holds `root` only in its write-ahead log, carried with the
/// `media.db-wal` and `media.db-shm` entries an earlier build could write.
fn bundle_with_root_in_the_wal(dir: &Path, root: &Path) -> PathBuf {
    let db_path = dir.join("wal-source.db");
    let conn = db::open_connection(&db_path).unwrap();
    db::init_schema(&conn).unwrap();
    conn.pragma_update(None, "journal_mode", "WAL").unwrap();
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    db::add_scan_root(&conn, root.to_str().unwrap()).unwrap();
    let main = fs::read(&db_path).unwrap();
    let wal = fs::read(sqlite_sidecar_path(&db_path, "-wal")).unwrap();
    let shm = fs::read(sqlite_sidecar_path(&db_path, "-shm")).unwrap();
    drop(conn);
    assert!(!wal.is_empty(), "the root is in the log");
    let manifest = serde_json::to_vec(&manifest(&[root.to_str().unwrap()])).unwrap();
    let archive = dir.join("wal-bundle.zip");
    write_zip(
        &archive,
        &[
            ("manifest.json", &manifest),
            ("media.db", &main),
            ("media.db-wal", &wal),
            ("media.db-shm", &shm),
        ],
    );
    archive
}

#[test]
fn a_bundle_with_wal_and_shm_entries_inspects_and_restores_the_logged_rows() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("media");
    fs::create_dir_all(&root).unwrap();
    let root_text = root.to_string_lossy().into_owned();
    let archive = bundle_with_root_in_the_wal(tmp.path(), &root);
    let (db_path, thumbs_dir) = profile(&tmp.path().join("profile"));
    let state = app_state_at(&db_path, &thumbs_dir, 1);

    let inspection = inspect_db_bundle(archive.to_string_lossy().into_owned(), &state).unwrap();
    assert_eq!(inspection.roots, vec![root_text.clone()]);

    let summary = import_db_bundle(
        archive.to_string_lossy().into_owned(),
        Vec::new(),
        &state,
        &state.database.maintenance().unwrap(),
    )
    .unwrap();
    assert_eq!(
        (summary.restored_files, summary.restored_thumbnails),
        (3, 0)
    );
    drop(state);
    let conn = db::open_connection(&db_path).unwrap();
    assert_eq!(db::list_scan_roots(&conn).unwrap(), vec![root_text]);
}
