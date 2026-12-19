//! Tag-definition use cases (tags v2, stage 2): the tags of the vocabulary with their
//! definition, the tags page, icons, meta-tags and categories, and renaming, merging and
//! deleting a tag. Called by the client's `CoreBackend`.
//!
//! Locking: definition writes (style, category, icon, meta-tags, categories) take no
//! workflow lock; they are interactive and use the user write connection, like a tag
//! write. Renaming, merging and deleting a tag rewrite the assignments of one tag across
//! the library in one immediate transaction that can hold SQLite's write lock for
//! seconds (about 2–3 s per million assignments). They take the scan lock and the
//! exclusive thumbnail lock first (`with_scan_and_thumb_lock`, in the order of
//! `app/locks.rs`, inside the blocking task), so a scan and every thumbnail section
//! wait on those locks instead of running into SQLite's 5 s busy timeout behind the
//! transaction; their operation permit keeps the maintenance gate (backup, restore)
//! out as well. The client runs them as settings operations inside the library's
//! mutation barrier (`docs/subsystems/settings-operations.md`, "Tag rename, merge and
//! delete"). Refusals are `models::tag_errors` texts.

use std::{fs, io::Read, sync::Arc};

use crate::{
    app::{locks::with_scan_and_thumb_lock, state::AppState},
    db,
    error::{AppError, AppResult},
    models::{
        tag_errors, DeleteTagSummary, RenameTagSummary, SetTagMetaTagsSummary, TagCategory,
        TagCategoryFilter, TagCategoryMove, TagDefinitionPage, TagDefinitionRow, TagIcon, TagInfo,
        TagLinks,
    },
    services::db_pool::DatabaseRuntime,
    utils::tags::normalize_and_validate_tags,
};

pub use crate::services::tag_icon::{
    encode_tag_icon, MAX_TAG_ICON_SOURCE_BYTES, MAX_TAG_ICON_SOURCE_PIXELS,
};
/// The most icons one `get_tag_icons` call returns.
pub const MAX_TAG_ICON_BATCH: usize = 256;
/// The most meta-tags one tag can have.
pub const MAX_META_TAGS: usize = 256;

fn refused(text: &str) -> AppError {
    AppError::Message(text.to_string())
}

pub fn list_tag_definitions_service(
    database: &Arc<DatabaseRuntime>,
    query: &str,
    category: TagCategoryFilter,
    offset: i64,
    limit: i64,
) -> AppResult<TagDefinitionPage> {
    let conn = database.admit()?.connection()?;
    Ok(db::list_tag_definitions(
        &conn, query, category, offset, limit,
    )?)
}

pub fn get_tag_definition_service(
    database: &Arc<DatabaseRuntime>,
    tag_id: i64,
) -> AppResult<Option<TagDefinitionRow>> {
    let conn = database.admit()?.connection()?;
    Ok(db::get_tag_definition(&conn, tag_id)?)
}

/// The row of the tag named `name`, or `None` (the rename's merge confirmation).
pub fn find_tag_definition_service(
    database: &Arc<DatabaseRuntime>,
    name: &str,
) -> AppResult<Option<TagDefinitionRow>> {
    let conn = database.admit()?.connection()?;
    Ok(db::find_tag_definition(&conn, name)?)
}

pub fn get_tag_links_service(database: &Arc<DatabaseRuntime>, tag_id: i64) -> AppResult<TagLinks> {
    let conn = database.admit()?.connection()?;
    Ok(db::get_tag_links(&conn, tag_id)?)
}

pub fn create_tag_service(
    database: &Arc<DatabaseRuntime>,
    name: &str,
    category_id: Option<i64>,
) -> AppResult<TagInfo> {
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::create_tag(&mut conn, name, category_id)?)
}

pub fn update_tag_style_service(
    database: &Arc<DatabaseRuntime>,
    tag_id: i64,
    text_color: Option<u32>,
    bg_color: Option<u32>,
) -> AppResult<TagInfo> {
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::update_tag_style(
        &mut conn, tag_id, text_color, bg_color,
    )?)
}

pub fn set_tag_category_service(
    database: &Arc<DatabaseRuntime>,
    tag_id: i64,
    category_id: Option<i64>,
) -> AppResult<TagInfo> {
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::set_tag_category(&mut conn, tag_id, category_id)?)
}

/// Makes the icon of a tag from the picture at `path` ([`encode_tag_icon`]) and stores
/// it with a new version. The picture is read and decoded before a connection is taken.
pub fn set_tag_icon_service(
    database: &Arc<DatabaseRuntime>,
    tag_id: i64,
    path: &str,
) -> AppResult<TagInfo> {
    let png = encode_tag_icon(&read_icon_source(path)?)?;
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::set_tag_icon(&mut conn, tag_id, &png)?)
}

/// Makes the icon of a tag from the bytes of a picture (one pasted from the clipboard)
/// and stores it with a new version, like [`set_tag_icon_service`]: more than
/// [`MAX_TAG_ICON_SOURCE_BYTES`] is refused before anything is decoded, and the picture
/// is decoded before a connection is taken.
pub fn set_tag_icon_bytes_service(
    database: &Arc<DatabaseRuntime>,
    tag_id: i64,
    bytes: &[u8],
) -> AppResult<TagInfo> {
    let png = encode_tag_icon(check_icon_source_bytes(bytes)?)?;
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::set_tag_icon(&mut conn, tag_id, &png)?)
}

/// The bytes of a picture an icon is made from, refused over the size limit of a file.
fn check_icon_source_bytes(bytes: &[u8]) -> AppResult<&[u8]> {
    if bytes.len() as u64 > MAX_TAG_ICON_SOURCE_BYTES {
        return Err(refused(tag_errors::ICON_FILE_TOO_LARGE));
    }
    Ok(bytes)
}

pub fn clear_tag_icon_service(database: &Arc<DatabaseRuntime>, tag_id: i64) -> AppResult<TagInfo> {
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::clear_tag_icon(&mut conn, tag_id)?)
}

/// The icons of at most [`MAX_TAG_ICON_BATCH`] tags.
pub fn get_tag_icons_service(
    database: &Arc<DatabaseRuntime>,
    tag_ids: &[i64],
) -> AppResult<Vec<TagIcon>> {
    if tag_ids.len() > MAX_TAG_ICON_BATCH {
        return Err(refused(tag_errors::ICON_BATCH_TOO_LARGE));
    }
    let conn = database.admit()?.connection()?;
    Ok(db::get_tag_icons(&conn, tag_ids)?)
}

/// Replaces the meta-tags of a tag with the tags named `names` (the tag rule of
/// `utils/tags.rs`; a new name creates a defined tag).
pub fn set_tag_meta_tags_service(
    database: &Arc<DatabaseRuntime>,
    tag_id: i64,
    names: Vec<String>,
) -> AppResult<SetTagMetaTagsSummary> {
    let names = normalize_and_validate_tags(names)?;
    if names.len() > MAX_META_TAGS {
        return Err(format!("A tag can have at most {MAX_META_TAGS} meta-tags").into());
    }
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::set_tag_meta_tags(&mut conn, tag_id, &names)?)
}

pub fn list_all_tags_service(database: &Arc<DatabaseRuntime>) -> AppResult<Vec<TagInfo>> {
    let conn = database.admit()?.connection()?;
    Ok(db::list_all_tags(&conn)?)
}

pub fn list_tag_categories_service(database: &Arc<DatabaseRuntime>) -> AppResult<Vec<TagCategory>> {
    let conn = database.admit()?.connection()?;
    Ok(db::list_tag_categories(&conn)?)
}

pub fn create_tag_category_service(
    database: &Arc<DatabaseRuntime>,
    name: &str,
    text_color: Option<u32>,
    bg_color: Option<u32>,
) -> AppResult<TagCategory> {
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::create_tag_category(
        &mut conn, name, text_color, bg_color,
    )?)
}

pub fn update_tag_category_service(
    database: &Arc<DatabaseRuntime>,
    id: i64,
    name: &str,
    text_color: Option<u32>,
    bg_color: Option<u32>,
) -> AppResult<TagCategory> {
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::update_tag_category(
        &mut conn, id, name, text_color, bg_color,
    )?)
}

pub fn delete_tag_category_service(database: &Arc<DatabaseRuntime>, id: i64) -> AppResult<usize> {
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::delete_tag_category(&mut conn, id)?)
}

pub fn move_tag_category_service(
    database: &Arc<DatabaseRuntime>,
    id: i64,
    direction: TagCategoryMove,
) -> AppResult<Vec<TagCategory>> {
    let mut conn = database.admit()?.user_write_connection()?;
    Ok(db::move_tag_category(&mut conn, id, direction)?)
}

/// Renames a tag, merging it into the tag that already has the name. Waits for a
/// running scan and for the thumbnail sections that run (see the module's locking).
pub fn rename_tag_service(
    state: &AppState,
    tag_id: i64,
    new_name: &str,
) -> AppResult<RenameTagSummary> {
    with_scan_and_thumb_lock(state, |permit| {
        let mut conn = permit.connection()?;
        Ok(db::rename_tag(&mut conn, tag_id, new_name)?)
    })
}

/// Removes a tag from every asset and deletes its definition. Locks as
/// [`rename_tag_service`] does.
pub fn delete_tag_service(state: &AppState, tag_id: i64) -> AppResult<DeleteTagSummary> {
    with_scan_and_thumb_lock(state, |permit| {
        let mut conn = permit.connection()?;
        Ok(db::delete_tag(&mut conn, tag_id)?)
    })
}

/// The bytes of the picture at `path`: a regular file of at most
/// [`MAX_TAG_ICON_SOURCE_BYTES`].
///
/// The path is used as given (a name from a file dialog may start or end with a space);
/// only a blank one is refused. A FIFO or a device would block the executor thread in
/// `open`, so the kind is checked before the file is opened (`metadata` follows
/// symbolic links) and the open itself never waits (`O_NONBLOCK`, which a regular file
/// ignores), for a path swapped between the two calls.
fn read_icon_source(path: &str) -> AppResult<Vec<u8>> {
    use std::os::unix::fs::OpenOptionsExt;

    let unreadable = || refused(tag_errors::ICON_UNREADABLE);
    if path.trim().is_empty() || !fs::metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(unreadable());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| unreadable())?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(refused(tag_errors::ICON_UNREADABLE));
    }
    if metadata.len() > MAX_TAG_ICON_SOURCE_BYTES {
        return Err(refused(tag_errors::ICON_FILE_TOO_LARGE));
    }
    let mut bytes = Vec::new();
    // The limit holds also for a file that grew after its metadata was read.
    file.take(MAX_TAG_ICON_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_TAG_ICON_SOURCE_BYTES {
        return Err(refused(tag_errors::ICON_FILE_TOO_LARGE));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{DynamicImage, GenericImageView, ImageFormat, Rgba, RgbaImage};

    use super::*;
    use crate::models::TAG_ICON_SIZE;

    /// A picture whose left, middle and right thirds are red, green and blue.
    fn thirds(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_fn(width, height, |x, _| {
            match x * 3 / width {
                0 => Rgba([255, 0, 0, 255]),
                1 => Rgba([0, 255, 0, 128]),
                _ => Rgba([0, 0, 255, 255]),
            }
        }))
    }

    fn encoded(picture: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        let picture = match format {
            ImageFormat::Jpeg => DynamicImage::ImageRgb8(picture.to_rgb8()),
            _ => picture.clone(),
        };
        picture.write_to(&mut bytes, format).expect("encode");
        bytes.into_inner()
    }

    fn icon(bytes: &[u8]) -> DynamicImage {
        let png = encode_tag_icon(bytes).expect("an icon");
        assert!(png.len() <= db::MAX_TAG_ICON_BYTES);
        assert_eq!(image::guess_format(&png).expect("format"), ImageFormat::Png);
        image::load_from_memory(&png).expect("decode the icon")
    }

    fn refusal(result: AppResult<Vec<u8>>) -> String {
        result.expect_err("refused").to_string()
    }

    #[test]
    fn an_icon_is_the_centred_square_scaled_to_32_with_alpha() {
        for format in [ImageFormat::Png, ImageFormat::WebP, ImageFormat::Gif] {
            let icon = icon(&encoded(&thirds(300, 100), format));
            assert_eq!(
                icon.dimensions(),
                (TAG_ICON_SIZE, TAG_ICON_SIZE),
                "{format:?}"
            );
            assert!(icon.color().has_alpha(), "{format:?}");
            // The square of a wide picture is its middle third: green everywhere.
            for (x, y) in [(0, 0), (16, 16), (31, 31)] {
                let Rgba([red, green, blue, _]) = icon.get_pixel(x, y);
                assert!(green > 200 && red < 40 && blue < 40, "{format:?} {x},{y}");
            }
        }
        // PNG keeps the transparency of the middle third.
        let Rgba([_, _, _, alpha]) =
            icon(&encoded(&thirds(300, 100), ImageFormat::Png)).get_pixel(16, 16);
        assert!((120..=136).contains(&alpha), "{alpha}");

        let tall = icon(&encoded(&thirds(90, 400), ImageFormat::Jpeg));
        assert_eq!(tall.dimensions(), (TAG_ICON_SIZE, TAG_ICON_SIZE));
        let Rgba([red, _, blue, _]) = tall.get_pixel(1, 16);
        assert!(red > 200 && blue < 60, "the left edge stays red");
    }

    #[test]
    fn a_tall_picture_is_cut_at_its_vertical_centre() {
        // Top, middle and bottom thirds are red, green and blue.
        let bands =
            DynamicImage::ImageRgba8(RgbaImage::from_fn(100, 300, |_, y| match y * 3 / 300 {
                0 => Rgba([255, 0, 0, 255]),
                1 => Rgba([0, 255, 0, 255]),
                _ => Rgba([0, 0, 255, 255]),
            }));
        let icon = icon(&encoded(&bands, ImageFormat::Png));
        for (x, y) in [(16, 0), (16, 16), (16, 31), (0, 0), (31, 31)] {
            let Rgba([red, green, blue, _]) = icon.get_pixel(x, y);
            assert!(green > 200 && red < 40 && blue < 40, "{x},{y}");
        }
    }

    #[test]
    fn a_gif_icon_is_made_from_the_first_frame() {
        use image::{codecs::gif::GifEncoder, Delay, Frame};
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            for color in [Rgba([255, 0, 0, 255]), Rgba([0, 0, 255, 255])] {
                encoder
                    .encode_frame(Frame::from_parts(
                        RgbaImage::from_pixel(8, 8, color),
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .expect("frame");
            }
        }
        let Rgba([red, _, blue, _]) = icon(&bytes).get_pixel(16, 16);
        assert!(red > 200 && blue < 40);
    }

    /// CRC-32 of PNG chunks.
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[test]
    fn a_picture_over_the_pixel_limit_is_refused_from_its_header() {
        // A 1×1 PNG whose header claims 8000×6000 pixels; it is never decoded.
        let mut bytes = encoded(&thirds(1, 1), ImageFormat::Png);
        bytes[16..20].copy_from_slice(&8000u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&6000u32.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(
            refusal(encode_tag_icon(&bytes)),
            tag_errors::ICON_TOO_MANY_PIXELS
        );

        // Just under the limit by the header is not refused for its size.
        bytes[16..20].copy_from_slice(&8000u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&5000u32.to_be_bytes());
        let crc = crc32(&bytes[12..29]);
        bytes[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(
            refusal(encode_tag_icon(&bytes)),
            tag_errors::ICON_UNREADABLE
        );
    }

    #[test]
    fn other_formats_and_broken_files_are_unreadable() {
        let bmp = encoded(&thirds(8, 8), ImageFormat::Bmp);
        assert_eq!(refusal(encode_tag_icon(&bmp)), tag_errors::ICON_UNREADABLE);
        assert_eq!(
            refusal(encode_tag_icon(b"not a picture")),
            tag_errors::ICON_UNREADABLE
        );
        let mut truncated = encoded(&thirds(64, 64), ImageFormat::Png);
        truncated.truncate(60);
        assert_eq!(
            refusal(encode_tag_icon(&truncated)),
            tag_errors::ICON_UNREADABLE
        );
    }

    #[test]
    fn the_source_file_must_be_a_file_within_the_size_limit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let large = dir.path().join("large.png");
        let file = fs::File::create(&large).expect("create");
        // Sparse: nothing is written.
        file.set_len(MAX_TAG_ICON_SOURCE_BYTES + 1).expect("grow");
        let text = |path: &std::path::Path| path.to_string_lossy().into_owned();
        // The documented limit is 32 MiB, and a file of exactly that size is read whole.
        assert_eq!(MAX_TAG_ICON_SOURCE_BYTES, 32 << 20);
        let exact = dir.path().join("exact.png");
        fs::File::create(&exact)
            .expect("create")
            .set_len(MAX_TAG_ICON_SOURCE_BYTES)
            .expect("grow");
        assert_eq!(
            read_icon_source(&text(&exact)).unwrap().len() as u64,
            MAX_TAG_ICON_SOURCE_BYTES
        );
        assert_eq!(
            read_icon_source(&text(&large)).unwrap_err().to_string(),
            tag_errors::ICON_FILE_TOO_LARGE
        );
        assert_eq!(
            read_icon_source(&text(dir.path())).unwrap_err().to_string(),
            tag_errors::ICON_UNREADABLE
        );
        assert_eq!(
            read_icon_source(&text(&dir.path().join("missing.png")))
                .unwrap_err()
                .to_string(),
            tag_errors::ICON_UNREADABLE
        );
        let small = dir.path().join("small.png");
        fs::write(&small, b"bytes").expect("write");
        assert_eq!(read_icon_source(&text(&small)).unwrap(), b"bytes");
        assert_eq!(
            read_icon_source("  ").unwrap_err().to_string(),
            tag_errors::ICON_UNREADABLE
        );
        // A path is not trimmed: a file whose name has a space around it is read.
        let spaced = dir.path().join(" spaced.png ");
        fs::write(&spaced, b"spaced").expect("write");
        assert_eq!(read_icon_source(&text(&spaced)).unwrap(), b"spaced");
        // A symbolic link to a file is followed.
        let link = dir.path().join("link.png");
        std::os::unix::fs::symlink(&small, &link).expect("symlink");
        assert_eq!(read_icon_source(&text(&link)).unwrap(), b"bytes");
    }

    #[test]
    fn pasted_bytes_make_an_icon_and_more_than_the_limit_is_refused_unread() {
        let exact = vec![0u8; MAX_TAG_ICON_SOURCE_BYTES as usize];
        assert_eq!(
            check_icon_source_bytes(&exact).unwrap().len() as u64,
            MAX_TAG_ICON_SOURCE_BYTES
        );
        let large = vec![0u8; MAX_TAG_ICON_SOURCE_BYTES as usize + 1];
        assert_eq!(
            check_icon_source_bytes(&large).unwrap_err().to_string(),
            tag_errors::ICON_FILE_TOO_LARGE
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let database = schema_database(dir.path());
        let tag = create_tag_service(&database, "pasted", None).expect("create tag");
        let picture = encoded(&thirds(300, 100), ImageFormat::Png);
        let first = set_tag_icon_bytes_service(&database, tag.id, &picture).expect("an icon");
        let version = first.icon_version.expect("an icon version");
        let stored = get_tag_icons_service(&database, &[tag.id]).expect("icons");
        assert_eq!(stored.len(), 1);
        assert_eq!(
            image::load_from_memory(&stored[0].png)
                .expect("decode")
                .dimensions(),
            (TAG_ICON_SIZE, TAG_ICON_SIZE)
        );
        // The same picture from a file and from the clipboard gives the same icon.
        let file = dir.path().join("picture.png");
        fs::write(&file, &picture).expect("write");
        let from_file = encode_tag_icon(&read_icon_source(&file.to_string_lossy()).unwrap());
        assert_eq!(from_file.unwrap(), stored[0].png);

        assert_eq!(
            set_tag_icon_bytes_service(&database, tag.id, b"not a picture")
                .unwrap_err()
                .to_string(),
            tag_errors::ICON_UNREADABLE
        );
        assert_eq!(
            set_tag_icon_bytes_service(&database, tag.id, &large)
                .unwrap_err()
                .to_string(),
            tag_errors::ICON_FILE_TOO_LARGE
        );
        assert_eq!(
            set_tag_icon_bytes_service(&database, 9_999, &picture)
                .unwrap_err()
                .to_string(),
            tag_errors::TAG_NOT_FOUND
        );
        // A refusal leaves the stored icon alone.
        let after = get_tag_icons_service(&database, &[tag.id]).expect("icons");
        assert_eq!(after[0].version, version);
    }

    fn schema_database(dir: &std::path::Path) -> Arc<DatabaseRuntime> {
        let path = dir.join("media.db");
        let conn = db::open_connection(&path).expect("open db");
        db::init_schema(&conn).expect("init schema");
        drop(conn);
        DatabaseRuntime::new(path)
    }

    #[test]
    fn an_icon_batch_of_the_limit_is_served_and_one_more_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = schema_database(dir.path());
        assert_eq!(MAX_TAG_ICON_BATCH, 256);
        let ids = |count: i64| (1..=count).collect::<Vec<_>>();
        assert!(get_tag_icons_service(&database, &ids(3)).is_ok());
        assert!(get_tag_icons_service(&database, &ids(256)).is_ok());
        assert_eq!(
            get_tag_icons_service(&database, &ids(257))
                .unwrap_err()
                .to_string(),
            tag_errors::ICON_BATCH_TOO_LARGE
        );
    }

    #[test]
    fn a_tag_takes_at_most_the_limit_of_meta_tags() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = schema_database(dir.path());
        let tag = create_tag_service(&database, "parent", None).expect("create tag");
        let names = |count: usize| (0..count).map(|n| format!("meta{n}")).collect::<Vec<_>>();
        assert_eq!(MAX_META_TAGS, 256);

        let few = set_tag_meta_tags_service(&database, tag.id, names(3)).expect("a few");
        assert_eq!(few.meta_tags.len(), 3);
        let full = set_tag_meta_tags_service(&database, tag.id, names(256)).expect("the limit");
        assert_eq!(full.meta_tags.len(), 256);
        let error = set_tag_meta_tags_service(&database, tag.id, names(257))
            .unwrap_err()
            .to_string();
        assert!(error.contains("at most 256"), "{error}");
        let kept = get_tag_links_service(&database, tag.id).expect("links");
        assert_eq!(kept.meta_tags.len(), 256, "a refused write changes nothing");
    }

    #[test]
    fn a_gif_with_one_zero_dimension_is_refused_as_unreadable() {
        // The logical screen of the GIF (width, then height, little-endian u16 at
        // bytes 6 and 8) is what the decoder reports as the size of the picture.
        let gif = encoded(&thirds(8, 8), ImageFormat::Gif);
        for (width, height) in [(0u16, 8u16), (8, 0), (0, 0)] {
            let mut bytes = gif.clone();
            bytes[6..8].copy_from_slice(&width.to_le_bytes());
            bytes[8..10].copy_from_slice(&height.to_le_bytes());
            assert_eq!(
                refusal(encode_tag_icon(&bytes)),
                tag_errors::ICON_UNREADABLE,
                "{width}x{height}"
            );
        }
    }

    #[test]
    fn a_fifo_is_refused_without_waiting_for_a_writer() {
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let fifo = dir.path().join("pipe.png");
        let c_path = std::ffi::CString::new(fifo.as_os_str().as_bytes()).expect("path");
        // SAFETY: `c_path` is a valid NUL-terminated path that outlives the call.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        // No writer ever opens it: reading it would block the thread for good.
        assert_eq!(
            read_icon_source(&fifo.to_string_lossy())
                .unwrap_err()
                .to_string(),
            tag_errors::ICON_UNREADABLE
        );
    }
}
