//! Metadata transfer across two libraries (ADR 0084): an export of library A imported
//! into a fresh library B carries the definitions, links, icons and assignments, and a
//! second import of the same file changes nothing.

use std::{collections::BTreeMap, fs, io::Cursor, path::Path};

use media_tagger_core::{
    db,
    models::NewAsset,
    services::{
        db_pool::DatabaseRuntime,
        tag_transfer::{export_metadata, import_metadata},
    },
};
use rusqlite::Connection;
use tempfile::TempDir;

struct Library {
    _dir: TempDir,
    db_path: std::path::PathBuf,
    runtime: std::sync::Arc<DatabaseRuntime>,
}

fn library() -> Library {
    let dir = tempfile::tempdir().expect("tempdir");
    let profile = dir.path().join("profile");
    fs::create_dir_all(&profile).expect("profile");
    fs::create_dir_all(dir.path().join("exports")).expect("exports");
    let db_path = profile.join("media.db");
    let runtime = DatabaseRuntime::new(db_path.clone());
    {
        let permit = runtime.admit().expect("permit");
        db::init_schema(&permit.connection().expect("conn")).expect("schema");
    }
    Library {
        _dir: dir,
        db_path,
        runtime,
    }
}

impl Library {
    fn with<T>(&self, f: impl FnOnce(&mut Connection) -> T) -> T {
        let permit = self.runtime.admit().expect("permit");
        let mut conn = permit.connection().expect("conn");
        f(&mut conn)
    }

    fn add_asset(&self, path: &str) -> i64 {
        self.with(|conn| {
            db::upsert_asset(
                conn,
                &NewAsset {
                    path: path.to_string(),
                    kind: "image".to_string(),
                    size_bytes: 1,
                    modified_at: 1,
                    width: None,
                    height: None,
                    duration_ms: None,
                    thumb_path: None,
                },
            )
            .expect("asset");
            conn.query_row("SELECT id FROM assets WHERE path = ?1", [path], |row| {
                row.get(0)
            })
            .expect("id")
        })
    }

    fn export(&self, name: &str) -> String {
        let target = self._dir.path().join("exports").join(name);
        let permit = self.runtime.admit().expect("permit");
        export_metadata(target.to_str().unwrap(), &self.db_path, &permit).expect("export");
        target.to_string_lossy().into_owned()
    }

    fn import(&self, path: &str) -> media_tagger_core::models::CsvImportSummary {
        import_metadata(path, &self.runtime.admit().expect("permit")).expect("import")
    }
}

fn icon_png(red: u8) -> Vec<u8> {
    let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        48,
        48,
        image::Rgba([red, 40, 80, 255]),
    ));
    let mut out = Cursor::new(Vec::new());
    picture
        .write_to(&mut out, image::ImageFormat::Png)
        .expect("png");
    out.into_inner()
}

/// Category, tag with colours and icon, meta-tags, a tag without media, assignments,
/// favorites and groups.
fn populate(library: &Library, root: &Path) {
    let a = library.add_asset(root.join("a.jpg").to_str().unwrap());
    let b = library.add_asset(root.join("b.jpg").to_str().unwrap());
    library.with(|conn| {
        let mood =
            db::create_tag_category(conn, "Mood", Some(0xFF00_00FF), Some(0x0000_00FF)).unwrap();
        db::create_tag_category(conn, "Places", None, Some(0x1234_56AB)).unwrap();
        let calm = db::create_tag(conn, "calm", Some(mood.id)).unwrap();
        db::update_tag_style(conn, calm.id, Some(0x00FF_00FF), None).unwrap();
        let png = media_tagger_core::services::tag_icon::encode_tag_icon(&icon_png(200)).unwrap();
        db::set_tag_icon(conn, calm.id, &png).unwrap();
        db::set_tag_meta_tags(conn, calm.id, &["feeling".to_string(), "quiet".to_string()])
            .unwrap();
        db::create_tag(conn, "unused", None).unwrap();
        db::set_asset_tags(conn, a, &["calm".to_string(), "rome".to_string()]).unwrap();
        db::set_asset_tags(conn, b, &["rome".to_string()]).unwrap();
        db::set_asset_favorite(conn, a, true).unwrap();
        db::set_asset_media_group(conn, a, Some("trip"), Some(2.0)).unwrap();
    });
}

type Definitions = (
    Vec<(String, i64, Option<i64>, Option<i64>)>,
    Vec<(
        String,
        Option<String>,
        Option<i64>,
        Option<i64>,
        Option<(u32, u32, Vec<u8>)>,
    )>,
    Vec<(String, String)>,
    BTreeMap<String, (Vec<String>, bool, Option<String>, Option<f64>)>,
);

/// Everything an import has to carry, in a form two libraries can be compared by
/// (ids differ): categories by position, tags with category name, colours and the
/// decoded icon, links, and the assignments of each file name.
fn definitions(library: &Library) -> Definitions {
    library.with(|conn| {
        let categories = conn
            .prepare("SELECT name, position, text_color, bg_color FROM tag_categories ORDER BY position, id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let mut tags = Vec::new();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT t.name, c.name, m.text_color, m.bg_color, i.png
                     FROM tags t JOIN tag_meta m ON m.tag_id = t.id
                     LEFT JOIN tag_categories c ON c.id = m.category_id
                     LEFT JOIN tag_icons i ON i.tag_id = t.id ORDER BY t.name",
                )
                .unwrap();
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, Option<i64>>(3)?,
                        row.get::<_, Option<Vec<u8>>>(4)?,
                    ))
                })
                .unwrap();
            for row in rows {
                let (name, category, text, bg, png) = row.unwrap();
                let icon = png.map(|png| {
                    let picture = image::load_from_memory(&png).unwrap();
                    (picture.width(), picture.height(), picture.to_rgba8().into_raw())
                });
                tags.push((name, category, text, bg, icon));
            }
        }
        let links = conn
            .prepare(
                "SELECT a.name, b.name FROM tag_links l
                 JOIN tags a ON a.id = l.tag_id JOIN tags b ON b.id = l.meta_tag_id
                 ORDER BY a.name, b.name",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let mut assets = BTreeMap::new();
        for row in db::list_assets_for_csv_export(conn).unwrap() {
            let name = Path::new(&row.path).file_name().unwrap().to_string_lossy().into_owned();
            let mut tags = row.tags;
            tags.sort();
            assets.insert(name, (tags, row.is_favorite, row.media_group_key, row.media_group_order));
        }
        (categories, tags, links, assets)
    })
}

#[test]
fn an_export_of_one_library_rebuilds_the_definitions_in_a_fresh_one() {
    let a = library();
    populate(&a, Path::new("/library-a"));
    let archive = a.export("a.zip");

    // Library B has the same files elsewhere on disk: assets match by file name.
    let b = library();
    b.add_asset("/other-place/A.JPG");
    b.add_asset("/other-place/b.jpg");
    let revision = b.with(|conn| db::current_library_revision(conn).unwrap());
    let summary = b.import(&archive);

    assert_eq!(summary.categories_created, 2);
    assert_eq!(
        summary.tags_created, 4,
        "calm, feeling, quiet and the tag without media"
    );
    assert_eq!(
        (
            summary.icons_set,
            summary.links_added,
            summary.links_skipped
        ),
        (1, 2, 0)
    );
    assert_eq!((summary.rows_read, summary.assets_updated), (2, 2));
    assert_eq!(
        b.with(|conn| db::current_library_revision(conn).unwrap()),
        revision + 1,
        "one revision bump for the whole import"
    );
    let (categories_a, tags_a, links_a, assets_a) = definitions(&a);
    let (categories_b, tags_b, links_b, assets_b) = definitions(&b);
    assert_eq!(categories_a, categories_b);
    assert_eq!(tags_a, tags_b);
    assert_eq!(links_a, links_b);
    assert_eq!(
        assets_a.values().collect::<Vec<_>>(),
        assets_b.values().collect::<Vec<_>>(),
        "tags, favorite and group of each asset"
    );
    assert!(
        tags_b.iter().any(|tag| tag.0 == "unused"),
        "a defined tag without media"
    );
    assert!(
        tags_b.iter().any(|tag| tag.0 == "calm" && tag.4.is_some()),
        "its icon"
    );

    let again = b.import(&archive);
    assert_eq!(
        (
            again.categories_created + again.categories_updated,
            again.tags_created + again.tags_updated,
            again.icons_set,
            again.links_added,
            again.links_skipped,
            again.assets_updated
        ),
        (0, 0, 0, 0, 0, 0)
    );
    assert_eq!(
        b.with(|conn| db::current_library_revision(conn).unwrap()),
        revision + 1,
        "the second import leaves the revision"
    );
    assert_eq!(definitions(&b).1, tags_b);
}

#[test]
fn an_import_fills_gaps_in_a_library_with_its_own_definitions() {
    let a = library();
    populate(&a, Path::new("/library-a"));
    let archive = a.export("a.zip");

    let b = library();
    b.with(|conn| {
        // Same names, other values: the library wins. "feeling" gets "calm" as a
        // meta-tag, so the file's link calm -> feeling would close a cycle.
        let places = db::create_tag_category(conn, "places", Some(0xAAAA_AAAA), None).unwrap();
        let calm = db::create_tag(conn, "calm", Some(places.id)).unwrap();
        db::update_tag_style(conn, calm.id, Some(0xBBBB_BBBB), None).unwrap();
        let feeling = db::create_tag(conn, "feeling", None).unwrap();
        db::set_tag_meta_tags(conn, feeling.id, &["calm".to_string()]).unwrap();
    });

    let summary = b.import(&archive);

    assert_eq!(
        summary.links_skipped, 1,
        "calm -> feeling would close a cycle"
    );
    assert_eq!(summary.links_added, 1, "calm -> quiet");
    let (categories, tags, _, _) = definitions(&b);
    assert_eq!(
        categories.len(),
        2,
        "places matched without case: Mood is the new one"
    );
    assert_eq!(categories[0].0, "places");
    assert_eq!(
        categories[0].2,
        Some(0xAAAA_AAAA),
        "the library's colour stays"
    );
    assert_eq!(
        categories[0].3,
        Some(0x1234_56AB),
        "the missing colour is filled"
    );
    let calm = tags.iter().find(|tag| tag.0 == "calm").unwrap();
    assert_eq!(
        calm.1.as_deref(),
        Some("places"),
        "the library's category stays"
    );
    assert_eq!(calm.2, Some(0xBBBB_BBBB), "the library's colour stays");
    assert_eq!(calm.3, None, "the file has no background for calm");
    assert!(calm.4.is_some(), "the icon fills the gap");
}

#[test]
fn a_legacy_csv_still_imports_next_to_an_archive() {
    let b = library();
    b.add_asset("/media/a.jpg");
    let csv = b._dir.path().join("legacy.csv");
    fs::write(
        &csv,
        "file_name,tags,favorite,media_group_key,media_group_order\na.jpg,cat,1,,\n",
    )
    .unwrap();
    let summary = b.import(csv.to_str().unwrap());
    assert_eq!((summary.rows_read, summary.assets_updated), (1, 1));
    assert_eq!(
        summary.tags_created + summary.categories_created + summary.links_added,
        0
    );
}
