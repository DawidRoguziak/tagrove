//! Metadata export: one ZIP archive written from one read transaction to a unique
//! temporary file, re-parsed with the import parser, then published atomically.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OptionalExtension};
use zip::write::SimpleFileOptions;

use super::{
    format::{
        self, format_color, manifest_json, stored_color, Limits, CATEGORY_HEADERS,
        META_TAG_HEADERS, TAG_HEADERS,
    },
    import::{parse_for_validation, StagedCounts},
};
use crate::{
    db,
    error::AppResult,
    models::CsvExportSummary,
    services::{csv_service, db_pool::OperationPermit, export_target::prepare_export_target},
};

/// Writes the archive to `path` (checked by `export_target`, ADR 0017).
pub fn export_metadata(
    path: &str,
    db_path: &Path,
    permit: &OperationPermit,
) -> AppResult<CsvExportSummary> {
    export_with_limits(path, db_path, permit, &Limits::DEFAULT)
}

pub(super) fn export_with_limits(
    path: &str,
    db_path: &Path,
    permit: &OperationPermit,
    limits: &Limits,
) -> AppResult<CsvExportSummary> {
    let conn = permit.connection()?;
    let target = validate_export_target(path, db_path, &conn)?;
    let target_name = target
        .file_name()
        .ok_or("CSV export path has no file name")?
        .to_string_lossy();
    let temporary = target
        .parent()
        .ok_or("CSV export path has no parent")?
        .join(format!(
            ".{target_name}.{}-{}.tmp",
            std::process::id(),
            rand::random::<u64>()
        ));

    let result = (|| -> AppResult<CsvExportSummary> {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let (file, summary) = write_archive(&conn, file, limits)?;
        file.sync_all()?;
        if file.metadata()?.len() > limits.max_archive_bytes {
            return Err("The metadata archive exceeds the size limit".into());
        }
        drop(file);
        // The file must read back with the parser of the import, to the last row.
        let staged = parse_for_validation(&temporary, limits)?;
        let written = StagedCounts {
            categories: summary.categories,
            tags: summary.tags,
            icons: summary.icons,
            links: summary.links,
            records: summary.rows,
        };
        if staged != written {
            return Err(format!(
                "The exported archive does not read back as written (wrote {written:?}, read {staged:?})"
            )
            .into());
        }
        publish_file(&temporary, &target)?;
        sync_parent_directory(&target)?;
        Ok(summary)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o644)
}

/// A colour of the database as the CSV cell.
fn color_cell(value: Option<i64>) -> AppResult<String> {
    Ok(format_color(stored_color(value)?))
}

/// Writes every entry from a single read transaction, so the archive is one snapshot.
fn write_archive(
    conn: &Connection,
    file: fs::File,
    limits: &Limits,
) -> AppResult<(fs::File, CsvExportSummary)> {
    let tx = conn.unchecked_transaction()?;
    let mut zip = zip::ZipWriter::new(file);
    let mut summary = CsvExportSummary::default();

    zip.start_file(format::MANIFEST, options())?;
    zip.write_all(manifest_json().as_bytes())?;

    // `assets.csv` may pass 4 GiB unpacked.
    zip.start_file(format::ASSETS, options().large_file(true))?;
    summary.rows = csv_service::write_assets_csv(&tx, &mut zip, limits.max_assets_records)?;

    zip.start_file(format::CATEGORIES, options())?;
    {
        let mut writer = csv::Writer::from_writer(&mut zip);
        writer.write_record(CATEGORY_HEADERS)?;
        let mut stmt = tx.prepare(
            "SELECT name, position, text_color, bg_color FROM tag_categories
             ORDER BY position, id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, Option<i64>>(3)?,
            ))
        })?;
        for row in rows {
            let (name, position, text, bg) = row?;
            writer.write_record([
                name,
                position.to_string(),
                color_cell(text)?,
                color_cell(bg)?,
            ])?;
            summary.categories += 1;
        }
        writer.flush()?;
    }

    // The defined tags: a definition, or a link on either side. A stored name the tag
    // rule refuses (a legacy name with U+FEFF) could not be imported and is left out.
    zip.start_file(format::TAGS, options())?;
    let mut icons: Vec<(i64, String)> = Vec::new();
    {
        let mut writer = csv::Writer::from_writer(&mut zip);
        writer.write_record(TAG_HEADERS)?;
        let mut stmt = tx.prepare(
            "SELECT t.id, t.name, c.name, m.text_color, m.bg_color, i.tag_id IS NOT NULL
             FROM tags t
             LEFT JOIN tag_meta m ON m.tag_id = t.id
             LEFT JOIN tag_categories c ON c.id = m.category_id
             LEFT JOIN tag_icons i ON i.tag_id = t.id
             WHERE m.tag_id IS NOT NULL
                OR EXISTS (SELECT 1 FROM tag_links l WHERE l.tag_id = t.id OR l.meta_tag_id = t.id)
             ORDER BY t.name, t.id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<i64>>(4)?,
                row.get::<_, bool>(5)?,
            ))
        })?;
        for row in rows {
            let (id, name, category, text, bg, has_icon) = row?;
            let Ok(name) = db::normalize_tag_name(&name) else {
                continue;
            };
            let icon = if has_icon {
                let entry = format!("{}{}.png", format::ICON_DIR, icons.len() + 1);
                icons.push((id, entry.clone()));
                entry
            } else {
                String::new()
            };
            writer.write_record([
                name,
                category.unwrap_or_default(),
                color_cell(text)?,
                color_cell(bg)?,
                icon,
            ])?;
            summary.tags += 1;
        }
        writer.flush()?;
    }

    zip.start_file(format::META_TAGS, options())?;
    {
        let mut writer = csv::Writer::from_writer(&mut zip);
        writer.write_record(META_TAG_HEADERS)?;
        let mut stmt = tx.prepare(
            "SELECT a.name, b.name FROM tag_links l
             JOIN tags a ON a.id = l.tag_id JOIN tags b ON b.id = l.meta_tag_id
             ORDER BY a.name, b.name, a.id, b.id",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (tag, meta_tag) = row?;
            let (Ok(tag), Ok(meta_tag)) = (
                db::normalize_tag_name(&tag),
                db::normalize_tag_name(&meta_tag),
            ) else {
                continue;
            };
            writer.write_record([tag, meta_tag])?;
            summary.links += 1;
        }
        writer.flush()?;
    }

    // The icons follow, one entry each, after the table that names them is closed.
    for (tag_id, entry) in &icons {
        let png: Vec<u8> = tx
            .query_row(
                "SELECT png FROM tag_icons WHERE tag_id = ?1",
                [tag_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or("A tag icon disappeared during the export")?;
        zip.start_file(entry, options())?;
        zip.write_all(&png)?;
        summary.icons += 1;
    }
    tx.commit()?;
    Ok((zip.finish()?, summary))
}

fn validate_export_target(
    raw_path: &str,
    db_path: &Path,
    conn: &rusqlite::Connection,
) -> AppResult<PathBuf> {
    let profile = db_path
        .parent()
        .ok_or("Cannot resolve app data directory")?;
    prepare_export_target(raw_path.trim(), profile, conn, "CSV export")
}

fn publish_file(source: &Path, target: &Path) -> AppResult<()> {
    fs::rename(source, target)?;
    Ok(())
}

fn sync_parent_directory(path: &Path) -> AppResult<()> {
    fs::File::open(path.parent().ok_or("CSV export path has no parent")?)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{fs, io::Read};

    use super::super::{
        format::check_manifest,
        test_support::{png, write_zip, Env, ASSETS_HEADER, MANIFEST},
    };
    use super::*;
    use crate::services::tag_icon::encode_tag_icon;

    fn export(env: &Env, name: &str, limits: &Limits) -> (PathBuf, AppResult<CsvExportSummary>) {
        let target = env.path(&format!("exports/{name}"));
        let result = export_with_limits(
            target.to_str().unwrap(),
            &env.db_path,
            &env.permit(),
            limits,
        );
        (target, result)
    }

    fn entry(archive: &Path, name: &str) -> Vec<u8> {
        let mut zip = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
        let mut bytes = Vec::new();
        zip.by_name(name)
            .unwrap_or_else(|_| panic!("entry {name}"))
            .read_to_end(&mut bytes)
            .unwrap();
        bytes
    }

    fn entry_text(archive: &Path, name: &str) -> String {
        String::from_utf8(entry(archive, name)).unwrap()
    }

    fn entry_names(archive: &Path) -> Vec<String> {
        let zip = zip::ZipArchive::new(fs::File::open(archive).unwrap()).unwrap();
        let mut names: Vec<String> = zip
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        names.sort();
        names
    }

    fn leftovers(env: &Env) -> usize {
        fs::read_dir(env.path("exports"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .count()
    }

    /// A library with an asset, a category, a defined tag with colours and an icon, its
    /// meta-tag, a defined tag without media and a plain tag.
    fn populated() -> Env {
        let env = Env::new();
        env.add_asset("/media/a.jpg");
        env.with(|conn| {
            let category = db::create_tag_category(conn, "Mood", Some(0xFF00_00FF), None).unwrap();
            let calm = db::create_tag(conn, "calm", Some(category.id)).unwrap();
            db::update_tag_style(conn, calm.id, Some(0x0000_FFFF), Some(0x1122_3344)).unwrap();
            db::set_tag_icon(conn, calm.id, &encode_tag_icon(&png(40, 7)).unwrap()).unwrap();
            db::set_tag_meta_tags(conn, calm.id, &["feeling".to_string()]).unwrap();
            db::set_asset_tags(conn, 1, &["calm".to_string(), "plain".to_string()]).unwrap();
        });
        env
    }

    #[test]
    fn the_archive_holds_the_manifest_the_tables_and_the_icons() {
        let env = populated();

        let (target, summary) = export(&env, "out.zip", &Limits::DEFAULT);
        let summary = summary.unwrap();

        assert_eq!(
            (
                summary.rows,
                summary.categories,
                summary.tags,
                summary.icons,
                summary.links
            ),
            (1, 1, 2, 1, 1)
        );
        assert_eq!(
            entry_names(&target),
            [
                "assets.csv",
                "categories.csv",
                "icons/1.png",
                "manifest.json",
                "meta_tags.csv",
                "tags.csv"
            ]
        );
        check_manifest(&entry(&target, "manifest.json")).unwrap();
        assert!(entry_text(&target, "manifest.json").contains("\"exported_at\":\"20"));
        assert_eq!(
            entry_text(&target, "assets.csv"),
            "file_name,tags,favorite,media_group_key,media_group_order\na.jpg,calm plain,0,,\n"
        );
        assert_eq!(
            entry_text(&target, "categories.csv"),
            "name,position,text_color,bg_color\nMood,0,#FF0000FF,\n"
        );
        assert_eq!(
            entry_text(&target, "tags.csv"),
            "name,category,text_color,bg_color,icon\n\
             calm,Mood,#0000FFFF,#11223344,icons/1.png\n\
             feeling,,,,\n"
        );
        assert_eq!(
            entry_text(&target, "meta_tags.csv"),
            "tag,meta_tag\ncalm,feeling\n"
        );
        let icon = image::load_from_memory(&entry(&target, "icons/1.png")).unwrap();
        assert_eq!((icon.width(), icon.height()), (32, 32));
        assert_eq!(leftovers(&env), 0);
    }

    #[test]
    fn an_empty_library_exports_headers_only() {
        let env = Env::new();
        let (target, summary) = export(&env, "empty.zip", &Limits::DEFAULT);
        let summary = summary.unwrap();
        assert_eq!(
            (
                summary.rows,
                summary.categories,
                summary.tags,
                summary.icons,
                summary.links
            ),
            (0, 0, 0, 0, 0)
        );
        assert_eq!(
            entry_text(&target, "tags.csv"),
            "name,category,text_color,bg_color,icon\n"
        );
        assert_eq!(entry_names(&target).len(), 5);
    }

    #[test]
    fn a_stored_name_the_tag_rule_refuses_is_left_out_instead_of_failing_the_export() {
        let env = populated();
        env.with(|conn| {
            conn.execute("INSERT INTO tags(name) VALUES ('ca\u{FEFF}t')", []).unwrap();
            conn.execute(
                "INSERT INTO tag_meta(tag_id) SELECT id FROM tags WHERE name LIKE 'ca%t' AND name <> 'calm'",
                [],
            )
            .unwrap();
        });

        let (target, summary) = export(&env, "legacy.zip", &Limits::DEFAULT);

        assert_eq!(summary.unwrap().tags, 2);
        assert!(!entry_text(&target, "tags.csv").contains('\u{FEFF}'));
    }

    #[test]
    fn a_legacy_u_feff_tag_of_an_asset_is_written_as_separate_tags() {
        let env = Env::new();
        env.add_asset("/media/a.jpg");
        env.with(|conn| {
            conn.execute("INSERT INTO tags(name) VALUES ('ca\u{FEFF}t')", [])
                .unwrap();
            conn.execute("INSERT INTO asset_tags(asset_id, tag_id) VALUES (1, 1)", [])
                .unwrap();
        });
        let (target, summary) = export(&env, "feff.zip", &Limits::DEFAULT);
        summary.unwrap();
        assert!(entry_text(&target, "assets.csv").contains("a.jpg,ca t,"));
    }

    #[test]
    fn a_failed_export_keeps_an_existing_target_and_leaves_no_temporary_file() {
        let invalid = Env::new();
        invalid.add_asset("/media/a.jpg");
        invalid.with(|conn| {
            conn.execute("INSERT INTO tags(name) VALUES ('new york')", [])
                .unwrap();
            conn.execute("INSERT INTO asset_tags(asset_id, tag_id) VALUES (1, 1)", [])
                .unwrap();
        });
        let existing = invalid.path("exports/keep.zip");
        fs::write(&existing, "keep me").unwrap();
        assert!(export(&invalid, "keep.zip", &Limits::DEFAULT).1.is_err());
        assert_eq!(fs::read_to_string(&existing).unwrap(), "keep me");
        assert_eq!(leftovers(&invalid), 0);

        let env = populated();
        let existing_limited = env.path("exports/keep-limited.zip");
        fs::write(&existing_limited, "keep me").unwrap();
        assert!(export(
            &env,
            "keep-limited.zip",
            &Limits {
                max_archive_bytes: 1,
                ..Limits::DEFAULT
            },
        )
        .1
        .is_err());
        assert_eq!(fs::read_to_string(&existing_limited).unwrap(), "keep me");
        assert_eq!(leftovers(&env), 0);

        for limits in [
            Limits {
                max_assets_records: 0,
                ..Limits::DEFAULT
            },
            Limits {
                max_assets_bytes: 1,
                ..Limits::DEFAULT
            },
            Limits {
                max_table_bytes: 1,
                ..Limits::DEFAULT
            },
            Limits {
                max_icon_bytes: 1,
                ..Limits::DEFAULT
            },
            Limits {
                max_archive_bytes: 1,
                ..Limits::DEFAULT
            },
        ] {
            let (target, result) = export(&env, "limited.zip", &limits);
            assert!(result.is_err(), "{limits:?}");
            assert!(!target.exists());
            assert_eq!(leftovers(&env), 0);
        }
    }

    #[test]
    fn the_assets_entry_may_be_exactly_the_byte_limit() {
        let env = Env::new();
        for name in ["a.jpg", "b.jpg", "c.jpg"] {
            env.add_asset(&format!("/media/{name}"));
        }
        let (full, result) = export(&env, "full.zip", &Limits::DEFAULT);
        assert_eq!(result.unwrap().rows, 3);
        let size = entry(&full, "assets.csv").len() as u64;

        let (exact, result) = export(
            &env,
            "exact.zip",
            &Limits {
                max_assets_bytes: size,
                ..Limits::DEFAULT
            },
        );
        assert_eq!(result.unwrap().rows, 3);
        assert_eq!(entry(&exact, "assets.csv"), entry(&full, "assets.csv"));
        let (short, result) = export(
            &env,
            "short.zip",
            &Limits {
                max_assets_bytes: size - 1,
                ..Limits::DEFAULT
            },
        );
        assert!(result.is_err());
        assert!(!short.exists());
    }

    #[test]
    fn rejected_export_targets_leave_no_new_directory() {
        let env = Env::new();
        let media = env.path("media");
        fs::create_dir_all(&media).unwrap();
        env.with(|conn| db::add_scan_root(conn, media.to_str().unwrap()).unwrap());
        let profile = env.db_path.parent().unwrap().to_path_buf();

        for (target, reason) in [
            (
                profile.join("new/deeper/tags.zip"),
                "inside the active profile",
            ),
            (
                media.join("new/deeper/tags.zip"),
                "inside an indexed source root",
            ),
        ] {
            let error = export_metadata(target.to_str().unwrap(), &env.db_path, &env.permit())
                .expect_err("protected target");
            assert!(error.to_string().contains(reason), "{error}");
        }
        assert!(!profile.join("new").exists());
        assert_eq!(fs::read_dir(&media).unwrap().count(), 0);
    }

    #[test]
    fn an_export_imports_into_a_fresh_library_and_again_without_change() {
        let source = populated();
        let (target, result) = export(&source, "round.zip", &Limits::DEFAULT);
        result.unwrap();
        let fresh = Env::new();
        fresh.add_asset("/elsewhere/A.JPG");

        let first =
            super::super::import_metadata(target.to_str().unwrap(), &fresh.permit()).unwrap();
        let revision = fresh.revision();
        let second =
            super::super::import_metadata(target.to_str().unwrap(), &fresh.permit()).unwrap();

        assert_eq!(
            (
                first.categories_created,
                first.tags_created,
                first.icons_set,
                first.links_added,
                first.assets_updated
            ),
            (1, 2, 1, 1, 1)
        );
        assert_eq!(
            second.categories_created
                + second.tags_created
                + second.icons_set
                + second.links_added
                + second.assets_updated,
            0
        );
        assert_eq!(fresh.revision(), revision);
        let tags_of_asset = fresh.with(|conn| db::list_asset_tags(conn, 1).unwrap());
        assert_eq!(tags_of_asset, ["calm", "plain"]);
    }

    #[test]
    fn an_archive_written_by_hand_in_the_format_exports_nothing_new() {
        // The shared fixtures stay usable by the export tests too.
        let env = Env::new();
        let path = env.path("hand.zip");
        write_zip(
            &path,
            &[
                ("manifest.json", MANIFEST.as_bytes()),
                ("assets.csv", ASSETS_HEADER.as_bytes()),
            ],
        );
        assert!(parse_for_validation(&path, &Limits::DEFAULT).is_ok());
    }
}
