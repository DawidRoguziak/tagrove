//! The meta-tag semantics of search (ADR 0078): closures in the query, the widened
//! tag impact of writes and the plan of the filtered statement.

use rusqlite::Connection;

use super::{
    filtered_order_query, init_schema, list_ordered_asset_ids_with_meta,
    merge_asset_tags_bulk_with_revision, merge_tags_into_selection_in_tx,
    query_dependency_revision, set_asset_tags_with_revision, set_tag_meta_tags, upsert_asset,
    AssetMetaFilter, FilteredOrderQuery,
};
use crate::models::{NewAsset, TagQueryImpact};

/// A library of `count` assets with no tags; asset `n` is at `/library/n.png`.
fn library(count: i64) -> Connection {
    let conn = Connection::open_in_memory().expect("db");
    conn.pragma_update(None, "foreign_keys", "ON")
        .expect("foreign keys");
    init_schema(&conn).expect("schema");
    for id in 1..=count {
        upsert_asset(
            &conn,
            &NewAsset {
                path: format!("/library/{id}.png"),
                kind: "image".into(),
                size_bytes: 1,
                modified_at: id,
                width: None,
                height: None,
                duration_ms: None,
                thumb_path: None,
            },
        )
        .expect("asset");
    }
    conn
}

fn tag(conn: &mut Connection, asset_id: i64, tags: &[&str]) {
    let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
    set_asset_tags_with_revision(conn, asset_id, &tags).expect("tags");
}

fn tag_id(conn: &Connection, name: &str) -> i64 {
    conn.query_row("SELECT id FROM tags WHERE name = ?1", [name], |row| {
        row.get(0)
    })
    .unwrap_or_else(|_| panic!("tag {name}"))
}

/// Gives `tag` the meta-tags `metas` through the port's writer.
fn link(conn: &mut Connection, tag: &str, metas: &[&str]) {
    let id = tag_id(conn, tag);
    let metas: Vec<String> = metas.iter().map(|meta| (*meta).to_owned()).collect();
    set_tag_meta_tags(conn, id, &metas).expect("links");
}

fn strings(tags: &[&str]) -> Vec<String> {
    tags.iter().map(|tag| (*tag).to_owned()).collect()
}

/// The matching asset IDs, ascending.
fn search(conn: &Connection, include: &[&str], exclude: &[&str]) -> Vec<i64> {
    let mut ids = list_ordered_asset_ids_with_meta(
        conn,
        &strings(include),
        &strings(exclude),
        None,
        false,
        None,
    )
    .expect("query");
    ids.sort_unstable();
    ids
}

#[test]
fn a_meta_tag_finds_its_members_transitively_and_a_member_only_itself() {
    let mut conn = library(4);
    tag(&mut conn, 1, &["dana"]);
    tag(&mut conn, 2, &["blond"]);
    tag(&mut conn, 3, &["light"]);
    tag(&mut conn, 4, &["cat"]);
    link(&mut conn, "dana", &["blond"]);
    link(&mut conn, "blond", &["light"]);

    assert_eq!(search(&conn, &["light"], &[]), [1, 2, 3]);
    assert_eq!(search(&conn, &["blond"], &[]), [1, 2]);
    assert_eq!(search(&conn, &["dana"], &[]), [1]);
    assert_eq!(search(&conn, &["cat"], &[]), [4]);
}

#[test]
fn a_diamond_matches_each_asset_once() {
    let mut conn = library(3);
    tag(&mut conn, 1, &["dana"]);
    tag(&mut conn, 2, &["person"]);
    tag(&mut conn, 3, &["cat"]);
    link(&mut conn, "dana", &["blond", "person"]);
    link(&mut conn, "blond", &["thing"]);
    link(&mut conn, "person", &["thing"]);

    assert_eq!(search(&conn, &["thing"], &[]), [1, 2]);
    let ids = list_ordered_asset_ids_with_meta(&conn, &strings(&["thing"]), &[], None, false, None)
        .unwrap();
    assert_eq!(ids.len(), 2, "{ids:?}");
}

#[test]
fn an_exclusion_drops_the_whole_closure() {
    let mut conn = library(4);
    tag(&mut conn, 1, &["dana"]);
    tag(&mut conn, 2, &["blond"]);
    tag(&mut conn, 3, &["light"]);
    tag(&mut conn, 4, &["cat"]);
    link(&mut conn, "dana", &["blond"]);
    link(&mut conn, "blond", &["light"]);

    assert_eq!(search(&conn, &[], &["blond"]), [3, 4]);
    assert_eq!(search(&conn, &[], &["light"]), [4]);
    assert_eq!(search(&conn, &[], &["dana"]), [2, 3, 4]);
    assert_eq!(search(&conn, &["light"], &["dana"]), [2, 3]);
    // An unknown excluded tag filters nothing; an unknown included one matches nothing.
    assert_eq!(search(&conn, &[], &["absent"]), [1, 2, 3, 4]);
    assert!(search(&conn, &["absent"], &[]).is_empty());
    assert!(search(&conn, &["light", "absent"], &[]).is_empty());
}

#[test]
fn two_included_meta_tags_with_overlapping_closures_are_anded() {
    let mut conn = library(5);
    // dana is in both closures through a single assignment, which the former
    // count of matching assignments (HAVING COUNT(*) = 2) missed.
    tag(&mut conn, 1, &["dana"]);
    tag(&mut conn, 2, &["cara"]);
    tag(&mut conn, 3, &["blond", "person"]);
    tag(&mut conn, 4, &["cara", "person"]);
    tag(&mut conn, 5, &["blond"]);
    link(&mut conn, "dana", &["blond", "person"]);
    link(&mut conn, "cara", &["blond"]);

    assert_eq!(search(&conn, &["blond", "person"], &[]), [1, 3, 4]);
    assert_eq!(search(&conn, &["person", "blond"], &[]), [1, 3, 4]);
    assert_eq!(search(&conn, &["blond", "blond"], &[]), [1, 2, 3, 4, 5]);
    assert_eq!(search(&conn, &["blond", "person"], &["cara"]), [1, 3]);
}

#[test]
fn names_match_without_regard_to_case() {
    let mut conn = library(2);
    tag(&mut conn, 1, &["dana"]);
    tag(&mut conn, 2, &["cat"]);
    link(&mut conn, "dana", &["blond"]);

    assert_eq!(search(&conn, &["BLOND"], &[]), [1]);
    assert_eq!(search(&conn, &["Blond"], &["DANA"]), Vec::<i64>::new());
    assert_eq!(search(&conn, &[], &["Blond"]), [2]);
}

#[test]
fn an_exact_tag_count_counts_direct_tags_only() {
    let mut conn = library(3);
    tag(&mut conn, 1, &["dana"]);
    tag(&mut conn, 2, &["dana", "blond"]);
    link(&mut conn, "dana", &["blond", "person"]);

    let count = |tag_count| {
        let mut ids = list_ordered_asset_ids_with_meta(
            &conn,
            &[],
            &[],
            None,
            false,
            Some(&AssetMetaFilter::HasNoTags { tag_count }),
        )
        .unwrap();
        ids.sort_unstable();
        ids
    };
    assert_eq!(count(0), [3]);
    assert_eq!(count(1), [1]);
    assert_eq!(count(2), [2]);
}

#[test]
fn a_tag_write_widens_its_impact_to_the_meta_tags_of_the_changed_tags() {
    let mut conn = library(3);
    tag(&mut conn, 1, &["dana"]);
    link(&mut conn, "dana", &["blond"]);
    link(&mut conn, "blond", &["light"]);
    conn.execute("INSERT INTO tags(name) VALUES ('cara')", [])
        .unwrap();
    link(&mut conn, "cara", &["light"]);

    let before = query_dependency_revision(&conn, &["tag:light".into()]).unwrap();
    let added = set_asset_tags_with_revision(&mut conn, 2, &strings(&["dana", "cat"])).unwrap();
    assert_eq!(
        added.query_impact,
        TagQueryImpact::Tags {
            changed_tags: strings(&["blond", "cat", "dana", "light"]),
            tag_count_changed: true,
        }
    );
    // The markers of the meta-tags are bumped with the write, so a session of
    // `light` goes stale without depending on its members.
    for name in ["tag:blond", "tag:light", "tag:dana"] {
        assert_eq!(
            query_dependency_revision(&conn, &[name.into()]).unwrap(),
            added.revision,
            "{name}"
        );
    }
    assert!(added.revision > before);
    assert!(query_dependency_revision(&conn, &["tag:cara".into()]).unwrap() < added.revision);

    let plain = set_asset_tags_with_revision(&mut conn, 3, &strings(&["cat"])).unwrap();
    assert_eq!(
        plain.query_impact,
        TagQueryImpact::Tags {
            changed_tags: strings(&["cat"]),
            tag_count_changed: true,
        }
    );
    // Removing a member widens as well.
    let removed = set_asset_tags_with_revision(&mut conn, 2, &strings(&["cat"])).unwrap();
    assert_eq!(
        removed.query_impact,
        TagQueryImpact::Tags {
            changed_tags: strings(&["blond", "dana", "light"]),
            tag_count_changed: true,
        }
    );

    let (_, _, bulk, _) =
        merge_asset_tags_bulk_with_revision(&mut conn, &[2, 3], &strings(&["blond"])).unwrap();
    assert_eq!(
        bulk,
        TagQueryImpact::Tags {
            changed_tags: strings(&["blond", "light"]),
            tag_count_changed: true,
        }
    );

    let tx = conn.transaction().unwrap();
    let selection = merge_tags_into_selection_in_tx(&tx, &[1, 2, 3], &strings(&["cara"])).unwrap();
    tx.commit().unwrap();
    assert_eq!(
        selection.query_impact,
        TagQueryImpact::Tags {
            changed_tags: strings(&["cara", "light"]),
            tag_count_changed: true,
        }
    );
    assert_eq!(
        query_dependency_revision(&conn, &["tag:light".into()]).unwrap(),
        selection.revision
    );
}

/// `EXPLAIN QUERY PLAN` of the statement(s) `filtered_order_query` builds.
fn plan(conn: &Connection, include: &[&str], exclude: &[&str]) -> Vec<String> {
    let FilteredOrderQuery::Filtered {
        sql,
        values,
        excluded_ids_query,
        ..
    } = filtered_order_query(
        conn,
        &strings(include),
        &strings(exclude),
        None,
        false,
        None,
    )
    .unwrap()
    else {
        panic!("a filtered statement");
    };
    let mut steps = Vec::new();
    for (stmt_sql, stmt_values) in std::iter::once((sql.as_str(), values.as_slice())).chain(
        excluded_ids_query
            .as_ref()
            .map(|q| (q.sql.as_str(), q.values.as_slice())),
    ) {
        let mut stmt = conn
            .prepare(&format!("EXPLAIN QUERY PLAN {stmt_sql}"))
            .unwrap();
        let rows = stmt
            .query_map(rusqlite::params_from_iter(stmt_values.iter()), |row| {
                row.get(3)
            })
            .unwrap();
        for row in rows {
            steps.push(row.unwrap());
        }
    }
    steps
}

#[test]
fn the_closure_and_the_assignments_are_read_through_indexes() {
    // A library big enough that the statistics favour searches over scans.
    let mut conn = library(2_000);
    conn.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 500)
         INSERT INTO tags(name) SELECT 'tag-' || i FROM n;
         INSERT INTO asset_tags(asset_id, tag_id)
           SELECT a.id, (a.id * 7) % 500 + 1 FROM assets a;
         INSERT INTO tag_links(tag_id, meta_tag_id)
           SELECT id, id + 1 FROM tags WHERE id < 400;",
    )
    .unwrap();
    tag(&mut conn, 1, &["dana"]);
    tag(&mut conn, 2, &["blond", "person"]);
    link(&mut conn, "dana", &["blond", "person"]);
    conn.execute_batch("ANALYZE").unwrap();
    for (include, exclude) in [
        (&["blond"][..], &[][..]),
        (&["blond", "person"][..], &[][..]),
        (&[][..], &["blond"][..]),
        (&["person"][..], &["dana"][..]),
    ] {
        let steps = plan(&conn, include, exclude);
        assert!(
            steps
                .iter()
                .any(|step| step.contains("idx_tag_links_meta (meta_tag_id=?)")),
            "{steps:?}"
        );
        assert!(
            steps
                .iter()
                .any(|step| step.contains("idx_asset_tags_tag_asset (tag_id=?)")),
            "{steps:?}"
        );
        assert!(
            steps.iter().all(|step| !step.starts_with("SCAN tag_links")
                && !step.starts_with("SCAN asset_tags")
                && !step.starts_with("SCAN l")),
            "{steps:?}"
        );
    }
    // The filtered statement for unknown exclusions only is the index path.
    assert!(matches!(
        filtered_order_query(&conn, &[], &strings(&["absent"]), None, false, None).unwrap(),
        FilteredOrderQuery::Unfiltered
    ));
}

#[test]
fn favorites_and_exclusions_stream_covering_sort_indexes_and_preserve_displaced_group_order() {
    let mut conn = library(200);
    // Favorite a subset and place several assets into media groups whose newest
    // member is either excluded or unfavorited so buckets are displaced.
    conn.execute_batch(
        "UPDATE assets SET is_favorite = 1 WHERE id IN (10, 20, 30, 50, 80, 120);
         UPDATE assets SET media_group_key = 'grp-a', media_group_order = 1 WHERE id = 20;
         UPDATE assets SET media_group_key = 'grp-a', media_group_order = 2 WHERE id = 150;
         UPDATE assets SET media_group_key = 'grp-b', media_group_order = 1 WHERE id = 30;
         UPDATE assets SET media_group_key = 'grp-b', media_group_order = 2 WHERE id = 120;",
    )
    .unwrap();
    tag(&mut conn, 150, &["hide"]);
    tag(&mut conn, 120, &["hide"]);
    conn.execute_batch("ANALYZE;").unwrap();

    // 1. favorites_only streams COVERING INDEX idx_assets_favorites_sort with no temp B-tree.
    let FilteredOrderQuery::Filtered { sql, values, .. } =
        filtered_order_query(&conn, &[], &[], None, true, None).unwrap()
    else {
        panic!("expected filtered query for favorites");
    };
    let fav_plan: String = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap()
        .query_map(rusqlite::params_from_iter(values.iter()), |row| {
            row.get::<_, String>(3)
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        fav_plan.contains("COVERING INDEX idx_assets_favorites_sort")
            && !fav_plan.contains("TEMP B-TREE"),
        "favorites_only must stream covering partial index:\n{fav_plan}"
    );

    // 2. exclude_tag streams COVERING INDEX idx_assets_sort_key with no temp B-tree.
    let FilteredOrderQuery::Filtered {
        sql,
        values,
        excluded_ids_query,
        ..
    } = filtered_order_query(&conn, &[], &strings(&["hide"]), None, false, None).unwrap()
    else {
        panic!("expected filtered query for exclusion");
    };
    assert!(excluded_ids_query.is_some());
    let exc_plan: String = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap()
        .query_map(rusqlite::params_from_iter(values.iter()), |row| {
            row.get::<_, String>(3)
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        exc_plan.contains("COVERING INDEX idx_assets_sort_key")
            && !exc_plan.contains("TEMP B-TREE"),
        "exclude_tag must stream covering sort key index:\n{exc_plan}"
    );

    // 3. Displaced group 'grp-a' (150 unfavorited, only 20 favorited) shifts down to
    // modified_at(20) instead of staying at modified_at(150); 'grp-b' stays at 120,
    // with member 30 (order 1) before member 120 (order 2).
    let fav_ids = list_ordered_asset_ids_with_meta(&conn, &[], &[], None, true, None).unwrap();
    assert_eq!(fav_ids, vec![30, 120, 80, 50, 20, 10]);

    // Excluding 'hide' removes 120 and 150, displacing both 'grp-b' (to 30) and 'grp-a' (to 20).
    let fav_exc_ids =
        list_ordered_asset_ids_with_meta(&conn, &[], &strings(&["hide"]), None, true, None)
            .unwrap();
    assert_eq!(fav_exc_ids, vec![80, 50, 30, 20, 10]);
}
