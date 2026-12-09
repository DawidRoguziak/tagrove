//! Fixtures of the unit tests of the metadata transfer: a profile with a database, ZIP
//! archives written by hand and small pictures.

use std::{
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use tempfile::TempDir;

use crate::{
    db,
    models::NewAsset,
    services::db_pool::{DatabaseRuntime, OperationPermit},
};

pub(super) const MANIFEST: &str = r#"{"format":"io.github.mediatagger.tags-export","version":1}"#;
pub(super) const ASSETS_HEADER: &str =
    "file_name,tags,favorite,media_group_key,media_group_order\n";

pub(super) struct Env {
    pub dir: TempDir,
    pub db_path: PathBuf,
    pub runtime: Arc<DatabaseRuntime>,
}

impl Env {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile");
        fs::create_dir_all(&profile).unwrap();
        fs::create_dir_all(dir.path().join("exports")).unwrap();
        let db_path = profile.join("media.db");
        let runtime = DatabaseRuntime::new(db_path.clone());
        {
            let permit = runtime.admit().unwrap();
            db::init_schema(&permit.connection().unwrap()).unwrap();
        }
        Self {
            dir,
            db_path,
            runtime,
        }
    }

    pub(super) fn permit(&self) -> OperationPermit {
        self.runtime.admit().unwrap()
    }

    /// Runs `f` on a connection of the library.
    pub(super) fn with<T>(&self, f: impl FnOnce(&mut rusqlite::Connection) -> T) -> T {
        let permit = self.permit();
        let mut conn = permit.connection().unwrap();
        f(&mut conn)
    }

    pub(super) fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    pub(super) fn add_asset(&self, path: &str) {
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
            .unwrap();
        });
    }

    pub(super) fn revision(&self) -> i64 {
        self.with(|conn| db::current_library_revision(conn).unwrap())
    }

    pub(super) fn count(&self, sql: &str) -> i64 {
        self.with(|conn| conn.query_row(sql, [], |row| row.get(0)).unwrap())
    }
}

/// Writes a ZIP archive of `entries` to `path`.
pub(super) fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (name, bytes) in entries {
        zip.start_file(
            *name,
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated),
        )
        .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

/// A PNG picture of one colour (any size: the import makes the icon of it).
pub(super) fn png(side: u32, red: u8) -> Vec<u8> {
    let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        side,
        side,
        image::Rgba([red, 20, 30, 255]),
    ));
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}
