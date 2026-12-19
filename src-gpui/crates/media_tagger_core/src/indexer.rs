use std::{
    cell::Cell,
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use crate::models::NewAsset;

#[derive(Debug)]
pub struct IndexedItem {
    pub asset: NewAsset,
    pub fingerprint_mtime_ns: i64,
    /// Whether a picture of kind `image` is animated (ADR 0067): read from the header
    /// of a PNG or a WebP, `false` for the other formats of the kind, `None` for
    /// `gif` and `video` and for a header that could not be read (optional metadata,
    /// like the dimensions: neither a failure nor a partial root).
    pub is_animated: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
pub struct FileFingerprint {
    pub size_bytes: i64,
    pub modified_at: i64,
    pub modified_at_ns: i64,
}

#[derive(Debug)]
pub struct IndexResult {
    pub item: Option<IndexedItem>,
    pub failed: usize,
    /// Why the file could not be indexed, for the scan warning log.
    pub warning: Option<String>,
}

/// At most this many warnings are written to stderr for one scan root; the
/// rest are only counted, then summarized once when the root finishes.
pub const MAX_LOGGED_SCAN_WARNINGS: usize = 20;

/// Non-blocking per-file scan warnings on stderr, capped per root so a folder
/// with many bad entries cannot flood the log. Logging never decides whether a
/// root is complete; the callers' counters do. Counters are cells so discovery
/// and its visitor can share one log for the same root.
#[derive(Debug, Default)]
pub struct ScanWarningLog {
    logged: Cell<usize>,
    suppressed: Cell<usize>,
}

impl ScanWarningLog {
    pub fn warn(&self, message: impl FnOnce() -> String) {
        if self.logged.get() < MAX_LOGGED_SCAN_WARNINGS {
            self.logged.set(self.logged.get() + 1);
            eprintln!("[scan] warning: {}", message());
        } else {
            self.suppressed.set(self.suppressed.get() + 1);
        }
    }

    /// Summarizes the warnings past the cap and resets the log for the next root.
    pub fn finish_root(&self, root: &str) {
        let suppressed = self.suppressed.replace(0);
        if suppressed > 0 {
            eprintln!("[scan] warning: {suppressed} more warning(s) under {root} were not shown");
        }
        self.logged.set(0);
    }

    #[cfg(test)]
    pub fn counts(&self) -> (usize, usize) {
        (self.logged.get(), self.suppressed.get())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoveryCompleteness {
    Complete,
    Partial,
}

#[derive(Debug, Clone, Copy)]
pub struct DiscoveryReport {
    pub discovered: usize,
    pub traversal_errors: usize,
    /// Supported files skipped because their path is not valid UTF-8. Asset
    /// paths are stored as UTF-8 text, so no row can exist for such a file and
    /// skipping it does not make the root partial.
    pub non_utf8_skipped: usize,
    pub completeness: DiscoveryCompleteness,
}

impl DiscoveryReport {
    pub fn is_complete(self) -> bool {
        self.completeness == DiscoveryCompleteness::Complete
    }
}

#[cfg(test)]
pub fn collect_supported_files(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let _ = visit_supported_files(folder, &ScanWarningLog::default(), |path, kind| {
        files.push((path, kind));
        Ok(())
    });
    files
}

pub fn visit_supported_files(
    folder: &Path,
    warnings: &ScanWarningLog,
    mut visitor: impl FnMut(PathBuf, String) -> anyhow::Result<()>,
) -> anyhow::Result<DiscoveryReport> {
    let mut discovered = 0usize;
    let mut traversal_errors = 0usize;
    let mut non_utf8_skipped = 0usize;
    for entry in walkdir::WalkDir::new(folder).follow_links(false) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                traversal_errors += 1;
                warnings.warn(|| format!("cannot read a folder entry: {error}"));
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let Some(kind) = detect_kind(entry.path()) else {
            continue;
        };
        if entry.path().to_str().is_none() {
            non_utf8_skipped += 1;
            warnings.warn(|| {
                format!(
                    "skipped a media file whose path is not valid UTF-8: {}",
                    entry.path().display()
                )
            });
            continue;
        }
        visitor(entry.into_path(), kind.to_string())?;
        discovered += 1;
    }
    Ok(DiscoveryReport {
        discovered,
        traversal_errors,
        non_utf8_skipped,
        completeness: if traversal_errors == 0 {
            DiscoveryCompleteness::Complete
        } else {
            DiscoveryCompleteness::Partial
        },
    })
}

pub fn scan_one(path: PathBuf, kind: String, ffmpeg_path: &Path) -> IndexResult {
    let result = read_file_fingerprint(&path)
        .and_then(|fingerprint| build_asset(&path, &kind, ffmpeg_path, fingerprint));
    index_result(&path, result)
}

pub fn scan_one_with_fingerprint(
    path: PathBuf,
    kind: String,
    ffmpeg_path: &Path,
    fingerprint: FileFingerprint,
) -> IndexResult {
    let result = build_asset(&path, &kind, ffmpeg_path, fingerprint);
    index_result(&path, result)
}

fn index_result(path: &Path, result: anyhow::Result<IndexedItem>) -> IndexResult {
    match result {
        Ok(item) => IndexResult {
            item: Some(item),
            failed: 0,
            warning: None,
        },
        Err(error) => IndexResult {
            item: None,
            failed: 1,
            warning: Some(format!("cannot index {}: {error}", path.display())),
        },
    }
}

fn build_asset(
    path: &Path,
    kind: &str,
    ffmpeg_path: &Path,
    fingerprint: FileFingerprint,
) -> anyhow::Result<IndexedItem> {
    let path = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("the path is not valid UTF-8"))?
        .to_string();
    let filesystem_path = Path::new(&path);
    let mut width = None;
    let mut height = None;
    let mut duration_ms = None;
    let is_animated = (kind == "image")
        .then(|| animation_flag(filesystem_path))
        .flatten();

    if kind == "image" || kind == "gif" {
        if let Some((w, h)) = read_image_dimensions(filesystem_path) {
            width = Some(w as i64);
            height = Some(h as i64);
        }
    } else if kind == "video" {
        duration_ms = crate::thumbs::probe_video_duration_ms(ffmpeg_path, filesystem_path);
    }

    Ok(IndexedItem {
        asset: NewAsset {
            path,
            kind: kind.to_string(),
            size_bytes: fingerprint.size_bytes,
            modified_at: fingerprint.modified_at,
            width,
            height,
            duration_ms,
            thumb_path: None,
        },
        fingerprint_mtime_ns: fingerprint.modified_at_ns,
        is_animated,
    })
}

/// Reads the raw stored `(width, height)` of an image or GIF from its header
/// without decoding pixels or applying EXIF orientation.
///
/// JPEGs go through `jpeg_decoder::Decoder::read_info` on a buffered stream so
/// only header markers before the scan payload are read, avoiding `image`'s
/// `zune-jpeg` decoder reading the entire file into memory first. Other
/// supported formats already read headers only via `image::ImageReader`.
fn read_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let file = fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let head = reader.fill_buf().ok()?;
    if head.len() >= 3 && head[..3] == [0xFF, 0xD8, 0xFF] {
        let mut decoder = jpeg_decoder::Decoder::new(reader);
        decoder.read_info().ok()?;
        let info = decoder.info()?;
        let (w, h) = (u32::from(info.width), u32::from(info.height));
        return (w > 0 && h > 0).then_some((w, h));
    }
    image::ImageReader::new(reader)
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Whether the picture of kind `image` at `path` is animated: only a PNG or a WebP
/// may be, told by its header (`media_header::read_is_animated`); `None` when the
/// header cannot be read.
pub fn animation_flag(path: &Path) -> Option<bool> {
    if !may_be_animated(path) {
        return Some(false);
    }
    let mut file = fs::File::open(path).ok()?;
    crate::media_header::read_is_animated(&mut file).ok()
}

/// Whether a picture of kind `image` at `path` may be animated: a PNG or a WebP, by
/// its extension as [`detect_kind`] tells kinds.
pub fn may_be_animated(path: &Path) -> bool {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .is_some_and(|extension| extension == "png" || extension == "webp")
}

pub fn read_file_fingerprint(path: &Path) -> anyhow::Result<FileFingerprint> {
    let metadata = fs::metadata(path)?;
    let modified = metadata
        .modified()?
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Ok(FileFingerprint {
        size_bytes: metadata.len() as i64,
        modified_at: modified.as_secs() as i64,
        modified_at_ns: modified.as_nanos().min(i64::MAX as u128) as i64,
    })
}

pub fn detect_kind(path: &Path) -> Option<&'static str> {
    let extension = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())?;

    match extension.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "bmp" => Some("image"),
        "gif" => Some("gif"),
        "mp4" | "mkv" | "webm" | "mov" | "avi" => Some("video"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use tempfile::tempdir;

    use super::{
        animation_flag, collect_supported_files, detect_kind, scan_one, scan_one_with_fingerprint,
        visit_supported_files, DiscoveryCompleteness, FileFingerprint, IndexedItem, ScanWarningLog,
        MAX_LOGGED_SCAN_WARNINGS,
    };

    #[test]
    fn detect_kind_matches_supported_extensions_case_insensitively() {
        assert_eq!(detect_kind(Path::new("a.JPEG")), Some("image"));
        assert_eq!(detect_kind(Path::new("a.GiF")), Some("gif"));
        assert_eq!(detect_kind(Path::new("a.MP4")), Some("video"));
        assert_eq!(detect_kind(Path::new("a.txt")), None);
    }

    #[test]
    fn collect_supported_files_returns_only_supported_media_extensions() {
        let tmp = tempdir().expect("tempdir");
        let root = tmp.path();
        let nested = root.join("nested");
        fs::create_dir_all(&nested).expect("create nested");

        fs::write(root.join("a.jpg"), b"a").expect("write a.jpg");
        fs::write(root.join("b.GIF"), b"b").expect("write b.GIF");
        fs::write(root.join("c.mp4"), b"c").expect("write c.mp4");
        fs::write(root.join("d.txt"), b"d").expect("write d.txt");
        fs::write(nested.join("e.webp"), b"e").expect("write e.webp");

        let mut discovered = collect_supported_files(root)
            .into_iter()
            .map(|(path, kind)| {
                (
                    path.file_name()
                        .expect("file name")
                        .to_string_lossy()
                        .to_string(),
                    kind,
                )
            })
            .collect::<Vec<_>>();
        discovered.sort_by(|left, right| left.0.cmp(&right.0));

        assert_eq!(
            discovered,
            vec![
                ("a.jpg".to_string(), "image".to_string()),
                ("b.GIF".to_string(), "gif".to_string()),
                ("c.mp4".to_string(), "video".to_string()),
                ("e.webp".to_string(), "image".to_string())
            ]
        );
    }

    #[test]
    fn scan_one_returns_item_for_existing_file_and_failure_for_missing_file() {
        let tmp = tempdir().expect("tempdir");
        let existing = tmp.path().join("photo.jpg");
        fs::write(&existing, b"not-an-image").expect("write existing file");

        let success = scan_one(existing.clone(), "image".to_string(), Path::new("ffmpeg"));
        assert_eq!(success.failed, 0);
        let item = success.item.expect("indexed item");
        assert_eq!(item.asset.path, existing.to_string_lossy().to_string());
        assert_eq!(item.asset.kind, "image");
        assert!(item.asset.size_bytes > 0);

        let missing = tmp.path().join("missing.jpg");
        let failure = scan_one(missing, "image".to_string(), Path::new("ffmpeg"));
        assert_eq!(failure.failed, 1);
        assert!(failure.item.is_none());
        let warning = failure.warning.expect("failure warning");
        assert!(warning.contains("missing.jpg"), "{warning}");
        assert!(success.warning.is_none());
    }

    #[cfg(unix)]
    fn non_utf8_name(prefix: &[u8], suffix: &[u8]) -> std::ffi::OsString {
        use std::os::unix::ffi::OsStringExt;
        // 0xE9 is Latin-1 "e acute", an invalid UTF-8 byte on its own.
        let mut bytes = prefix.to_vec();
        bytes.push(0xE9);
        bytes.extend_from_slice(suffix);
        std::ffi::OsString::from_vec(bytes)
    }

    #[cfg(unix)]
    #[test]
    fn discovery_skips_non_utf8_media_paths_without_making_the_root_partial() {
        let tmp = tempdir().expect("tempdir");
        let root = tmp.path();
        fs::write(root.join("kept.jpg"), b"a").expect("write kept.jpg");
        fs::write(root.join(non_utf8_name(b"caf", b".jpg")), b"b").expect("write non-UTF-8 file");
        // Every file below a non-UTF-8 folder has a non-UTF-8 path too.
        let folder = root.join(non_utf8_name(b"alb", b"um"));
        fs::create_dir_all(&folder).expect("create non-UTF-8 folder");
        fs::write(folder.join("inside.png"), b"c").expect("write file in non-UTF-8 folder");
        // Unsupported files are invisible, not skipped.
        fs::write(root.join(non_utf8_name(b"notes", b".txt")), b"d").expect("write text file");

        let warnings = ScanWarningLog::default();
        let mut visited = Vec::new();
        let report = visit_supported_files(root, &warnings, |path, kind| {
            visited.push((path, kind));
            Ok(())
        })
        .expect("discovery");

        assert_eq!(visited, vec![(root.join("kept.jpg"), "image".to_string())]);
        assert_eq!(report.discovered, 1);
        assert_eq!(report.non_utf8_skipped, 2);
        assert_eq!(report.traversal_errors, 0);
        assert_eq!(report.completeness, DiscoveryCompleteness::Complete);
        assert_eq!(warnings.counts(), (2, 0));
    }

    #[cfg(unix)]
    #[test]
    fn indexing_a_non_utf8_path_fails_with_a_warning() {
        let tmp = tempdir().expect("tempdir");
        let path = tmp.path().join(non_utf8_name(b"caf", b".jpg"));
        fs::write(&path, b"a").expect("write non-UTF-8 file");
        let result = scan_one_with_fingerprint(
            path,
            "image".to_string(),
            Path::new("ffmpeg"),
            FileFingerprint {
                size_bytes: 1,
                modified_at: 1,
                modified_at_ns: 1,
            },
        );
        assert_eq!(result.failed, 1);
        assert!(result.item.is_none());
        let warning = result.warning.expect("warning");
        assert!(warning.contains("not valid UTF-8"), "{warning}");
    }

    #[test]
    fn scan_warning_log_caps_lines_per_root_and_resets_after_the_root() {
        let warnings = ScanWarningLog::default();
        let mut built = 0;
        for _ in 0..MAX_LOGGED_SCAN_WARNINGS + 5 {
            warnings.warn(|| {
                built += 1;
                "synthetic warning".to_string()
            });
        }
        // Suppressed warnings do not even format their message.
        assert_eq!(built, MAX_LOGGED_SCAN_WARNINGS);
        assert_eq!(warnings.counts(), (MAX_LOGGED_SCAN_WARNINGS, 5));
        warnings.finish_root("/synthetic/root");
        assert_eq!(warnings.counts(), (0, 0));
        warnings.warn(|| "next root".to_string());
        assert_eq!(warnings.counts(), (1, 0));
    }

    fn write_png(path: &Path, width: u32, height: u32) {
        image::RgbImage::new(width, height)
            .save(path)
            .expect("write png");
    }

    fn png_chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut checked = name.to_vec();
        checked.extend_from_slice(data);
        let mut crc = !0u32;
        for byte in &checked {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
        chunk.extend(checked);
        chunk.extend_from_slice(&(!crc).to_be_bytes());
        chunk
    }

    /// Writes an APNG: a PNG of `width` x `height` with an `acTL` chunk of two frames
    /// right after its header chunk.
    fn write_apng(path: &Path, width: u32, height: u32) {
        write_png(path, width, height);
        let mut bytes = fs::read(path).expect("read png");
        // The signature and the 25 bytes of the IHDR chunk come first.
        let mut control = 2u32.to_be_bytes().to_vec();
        control.extend_from_slice(&0u32.to_be_bytes());
        let tail = bytes.split_off(8 + 25);
        bytes.extend(png_chunk(b"acTL", &control));
        bytes.extend(tail);
        fs::write(path, bytes).expect("write apng");
    }

    fn indexed(path: &Path, kind: &str, ffmpeg: &Path) -> IndexedItem {
        let result = scan_one(path.to_path_buf(), kind.to_string(), ffmpeg);
        assert_eq!(result.failed, 0, "{:?}", result.warning);
        result.item.expect("indexed item")
    }

    #[test]
    fn a_png_is_indexed_with_its_dimensions_and_marked_still() {
        let tmp = tempdir().expect("tempdir");
        let path = tmp.path().join("still.png");
        write_png(&path, 3, 2);

        let item = indexed(&path, "image", Path::new("ffmpeg"));

        assert_eq!((item.asset.width, item.asset.height), (Some(3), Some(2)));
        assert_eq!(item.asset.duration_ms, None);
        assert_eq!(item.is_animated, Some(false));
    }

    #[test]
    fn an_apng_is_indexed_with_its_dimensions_and_marked_animated() {
        let tmp = tempdir().expect("tempdir");
        let path = tmp.path().join("moving.png");
        write_apng(&path, 3, 2);

        let item = indexed(&path, "image", Path::new("ffmpeg"));

        assert_eq!((item.asset.width, item.asset.height), (Some(3), Some(2)));
        assert_eq!(item.is_animated, Some(true));
    }

    #[test]
    fn a_gif_is_indexed_with_its_dimensions_and_no_animation_flag() {
        let tmp = tempdir().expect("tempdir");
        let path = tmp.path().join("loop.gif");
        image::RgbaImage::new(3, 2).save(&path).expect("write gif");

        let item = indexed(&path, "gif", Path::new("ffmpeg"));

        assert_eq!((item.asset.width, item.asset.height), (Some(3), Some(2)));
        assert_eq!(item.asset.duration_ms, None);
        assert_eq!(item.is_animated, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_video_is_indexed_with_its_duration_and_no_dimensions() {
        let ffmpeg = Path::new("/usr/bin/ffmpeg");
        if !ffmpeg.is_file() {
            return;
        }
        let tmp = tempdir().expect("tempdir");
        let video = tmp.path().join("sample.mp4");
        let status = std::process::Command::new(ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=64x64:d=0.5",
                "-c:v",
                "mpeg4",
                "-pix_fmt",
                "yuv420p",
                "-y",
            ])
            .arg(&video)
            .status()
            .expect("generate video fixture");
        assert!(status.success());

        let item = indexed(&video, "video", ffmpeg);

        assert!(item.asset.duration_ms.is_some_and(|duration| duration > 0));
        assert_eq!((item.asset.width, item.asset.height), (None, None));
        assert_eq!(item.is_animated, None);
    }

    #[test]
    fn only_a_png_or_a_webp_is_read_for_animation() {
        let tmp = tempdir().expect("tempdir");
        // Not read at all: a format that cannot be animated is still, even unreadable.
        assert_eq!(animation_flag(&tmp.path().join("missing.jpg")), Some(false));
        // A PNG or a WebP is told by its header, and unreadable without one.
        assert_eq!(animation_flag(&tmp.path().join("missing.png")), None);
        assert_eq!(animation_flag(&tmp.path().join("missing.WEBP")), None);

        let apng_named_jpg = tmp.path().join("moving.jpg");
        write_apng(&apng_named_jpg, 2, 2);
        assert_eq!(animation_flag(&apng_named_jpg), Some(false));
    }

    fn write_jpeg(path: &Path, width: u32, height: u32) {
        let img = image::RgbImage::new(width, height);
        let mut out = fs::File::create(path).expect("create jpeg");
        image::codecs::jpeg::JpegEncoder::new(&mut out)
            .encode(&img, width, height, image::ExtendedColorType::Rgb8)
            .expect("encode jpeg");
    }

    /// Minimal APP1 Exif segment carrying Orientation = 6 (Rotate90).
    fn exif_orientation_6_app1() -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(b"Exif\0\0");
        // Little-endian TIFF header ("II", 42, IFD0 offset 8).
        payload.extend_from_slice(b"II");
        payload.extend_from_slice(&42u16.to_le_bytes());
        payload.extend_from_slice(&8u32.to_le_bytes());
        // IFD0: 1 entry -> Orientation tag (0x0112), SHORT (3), count 1, value 6.
        payload.extend_from_slice(&1u16.to_le_bytes());
        payload.extend_from_slice(&0x0112u16.to_le_bytes());
        payload.extend_from_slice(&3u16.to_le_bytes());
        payload.extend_from_slice(&1u32.to_le_bytes());
        payload.extend_from_slice(&6u16.to_le_bytes());
        payload.extend_from_slice(&0u16.to_le_bytes());
        payload.extend_from_slice(&0u32.to_le_bytes());

        let mut segment = vec![0xFF, 0xE1];
        segment.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        segment.extend_from_slice(&payload);
        segment
    }

    #[test]
    fn jpeg_dimensions_cover_baseline_progressive_exif_raw_and_corrupt_headers() {
        let tmp = tempdir().expect("tempdir");

        // 1. Standard baseline JPEG (SOF0).
        let baseline = tmp.path().join("baseline.jpg");
        write_jpeg(&baseline, 13, 7);
        let item = indexed(&baseline, "image", Path::new("ffmpeg"));
        assert_eq!((item.asset.width, item.asset.height), (Some(13), Some(7)));

        // 2. EXIF APP1 Orientation=6 (Rotate90) keeps raw unrotated dimensions.
        let rotated = tmp.path().join("rotated.jpeg");
        let raw = fs::read(&baseline).expect("read baseline");
        let mut with_exif = Vec::with_capacity(raw.len() + 64);
        with_exif.extend_from_slice(&raw[..2]); // SOI
        with_exif.extend_from_slice(&exif_orientation_6_app1());
        with_exif.extend_from_slice(&raw[2..]);
        fs::write(&rotated, with_exif).expect("write rotated jpeg");
        assert_eq!(
            crate::thumbs::image_orientation(&rotated).expect("exif orientation"),
            image::metadata::Orientation::Rotate90
        );
        let item = indexed(&rotated, "image", Path::new("ffmpeg"));
        assert_eq!((item.asset.width, item.asset.height), (Some(13), Some(7)));

        // 3. Progressive JPEG (SOF2).
        let progressive = tmp.path().join("progressive.jpg");
        let sof2: &[u8] = &[
            0xFF, 0xD8, // SOI
            0xFF, 0xC2, 0x00, 0x0B, 0x08, 0x00, 0x11, 0x00, 0x1D, 0x01, 0x01, 0x11,
            0x00, // SOF2: 29x17
            0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, // SOS
            0xFF, 0xD9, // EOI
        ];
        fs::write(&progressive, sof2).expect("write progressive jpeg");
        let item = indexed(&progressive, "image", Path::new("ffmpeg"));
        assert_eq!((item.asset.width, item.asset.height), (Some(29), Some(17)));

        // 4. Truncated / corrupt JPEGs leave dimensions absent without failing indexing.
        for (name, bytes) in [
            ("truncated_sof.jpg", &[0xFFu8, 0xD8, 0xFF, 0xC0, 0x00][..]),
            (
                "no_sof.jpg",
                &[0xFFu8, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00][..],
            ),
        ] {
            let corrupt = tmp.path().join(name);
            fs::write(&corrupt, bytes).expect("write corrupt jpeg");
            let item = indexed(&corrupt, "image", Path::new("ffmpeg"));
            assert_eq!(
                (item.asset.width, item.asset.height),
                (None, None),
                "{name}"
            );
        }

        // 5. Other supported still formats (BMP, WebP) still read header dimensions.
        let bmp = tmp.path().join("sample.bmp");
        image::RgbImage::new(5, 4).save(&bmp).expect("write bmp");
        let item = indexed(&bmp, "image", Path::new("ffmpeg"));
        assert_eq!((item.asset.width, item.asset.height), (Some(5), Some(4)));

        let webp = tmp.path().join("sample.webp");
        image::RgbImage::new(6, 9).save(&webp).expect("write webp");
        let item = indexed(&webp, "image", Path::new("ffmpeg"));
        assert_eq!((item.asset.width, item.asset.height), (Some(6), Some(9)));
    }
}
