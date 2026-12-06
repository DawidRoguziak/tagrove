//! Edges of `init_schema` and of the backup schema validation that the other test modules
//! leave open: the one-time backfill of a library of the first performance version, the
//! two diagnoses of a database without the Tagrove identity, and the rejection of a backup
//! whose tables declare a weaker key than the current schema.

use rusqlite::Connection;

use super::{
    init_schema, validate_backup_database, BackupSchemaCompatibility, APPLICATION_ID,
    SCHEMA_VERSION,
};

fn current_library() -> Connection {
    let conn = Connection::open_in_memory().expect("db");
    init_schema(&conn).expect("schema");
    conn
}

/// A library of the current schema in which the declaration of one table is rewritten by
/// `rewrite(table, declaration)`. It is built from the declarations `init_schema` created
/// (tables, indexes and triggers, in creation order), so with an identity `rewrite` it is
/// a valid backup, and it stays empty apart from its metadata rows.
fn library_with_declarations(rewrite: impl Fn(&str, &str) -> String) -> Connection {
    let donor = current_library();
    let declarations: Vec<(String, String)> = {
        let mut stmt = donor
            .prepare(
                "SELECT name, sql FROM sqlite_master
                 WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY rowid",
            )
            .expect("declarations");
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("declaration rows");
        rows.collect::<Result<_, _>>().expect("declaration rows")
    };
    let metadata: Vec<(String, i64)> = {
        let mut stmt = donor
            .prepare("SELECT key, value FROM library_metadata")
            .expect("metadata");
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("metadata rows");
        rows.collect::<Result<_, _>>().expect("metadata rows")
    };

    let conn = Connection::open_in_memory().expect("db");
    for (name, sql) in &declarations {
        conn.execute_batch(&rewrite(name, sql))
            .unwrap_or_else(|error| panic!("declaration of {name}: {error}"));
    }
    for (key, value) in metadata {
        conn.execute(
            "INSERT INTO library_metadata(key, value) VALUES (?1, ?2)",
            rusqlite::params![key, value],
        )
        .expect("metadata");
    }
    conn.pragma_update(None, "application_id", APPLICATION_ID)
        .expect("application id");
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)
        .expect("user version");
    conn
}

/// A library whose table `table` is declared with `from` replaced by `to`.
fn library_with_changed_declaration(table: &str, from: &str, to: &str) -> Connection {
    library_with_declarations(|name, sql| {
        if name == table {
            assert!(sql.contains(from), "{table} is not declared with {from}");
            sql.replacen(from, to, 1)
        } else {
            sql.to_string()
        }
    })
}

fn rejection(conn: &Connection) -> String {
    validate_backup_database(conn, false)
        .expect_err("the backup is refused")
        .to_string()
}

#[test]
fn a_library_rebuilt_from_its_own_declarations_is_a_valid_backup() {
    let conn = library_with_declarations(|_, sql| sql.to_string());

    assert_eq!(
        validate_backup_database(&conn, false).expect("the control library validates"),
        BackupSchemaCompatibility::Current
    );
}

#[test]
fn a_library_of_the_first_performance_version_gets_its_derived_columns_backfilled() {
    let conn = current_library();
    conn.execute_batch(
        "INSERT INTO assets(id, path, file_name, kind, size_bytes, modified_at, media_group_key)
           VALUES (1, '/l/Holiday.JPG', 'Holiday.JPG', 'image', 1, 1, '  Trip  ');
         INSERT INTO tags(id, name) VALUES (1, 'beach'), (2, 'sea');
         INSERT INTO asset_tags(asset_id, tag_id) VALUES (1, 1), (1, 2);
         UPDATE assets SET file_name_key = '', media_group_key_normalized = NULL, tag_count = 0;
         UPDATE library_metadata SET value = 0 WHERE key = 'performance_schema_version';",
    )
    .expect("a library as the first build left it");

    init_schema(&conn).expect("upgrade");

    let (file_name_key, group_key, tag_count): (String, Option<String>, i64) = conn
        .query_row(
            "SELECT file_name_key, media_group_key_normalized, tag_count FROM assets WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("asset");
    assert_eq!(file_name_key, "holiday.jpg");
    assert_eq!(group_key.as_deref(), Some("trip"));
    assert_eq!(tag_count, 2);
    assert_eq!(
        validate_backup_database(&conn, false).expect("the upgraded library is consistent"),
        BackupSchemaCompatibility::Current
    );
}

#[test]
fn a_database_of_another_application_is_not_taken_for_a_legacy_backup() {
    let conn = current_library();
    conn.pragma_update(None, "application_id", 0x1234_5678_i64)
        .expect("foreign application id");
    conn.pragma_update(None, "user_version", 0)
        .expect("version");

    let error = validate_backup_database(&conn, true)
        .expect_err("a foreign database")
        .to_string();

    assert_eq!(error, "database belongs to another application");
}

#[test]
fn a_versioned_database_without_the_tagrove_identity_is_refused_even_when_legacy_is_allowed() {
    let conn = current_library();
    conn.pragma_update(None, "application_id", 0)
        .expect("no identity");
    conn.pragma_update(None, "user_version", 2)
        .expect("version");

    for allow_legacy in [true, false] {
        let error = validate_backup_database(&conn, allow_legacy)
            .expect_err("no identity")
            .to_string();
        assert_eq!(
            error, "database has no Tagrove application identity",
            "allow_legacy {allow_legacy}"
        );
    }
}

#[test]
fn an_unmarked_database_is_a_legacy_backup_only_when_legacy_is_allowed() {
    let conn = current_library();
    conn.pragma_update(None, "application_id", 0)
        .expect("no identity");
    conn.pragma_update(None, "user_version", 0)
        .expect("version");

    let error = validate_backup_database(&conn, false)
        .expect_err("not allowed")
        .to_string();
    assert_eq!(error, "database has no Tagrove application identity");
    assert_eq!(
        validate_backup_database(&conn, true).expect("an unmarked database is allowed as legacy"),
        BackupSchemaCompatibility::Legacy
    );
}

#[test]
fn a_backup_whose_tag_names_are_unique_only_case_sensitively_is_refused() {
    let conn = library_with_changed_declaration(
        "tags",
        "name TEXT NOT NULL UNIQUE COLLATE NOCASE",
        "name TEXT NOT NULL UNIQUE",
    );

    assert_eq!(
        rejection(&conn),
        "backup table tags is missing a required unique key"
    );
}

#[test]
fn a_backup_whose_asset_link_points_at_the_wrong_table_is_refused() {
    let conn = library_with_changed_declaration(
        "asset_tags",
        "FOREIGN KEY(asset_id) REFERENCES assets(id)",
        "FOREIGN KEY(asset_id) REFERENCES tags(id)",
    );

    assert_eq!(
        rejection(&conn),
        "backup table asset_tags is missing a required cascading foreign key"
    );
}

#[test]
fn a_backup_whose_asset_link_is_part_of_a_composite_foreign_key_is_refused() {
    // The parent key (id, path) is unique, so SQLite itself finds nothing wrong.
    let conn = library_with_declarations(|name, sql| match name {
        "assets" => format!("{sql}; CREATE UNIQUE INDEX assets_id_path ON assets(id, path)"),
        "asset_tags" => sql.replacen(
            "FOREIGN KEY(asset_id) REFERENCES assets(id)",
            "FOREIGN KEY(asset_id, tag_id) REFERENCES assets(id, path)",
            1,
        ),
        _ => sql.to_string(),
    });

    assert_eq!(
        rejection(&conn),
        "backup table asset_tags is missing a required cascading foreign key"
    );
}

#[test]
fn a_backup_whose_asset_link_foreign_key_names_the_wrong_column_is_refused() {
    let conn = library_with_changed_declaration(
        "asset_tags",
        "FOREIGN KEY(asset_id) REFERENCES assets(id)",
        "FOREIGN KEY(tag_id) REFERENCES assets(id)",
    );

    assert_eq!(
        rejection(&conn),
        "backup table asset_tags is missing a required cascading foreign key"
    );
}

#[test]
fn a_backup_whose_asset_link_does_not_cascade_is_refused() {
    let conn = library_with_changed_declaration(
        "asset_tags",
        "FOREIGN KEY(asset_id) REFERENCES assets(id) ON DELETE CASCADE",
        "FOREIGN KEY(asset_id) REFERENCES assets(id) ON DELETE NO ACTION",
    );

    assert_eq!(
        rejection(&conn),
        "backup table asset_tags is missing a required cascading foreign key"
    );
}

#[test]
fn a_backup_whose_startup_scan_flag_may_be_null_is_refused() {
    let conn = library_with_changed_declaration(
        "scan_roots",
        "auto_scan_on_startup INTEGER NOT NULL DEFAULT 0",
        "auto_scan_on_startup INTEGER DEFAULT 0",
    );

    assert_eq!(
        rejection(&conn),
        "backup column scan_roots.auto_scan_on_startup has incompatible constraints"
    );
}
