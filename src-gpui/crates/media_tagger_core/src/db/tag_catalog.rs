//! Reads and writes of tag definitions behind the `Backend` port (tags v2, stage 2):
//! tags with their definition (`TagInfo`), the rows of the tags page, icons, meta-tags,
//! categories, and renaming, merging and deleting a tag. The tables and the orphan rule
//! are in `tag_definitions.rs` (ADR 0076).
//!
//! Every write of a definition (style, category, icon, meta-tags) *defines* the tag: it
//! gets a `tag_meta` row, so it outlives its last asset. Writes that change what a
//! query returns (links, rename, merge, delete) bump the library revision `general` in
//! the same transaction; style, category and icon writes change no query and bump
//! nothing.

use rusqlite::types::Value;

use super::*;
use crate::models::{
    tag_errors, DeleteTagSummary, RenameTagSummary, SetTagMetaTagsSummary, TagCategory,
    TagCategoryFilter, TagCategoryMove, TagDefinitionPage, TagDefinitionRow, TagIcon, TagInfo,
    TagLinks,
};

/// The longest category name, in characters.
pub const MAX_TAG_CATEGORY_NAME_CHARS: usize = 64;

/// `library_metadata` key of the last icon version handed out. Versions are unique in
/// the library, so a client cache keyed by tag and version never shows an icon that
/// was replaced, cleared or merged away.
const TAG_ICON_VERSION_KEY: &str = "tag_icon_version";

/// The columns of a [`TagInfo`] for the alias `t` (`tags`) joined with `m`
/// (`tag_meta`). The icon version comes from the covering index, so a list of tags
/// never reads an icon's bytes.
const TAG_INFO_COLUMNS: &str = "t.id, t.name, m.category_id, m.text_color, m.bg_color,
    (SELECT i.version FROM tag_icons i INDEXED BY idx_tag_icons_version WHERE i.tag_id = t.id),
    (EXISTS (SELECT 1 FROM tag_links l WHERE l.tag_id = t.id)
     OR EXISTS (SELECT 1 FROM tag_links l WHERE l.meta_tag_id = t.id))";

const TAG_INFO_FROM: &str = "tags t LEFT JOIN tag_meta m ON m.tag_id = t.id";

/// The `FROM` of a page of tags ordered by name, with the same aliases as
/// [`TAG_INFO_FROM`]: the page is cut in a subquery over `inner_from` (`tags t`, or
/// [`TAG_INFO_FROM`] when `filter` names `m` too), and only the rows of the page are
/// joined with `tag_meta` (again) and get their columns and counts. Joining before
/// `LIMIT`/`OFFSET` would seek `tag_meta` and run the counts for every skipped row.
/// The arguments are the filter's, then the limit and the offset; the caller orders
/// the result by `t.name` again.
fn paged_tag_info_from(inner_from: &str, filter: &str) -> String {
    format!(
        "(SELECT t.id, t.name FROM {inner_from} {filter} ORDER BY t.name ASC LIMIT ? OFFSET ?) t
         LEFT JOIN tag_meta m ON m.tag_id = t.id"
    )
}

fn color(value: Option<i64>) -> Option<u32> {
    value.and_then(|value| u32::try_from(value).ok())
}

/// A [`TagInfo`] from the first seven columns of a row selected with
/// [`TAG_INFO_COLUMNS`].
fn tag_info(row: &rusqlite::Row<'_>) -> rusqlite::Result<TagInfo> {
    Ok(TagInfo {
        id: row.get(0)?,
        name: row.get(1)?,
        category_id: row.get(2)?,
        text_color: color(row.get(3)?),
        bg_color: color(row.get(4)?),
        icon_version: row.get(5)?,
        has_links: row.get(6)?,
    })
}

fn refused(text: &str) -> anyhow::Error {
    anyhow::anyhow!("{text}")
}

/// One tag with its definition, or `None` when no tag has the ID.
pub fn get_tag_info(conn: &Connection, tag_id: i64) -> anyhow::Result<Option<TagInfo>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {TAG_INFO_COLUMNS} FROM {TAG_INFO_FROM} WHERE t.id = ?1"
        ))?
        .query_row(params![tag_id], tag_info)
        .optional()?)
}

fn existing_tag(conn: &Connection, tag_id: i64) -> anyhow::Result<TagInfo> {
    get_tag_info(conn, tag_id)?.ok_or_else(|| refused(tag_errors::TAG_NOT_FOUND))
}

fn tags_where(conn: &Connection, sql_where: &str, id: i64) -> anyhow::Result<Vec<TagInfo>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {TAG_INFO_COLUMNS} FROM {TAG_INFO_FROM} WHERE {sql_where} ORDER BY t.name"
    ))?;
    let rows = stmt.query_map(params![id], tag_info)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Every tag in the library, ordered by name (`NOCASE`), in a single scan.
pub fn list_all_tags(conn: &Connection) -> anyhow::Result<Vec<TagInfo>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {TAG_INFO_COLUMNS} FROM {TAG_INFO_FROM} ORDER BY t.name ASC"
    ))?;
    let rows = stmt.query_map([], tag_info)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A page of tags, ordered by name (`NOCASE`), with a literal substring filter.
/// `limit` is clamped to 1..=200.
pub fn list_tags_page(
    conn: &Connection,
    query: &str,
    offset: i64,
    limit: i64,
) -> anyhow::Result<crate::models::TagListPage> {
    let safe_offset = offset.max(0);
    let safe_limit = limit.clamp(1, 200);
    let trimmed_query = query.trim();

    let (filter, args): (&str, Vec<Value>) = if trimmed_query.is_empty() {
        ("", Vec::new())
    } else {
        (
            "WHERE lower(t.name) LIKE ? ESCAPE '\\'",
            vec![Value::Text(tag_filter_like_pattern(trimmed_query))],
        )
    };
    let total = conn.query_row(
        &format!("SELECT COUNT(*) FROM tags t {filter}"),
        rusqlite::params_from_iter(args.iter()),
        |row| row.get::<_, i64>(0),
    )?;
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {TAG_INFO_COLUMNS} FROM {} ORDER BY t.name ASC",
        paged_tag_info_from("tags t", filter)
    ))?;
    let page_args = args
        .into_iter()
        .chain([Value::Integer(safe_limit), Value::Integer(safe_offset)]);
    let items = stmt
        .query_map(rusqlite::params_from_iter(page_args), tag_info)?
        .collect::<Result<_, _>>()?;
    Ok(crate::models::TagListPage { items, total })
}

/// A page of the tags page: tags with their definition, media count and meta-tag
/// count, filtered by a literal name substring and by category, ordered by name
/// (`NOCASE`). Every tag of `tags` is listed, also a defined one without assets.
/// `limit` is clamped to 1..=200; the counts are computed for the page's rows only.
pub fn list_tag_definitions(
    conn: &Connection,
    query: &str,
    category: TagCategoryFilter,
    offset: i64,
    limit: i64,
) -> anyhow::Result<TagDefinitionPage> {
    let mut predicates = Vec::new();
    let mut args = Vec::new();
    let trimmed_query = query.trim();
    if !trimmed_query.is_empty() {
        predicates.push("lower(t.name) LIKE ? ESCAPE '\\'");
        args.push(Value::Text(tag_filter_like_pattern(trimmed_query)));
    }
    match category {
        TagCategoryFilter::All => {}
        TagCategoryFilter::Uncategorized => predicates.push("m.category_id IS NULL"),
        TagCategoryFilter::Category(id) => {
            predicates.push("m.category_id = ?");
            args.push(Value::Integer(id));
        }
    }
    let filter = if predicates.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", predicates.join(" AND "))
    };
    // Only a category filter needs `tag_meta` before the page is cut, and then only
    // inside the page's subquery: the counts are computed for the page's rows.
    let inner_from = if category == TagCategoryFilter::All {
        "tags t"
    } else {
        TAG_INFO_FROM
    };
    let total = conn.query_row(
        &format!("SELECT COUNT(*) FROM {inner_from} {filter}"),
        rusqlite::params_from_iter(args.iter()),
        |row| row.get::<_, i64>(0),
    )?;
    let from = paged_tag_info_from(inner_from, &filter);
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {TAG_INFO_COLUMNS},
           (SELECT COUNT(*) FROM asset_tags a WHERE a.tag_id = t.id),
           (SELECT COUNT(*) FROM tag_links l WHERE l.tag_id = t.id)
         FROM {from}
         ORDER BY t.name ASC"
    ))?;
    let page_args = args.into_iter().chain([
        Value::Integer(limit.clamp(1, 200)),
        Value::Integer(offset.max(0)),
    ]);
    let items = stmt
        .query_map(rusqlite::params_from_iter(page_args), definition_row)?
        .collect::<Result<_, _>>()?;
    Ok(TagDefinitionPage { items, total })
}

fn definition_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TagDefinitionRow> {
    Ok(TagDefinitionRow {
        tag: tag_info(row)?,
        media_count: row.get(7)?,
        meta_tag_count: row.get(8)?,
    })
}

/// One row of the tags page, or `None` when no tag has the ID. Its media count is
/// what the delete confirmation shows.
pub fn get_tag_definition(
    conn: &Connection,
    tag_id: i64,
) -> anyhow::Result<Option<TagDefinitionRow>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {TAG_INFO_COLUMNS},
               (SELECT COUNT(*) FROM asset_tags a WHERE a.tag_id = t.id),
               (SELECT COUNT(*) FROM tag_links l WHERE l.tag_id = t.id)
             FROM {TAG_INFO_FROM} WHERE t.id = ?1"
        ))?
        .query_row(params![tag_id], definition_row)
        .optional()?)
}

/// The row of the tag named `name` (the tag rule of `utils/tags.rs`; case does not
/// matter), or `None` when no tag has the name. A name the rule refuses is an error.
pub fn find_tag_definition(
    conn: &Connection,
    name: &str,
) -> anyhow::Result<Option<TagDefinitionRow>> {
    let name = normalize_tag_name(name)?;
    match tag_id_by_name(conn, &name)? {
        Some(tag_id) => get_tag_definition(conn, tag_id),
        None => Ok(None),
    }
}

/// The direct meta-tags and members of a tag.
pub fn get_tag_links(conn: &Connection, tag_id: i64) -> anyhow::Result<TagLinks> {
    existing_tag(conn, tag_id)?;
    Ok(TagLinks {
        meta_tags: tags_where(
            conn,
            "t.id IN (SELECT meta_tag_id FROM tag_links WHERE tag_id = ?1)",
            tag_id,
        )?,
        members: tags_where(
            conn,
            "t.id IN (SELECT tag_id FROM tag_links WHERE meta_tag_id = ?1)",
            tag_id,
        )?,
    })
}

/// The stored icons of `tag_ids`; tags without an icon are left out. The caller
/// bounds the count.
pub fn get_tag_icons(conn: &Connection, tag_ids: &[i64]) -> anyhow::Result<Vec<TagIcon>> {
    let mut ids = tag_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let mut icons = Vec::with_capacity(ids.len());
    let mut stmt =
        conn.prepare_cached("SELECT tag_id, version, png FROM tag_icons WHERE tag_id = ?1")?;
    for id in ids {
        if let Some(icon) = stmt
            .query_row(params![id], |row| {
                Ok(TagIcon {
                    tag_id: row.get(0)?,
                    version: row.get(1)?,
                    png: row.get(2)?,
                })
            })
            .optional()?
        {
            icons.push(icon);
        }
    }
    Ok(icons)
}

fn ensure_category(conn: &Connection, category_id: i64) -> anyhow::Result<()> {
    let exists = conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM tag_categories WHERE id = ?1)")?
        .query_row(params![category_id], |row| row.get::<_, bool>(0))?;
    anyhow::ensure!(exists, "{}", tag_errors::CATEGORY_NOT_FOUND);
    Ok(())
}

/// Gives the tag a `tag_meta` row unless it has one.
pub(super) fn define_tag_in_tx(tx: &rusqlite::Transaction<'_>, tag_id: i64) -> anyhow::Result<()> {
    tx.prepare_cached("INSERT INTO tag_meta(tag_id) VALUES (?1) ON CONFLICT(tag_id) DO NOTHING")?
        .execute(params![tag_id])?;
    Ok(())
}

/// The ID of the tag named `name` (`NOCASE`).
pub(super) fn tag_id_by_name(conn: &Connection, name: &str) -> anyhow::Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE")?
        .query_row(params![name], |row| row.get(0))
        .optional()?)
}

/// One normalized, valid tag name (the rule of `utils/tags.rs`).
pub fn normalize_tag_name(name: &str) -> anyhow::Result<String> {
    let mut names = normalize_and_validate_tags(vec![name.to_string()])?;
    anyhow::ensure!(names.len() == 1, "Tag name cannot be empty");
    Ok(names.remove(0))
}

/// Creates a defined tag (a `tags` row and its `tag_meta` row) in `category_id`.
/// A name another tag has is refused with [`tag_errors::TAG_EXISTS`].
pub fn create_tag(
    conn: &mut Connection,
    name: &str,
    category_id: Option<i64>,
) -> anyhow::Result<TagInfo> {
    let name = normalize_tag_name(name)?;
    retry_immediate_transaction(conn, |tx| {
        if let Some(category_id) = category_id {
            ensure_category(tx, category_id)?;
        }
        anyhow::ensure!(
            tag_id_by_name(tx, &name)?.is_none(),
            "{}",
            tag_errors::TAG_EXISTS
        );
        tx.execute("INSERT INTO tags(name) VALUES (?1)", params![name])?;
        let tag_id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO tag_meta(tag_id, category_id) VALUES (?1, ?2)",
            params![tag_id, category_id],
        )?;
        existing_tag(tx, tag_id)
    })
}

/// Sets both colours of a tag (`None`: the category's or the theme's).
pub fn update_tag_style(
    conn: &mut Connection,
    tag_id: i64,
    text_color: Option<u32>,
    bg_color: Option<u32>,
) -> anyhow::Result<TagInfo> {
    retry_immediate_transaction(conn, |tx| {
        existing_tag(tx, tag_id)?;
        tx.execute(
            "INSERT INTO tag_meta(tag_id, text_color, bg_color) VALUES (?1, ?2, ?3)
             ON CONFLICT(tag_id) DO UPDATE SET
               text_color = excluded.text_color, bg_color = excluded.bg_color",
            params![tag_id, text_color, bg_color],
        )?;
        existing_tag(tx, tag_id)
    })
}

/// Puts a tag in a category, or in none.
pub fn set_tag_category(
    conn: &mut Connection,
    tag_id: i64,
    category_id: Option<i64>,
) -> anyhow::Result<TagInfo> {
    retry_immediate_transaction(conn, |tx| {
        existing_tag(tx, tag_id)?;
        if let Some(category_id) = category_id {
            ensure_category(tx, category_id)?;
        }
        tx.execute(
            "INSERT INTO tag_meta(tag_id, category_id) VALUES (?1, ?2)
             ON CONFLICT(tag_id) DO UPDATE SET category_id = excluded.category_id",
            params![tag_id, category_id],
        )?;
        existing_tag(tx, tag_id)
    })
}

/// Stores `png` (an encoded icon, at most [`MAX_TAG_ICON_BYTES`]) as the tag's icon
/// with a new version.
pub fn set_tag_icon(conn: &mut Connection, tag_id: i64, png: &[u8]) -> anyhow::Result<TagInfo> {
    anyhow::ensure!(
        png.len() <= MAX_TAG_ICON_BYTES,
        "{}",
        crate::models::tag_errors::ICON_FILE_TOO_LARGE
    );
    retry_immediate_transaction(conn, |tx| {
        existing_tag(tx, tag_id)?;
        set_tag_icon_in_tx(tx, tag_id, png)?;
        existing_tag(tx, tag_id)
    })
}

/// The write of [`set_tag_icon`] inside the caller's transaction: defines the tag and
/// stores the icon with a new version. The caller checked the tag and the size.
pub(super) fn set_tag_icon_in_tx(
    tx: &rusqlite::Transaction<'_>,
    tag_id: i64,
    png: &[u8],
) -> anyhow::Result<()> {
    define_tag_in_tx(tx, tag_id)?;
    let version: i64 = tx.query_row(
        "SELECT MAX(
           COALESCE((SELECT value FROM library_metadata WHERE key = ?1), 0),
           COALESCE((SELECT MAX(version) FROM tag_icons), 0)
         ) + 1",
        params![TAG_ICON_VERSION_KEY],
        |row| row.get(0),
    )?;
    tx.execute(
        "INSERT INTO library_metadata(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![TAG_ICON_VERSION_KEY, version],
    )?;
    tx.execute(
        "INSERT INTO tag_icons(tag_id, png, version) VALUES (?1, ?2, ?3)
         ON CONFLICT(tag_id) DO UPDATE SET png = excluded.png, version = excluded.version",
        params![tag_id, png, version],
    )?;
    Ok(())
}

/// Removes a tag's icon; the tag stays defined.
pub fn clear_tag_icon(conn: &mut Connection, tag_id: i64) -> anyhow::Result<TagInfo> {
    retry_immediate_transaction(conn, |tx| {
        existing_tag(tx, tag_id)?;
        tx.execute("DELETE FROM tag_icons WHERE tag_id = ?1", params![tag_id])?;
        existing_tag(tx, tag_id)
    })
}

/// Replaces the meta-tags of a tag with the tags named `names` (the tag rule of
/// `utils/tags.rs`). A name no tag has creates a defined tag. Refuses a
/// self-link ([`tag_errors::SELF_LINK`]) and a link that would close a cycle
/// ([`tag_errors::LINK_CYCLE`]); nothing is written then. A changed set bumps the
/// library revision `general`.
pub fn set_tag_meta_tags(
    conn: &mut Connection,
    tag_id: i64,
    names: &[String],
) -> anyhow::Result<SetTagMetaTagsSummary> {
    let names = normalize_and_validate_tags(names.to_vec())?;
    retry_immediate_transaction(conn, |tx| {
        existing_tag(tx, tag_id)?;
        let mut vocabulary_changed = false;
        let mut meta_ids = Vec::with_capacity(names.len());
        for name in &names {
            let meta_id = match tag_id_by_name(tx, name)? {
                Some(id) => id,
                None => {
                    tx.prepare_cached("INSERT INTO tags(name) VALUES (?1)")?
                        .execute(params![name])?;
                    let id = tx.last_insert_rowid();
                    define_tag_in_tx(tx, id)?;
                    vocabulary_changed = true;
                    id
                }
            };
            anyhow::ensure!(meta_id != tag_id, "{}", tag_errors::SELF_LINK);
            if !meta_ids.contains(&meta_id) {
                meta_ids.push(meta_id);
            }
        }
        if !meta_ids.is_empty() {
            define_tag_in_tx(tx, tag_id)?;
        }

        let mut before = {
            let mut stmt =
                tx.prepare_cached("SELECT meta_tag_id FROM tag_links WHERE tag_id = ?1")?;
            let rows = stmt.query_map(params![tag_id], |row| row.get::<_, i64>(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        tx.execute("DELETE FROM tag_links WHERE tag_id = ?1", params![tag_id])?;
        for meta_id in &meta_ids {
            anyhow::ensure!(
                !tag_link_would_cycle(tx, tag_id, *meta_id)?,
                "{}",
                tag_errors::LINK_CYCLE
            );
            tx.prepare_cached("INSERT INTO tag_links(tag_id, meta_tag_id) VALUES (?1, ?2)")?
                .execute(params![tag_id, meta_id])?;
        }
        before.sort_unstable();
        let mut after = meta_ids;
        after.sort_unstable();
        if after.is_empty() && !before.is_empty() {
            // Removing the last meta-tag from an asset-backed tag that has no
            // category, colours, icon, or remaining incoming link drops the
            // all-NULL tag_meta row so it does not linger as an empty definition.
            // Zero-asset defined tags keep their tag_meta row so they survive
            // orphan cleanup.
            tx.prepare_cached(
                "DELETE FROM tag_meta
                 WHERE tag_id = ?1
                   AND category_id IS NULL
                   AND text_color IS NULL
                   AND bg_color IS NULL
                   AND NOT EXISTS (SELECT 1 FROM tag_icons WHERE tag_id = ?1)
                   AND NOT EXISTS (SELECT 1 FROM tag_links WHERE meta_tag_id = ?1)
                   AND EXISTS (SELECT 1 FROM asset_tags WHERE tag_id = ?1)",
            )?
            .execute(params![tag_id])?;
        }
        let revision = if before == after {
            current_library_revision(tx)?
        } else {
            bump_library_revision_in_tx(tx)?
        };
        Ok(SetTagMetaTagsSummary {
            tag: existing_tag(tx, tag_id)?,
            meta_tags: tags_where(
                tx,
                "t.id IN (SELECT meta_tag_id FROM tag_links WHERE tag_id = ?1)",
                tag_id,
            )?,
            vocabulary_changed,
            revision,
        })
    })
}

fn category(row: &rusqlite::Row<'_>) -> rusqlite::Result<TagCategory> {
    Ok(TagCategory {
        id: row.get(0)?,
        name: row.get(1)?,
        position: row.get(2)?,
        text_color: color(row.get(3)?),
        bg_color: color(row.get(4)?),
    })
}

const CATEGORY_COLUMNS: &str = "id, name, position, text_color, bg_color";

/// Every category in field order (`position`, then ID).
pub fn list_tag_categories(conn: &Connection) -> anyhow::Result<Vec<TagCategory>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {CATEGORY_COLUMNS} FROM tag_categories ORDER BY position, id"
    ))?;
    let rows = stmt.query_map([], category)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn get_category(conn: &Connection, id: i64) -> anyhow::Result<TagCategory> {
    conn.prepare_cached(&format!(
        "SELECT {CATEGORY_COLUMNS} FROM tag_categories WHERE id = ?1"
    ))?
    .query_row(params![id], category)
    .optional()?
    .ok_or_else(|| refused(tag_errors::CATEGORY_NOT_FOUND))
}

/// A category name: trimmed, not blank, at most [`MAX_TAG_CATEGORY_NAME_CHARS`]
/// characters, no control character. Spaces inside are allowed.
pub fn normalize_category_name(name: &str) -> anyhow::Result<String> {
    let name = name.trim();
    anyhow::ensure!(
        !name.is_empty()
            && name.chars().count() <= MAX_TAG_CATEGORY_NAME_CHARS
            && !name.chars().any(char::is_control),
        "{}",
        tag_errors::CATEGORY_NAME_INVALID
    );
    Ok(name.to_string())
}

fn ensure_category_name_free(
    conn: &Connection,
    name: &str,
    except_id: Option<i64>,
) -> anyhow::Result<()> {
    let taken = conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM tag_categories
               WHERE name = ?1 COLLATE NOCASE AND id IS NOT ?2)",
        )?
        .query_row(params![name, except_id], |row| row.get::<_, bool>(0))?;
    anyhow::ensure!(!taken, "{}", tag_errors::CATEGORY_EXISTS);
    Ok(())
}

/// Numbers the categories 0, 1, 2… in their current order; returns their IDs in order.
fn renumber_categories(tx: &rusqlite::Transaction<'_>) -> anyhow::Result<Vec<i64>> {
    let ids = {
        let mut stmt = tx.prepare_cached("SELECT id FROM tag_categories ORDER BY position, id")?;
        let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    for (position, id) in ids.iter().enumerate() {
        tx.prepare_cached(
            "UPDATE tag_categories SET position = ?1 WHERE id = ?2 AND position IS NOT ?1",
        )?
        .execute(params![position as i64, id])?;
    }
    Ok(ids)
}

/// Adds a category after the last one.
pub fn create_tag_category(
    conn: &mut Connection,
    name: &str,
    text_color: Option<u32>,
    bg_color: Option<u32>,
) -> anyhow::Result<TagCategory> {
    let name = normalize_category_name(name)?;
    retry_immediate_transaction(conn, |tx| {
        ensure_category_name_free(tx, &name, None)?;
        let position = renumber_categories(tx)?.len() as i64;
        tx.execute(
            "INSERT INTO tag_categories(name, position, text_color, bg_color)
             VALUES (?1, ?2, ?3, ?4)",
            params![name, position, text_color, bg_color],
        )?;
        get_category(tx, tx.last_insert_rowid())
    })
}

/// Renames a category and sets its default colours.
pub fn update_tag_category(
    conn: &mut Connection,
    id: i64,
    name: &str,
    text_color: Option<u32>,
    bg_color: Option<u32>,
) -> anyhow::Result<TagCategory> {
    let name = normalize_category_name(name)?;
    retry_immediate_transaction(conn, |tx| {
        get_category(tx, id)?;
        ensure_category_name_free(tx, &name, Some(id))?;
        tx.execute(
            "UPDATE tag_categories SET name = ?2, text_color = ?3, bg_color = ?4 WHERE id = ?1",
            params![id, name, text_color, bg_color],
        )?;
        get_category(tx, id)
    })
}

/// Deletes a category; its tags stay, without a category. Returns how many tags it
/// had. The positions of the others stay dense.
pub fn delete_tag_category(conn: &mut Connection, id: i64) -> anyhow::Result<usize> {
    retry_immediate_transaction(conn, |tx| {
        get_category(tx, id)?;
        // Explicit, so it does not depend on the connection's foreign-key pragma.
        let uncategorized = tx.execute(
            "UPDATE tag_meta SET category_id = NULL WHERE category_id = ?1",
            params![id],
        )?;
        tx.execute("DELETE FROM tag_categories WHERE id = ?1", params![id])?;
        renumber_categories(tx)?;
        Ok(uncategorized)
    })
}

/// Moves a category one place up or down (nothing at either end); returns every
/// category in the new order.
pub fn move_tag_category(
    conn: &mut Connection,
    id: i64,
    direction: TagCategoryMove,
) -> anyhow::Result<Vec<TagCategory>> {
    retry_immediate_transaction(conn, |tx| {
        get_category(tx, id)?;
        let ids = renumber_categories(tx)?;
        let index = ids
            .iter()
            .position(|candidate| *candidate == id)
            .expect("the category exists");
        let neighbour = match direction {
            TagCategoryMove::Up => index.checked_sub(1),
            TagCategoryMove::Down => (index + 1 < ids.len()).then_some(index + 1),
        };
        if let Some(neighbour) = neighbour {
            let mut swap =
                tx.prepare_cached("UPDATE tag_categories SET position = ?1 WHERE id = ?2")?;
            swap.execute(params![neighbour as i64, id])?;
            swap.execute(params![index as i64, ids[neighbour]])?;
        }
        list_tag_categories(tx)
    })
}

fn tag_asset_count(tx: &rusqlite::Transaction<'_>, tag_id: i64) -> anyhow::Result<usize> {
    let count: i64 = tx
        .prepare_cached("SELECT COUNT(*) FROM asset_tags WHERE tag_id = ?1")?
        .query_row(params![tag_id], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// Renames a tag to `new_name` (the tag rule of `utils/tags.rs`). When another
/// tag has the name, the two merge into that tag: it gets the renamed tag's assets, its
/// definition is merged as canonicalization merges duplicates (the kept tag wins every
/// conflict, links that would become a self-link or a cycle are dropped;
/// `merge_tag_definition_in_tx`) and the renamed tag is deleted. One transaction;
/// bumps `general` unless nothing changed.
pub fn rename_tag(
    conn: &mut Connection,
    tag_id: i64,
    new_name: &str,
) -> anyhow::Result<RenameTagSummary> {
    let new_name = normalize_tag_name(new_name)?;
    let new_name = new_name.as_str();
    retry_immediate_transaction(conn, |tx| {
        let current = existing_tag(tx, tag_id)?;
        let assets_updated = tag_asset_count(tx, tag_id)?;
        let keeper = tx
            .prepare_cached("SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE AND id <> ?2")?
            .query_row(params![new_name, tag_id], |row| row.get::<_, i64>(0))
            .optional()?;
        let Some(keeper_id) = keeper else {
            if current.name == new_name {
                return Ok(RenameTagSummary {
                    tag: current,
                    merged: false,
                    assets_updated: 0,
                    revision: current_library_revision(tx)?,
                });
            }
            tx.execute(
                "UPDATE tags SET name = ?1 WHERE id = ?2",
                params![new_name, tag_id],
            )?;
            return Ok(RenameTagSummary {
                tag: existing_tag(tx, tag_id)?,
                merged: false,
                assets_updated,
                revision: bump_library_revision_in_tx(tx)?,
            });
        };
        // An asset that carries both keeps one assignment.
        tx.execute(
            "UPDATE assets SET tag_count =
               (SELECT COUNT(*) FROM asset_tags x WHERE x.asset_id = assets.id)
               - EXISTS (SELECT 1 FROM asset_tags k WHERE k.asset_id = assets.id AND k.tag_id = ?2)
             WHERE id IN (SELECT asset_id FROM asset_tags WHERE tag_id = ?1)",
            params![tag_id, keeper_id],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO asset_tags(asset_id, tag_id)
             SELECT asset_id, ?2 FROM asset_tags WHERE tag_id = ?1",
            params![tag_id, keeper_id],
        )?;
        tx.execute("DELETE FROM asset_tags WHERE tag_id = ?1", params![tag_id])?;
        merge_tag_definition_in_tx(tx, keeper_id, tag_id)?;
        tx.execute("DELETE FROM tags WHERE id = ?1", params![tag_id])?;
        Ok(RenameTagSummary {
            tag: existing_tag(tx, keeper_id)?,
            merged: true,
            assets_updated,
            revision: bump_library_revision_in_tx(tx)?,
        })
    })
}

/// Deletes a tag: removes it from every asset and deletes its definition, icon and
/// links. One transaction; bumps `general`.
pub fn delete_tag(conn: &mut Connection, tag_id: i64) -> anyhow::Result<DeleteTagSummary> {
    retry_immediate_transaction(conn, |tx| {
        existing_tag(tx, tag_id)?;
        let assets_updated = tx.execute(
            "UPDATE assets SET tag_count =
               (SELECT COUNT(*) FROM asset_tags x WHERE x.asset_id = assets.id) - 1
             WHERE id IN (SELECT asset_id FROM asset_tags WHERE tag_id = ?1)",
            params![tag_id],
        )?;
        // Explicit, so it does not depend on the connection's foreign-key pragma.
        tx.execute("DELETE FROM asset_tags WHERE tag_id = ?1", params![tag_id])?;
        tx.execute(
            "DELETE FROM tag_links WHERE tag_id = ?1 OR meta_tag_id = ?1",
            params![tag_id],
        )?;
        tx.execute("DELETE FROM tag_icons WHERE tag_id = ?1", params![tag_id])?;
        tx.execute("DELETE FROM tag_meta WHERE tag_id = ?1", params![tag_id])?;
        tx.execute("DELETE FROM tags WHERE id = ?1", params![tag_id])?;
        Ok(DeleteTagSummary {
            assets_updated,
            revision: bump_library_revision_in_tx(tx)?,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::NewAsset;

    fn open() -> Connection {
        let conn = Connection::open_in_memory().expect("db");
        conn.pragma_update(None, "foreign_keys", "ON")
            .expect("foreign keys");
        init_schema(&conn).expect("schema");
        conn
    }

    fn asset(conn: &Connection, path: &str) -> i64 {
        upsert_asset(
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
        conn.query_row("SELECT id FROM assets WHERE path = ?1", [path], |row| {
            row.get(0)
        })
        .unwrap()
    }

    fn tag(conn: &Connection, name: &str) -> i64 {
        tag_id_by_name(conn, name)
            .unwrap()
            .unwrap_or_else(|| panic!("tag {name}"))
    }

    fn tags(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_string()).collect()
    }

    fn revision(conn: &Connection) -> i64 {
        current_library_revision(conn).unwrap()
    }

    fn error_text<T: std::fmt::Debug>(result: anyhow::Result<T>) -> String {
        result.expect_err("refused").to_string()
    }

    fn tag_count(conn: &Connection, asset_id: i64) -> i64 {
        conn.query_row(
            "SELECT tag_count FROM assets WHERE id = ?1",
            [asset_id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn sweep(conn: &Connection) {
        conn.execute(DELETE_ORPHAN_TAGS_SQL, []).unwrap();
    }

    fn png(byte: u8) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.push(byte);
        bytes
    }

    #[test]
    fn a_list_of_tags_carries_each_definition_and_reads_no_icon_bytes() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        set_asset_tags(&conn, a, &tags(&["cat", "dog", "pet"])).unwrap();
        let people = create_tag_category(&mut conn, "People", None, None).unwrap();
        let id = tag(&conn, "cat");
        update_tag_style(&mut conn, id, Some(0xff0000ff), None).unwrap();
        let id = tag(&conn, "cat");
        set_tag_category(&mut conn, id, Some(people.id)).unwrap();
        let id = tag(&conn, "cat");
        let icon = set_tag_icon(&mut conn, id, &png(1)).unwrap();
        let id = tag(&conn, "dog");
        set_tag_meta_tags(&mut conn, id, &tags(&["pet"])).unwrap();

        let page = list_tags_page(&conn, "", 0, 10).unwrap();
        assert_eq!(page.total, 3);
        assert_eq!(page.names(), ["cat", "dog", "pet"]);
        assert_eq!(
            page.items[0],
            TagInfo {
                id: tag(&conn, "cat"),
                name: "cat".into(),
                category_id: Some(people.id),
                text_color: Some(0xff0000ff),
                bg_color: None,
                icon_version: icon.icon_version,
                has_links: false,
            }
        );
        assert!(icon.icon_version.is_some());
        assert!(page.items[1].has_links && page.items[2].has_links);
        assert_eq!(page.items[2].icon_version, None);
        assert_eq!(list_tags_page(&conn, "D", 0, 10).unwrap().names(), ["dog"]);

        // The icon version is read from the covering index, never from the table.
        let sql = format!("EXPLAIN QUERY PLAN SELECT {TAG_INFO_COLUMNS} FROM {TAG_INFO_FROM}");
        let mut stmt = conn.prepare(&sql).unwrap();
        let steps = stmt
            .query_map([], |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let icon_steps: Vec<_> = steps.iter().filter(|step| step.contains(" i ")).collect();
        assert!(
            !icon_steps.is_empty()
                && icon_steps
                    .iter()
                    .all(|step| step.contains("COVERING INDEX idx_tag_icons_version")),
            "{steps:?}"
        );
    }

    #[test]
    fn init_schema_replaces_a_foreign_object_named_like_the_icon_version_index() {
        // A restored backup may already have an index of that name on another table.
        let conn = Connection::open_in_memory().expect("db");
        conn.pragma_update(None, "foreign_keys", "ON")
            .expect("foreign keys");
        init_schema(&conn).expect("schema");
        conn.execute_batch(
            "DROP INDEX idx_tag_icons_version;
             CREATE INDEX idx_tag_icons_version ON tags(name);",
        )
        .unwrap();
        init_schema(&conn).expect("schema again");

        assert!(list_tags_page(&conn, "", 0, 10).is_ok());
        let (table, columns): (String, Vec<String>) = {
            let table = conn
                .query_row(
                    "SELECT tbl_name FROM sqlite_master WHERE name = 'idx_tag_icons_version'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            let mut stmt = conn
                .prepare(
                    "SELECT name FROM pragma_index_info('idx_tag_icons_version') ORDER BY seqno",
                )
                .unwrap();
            let columns = stmt
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            (table, columns)
        };
        assert_eq!(table, "tag_icons");
        assert_eq!(columns, ["tag_id", "version"]);
    }

    #[test]
    fn a_page_of_tags_joins_the_definition_only_for_its_own_rows() {
        let conn = open();
        let plan = |inner_from: &str, filter: &str, args: &[i64]| {
            let sql = format!(
                "EXPLAIN QUERY PLAN SELECT {TAG_INFO_COLUMNS},
                   (SELECT COUNT(*) FROM asset_tags a WHERE a.tag_id = t.id),
                   (SELECT COUNT(*) FROM tag_links l WHERE l.tag_id = t.id)
                 FROM {} ORDER BY t.name ASC",
                paged_tag_info_from(inner_from, filter)
            );
            let mut stmt = conn.prepare(&sql).unwrap();
            stmt.query_map(rusqlite::params_from_iter(args), |row| {
                row.get::<_, String>(3)
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
        };
        // The page is cut in a co-routine of its own (the planner may not flatten a
        // subquery with a limit into the join), whatever the filter. The outer query
        // scans that co-routine, reads `tag_meta` by its key for the rows it yields
        // and runs the correlated counts there, never before the page is cut.
        for (name, steps) in [
            ("all", plan("tags t", "", &[5, 0])),
            (
                "category",
                plan(TAG_INFO_FROM, "WHERE m.category_id = ?", &[1, 5, 0]),
            ),
            (
                "uncategorized",
                plan(TAG_INFO_FROM, "WHERE m.category_id IS NULL", &[5, 0]),
            ),
        ] {
            let at = |wanted: &dyn Fn(&str) -> bool, from: usize| {
                steps[from..]
                    .iter()
                    .position(|step| wanted(step))
                    .map(|index| index + from)
                    .unwrap_or_else(|| panic!("{name}: no such step in {steps:?}"))
            };
            let co_routine = at(&|step| step.contains("CO-ROUTINE"), 0);
            let outer = at(&|step| step == "SCAN t", co_routine + 1);
            assert!(
                steps[co_routine..outer]
                    .iter()
                    .all(|step| !step.contains("CORRELATED")),
                "{name}: {steps:?}"
            );
            let meta = at(
                &|step| step.contains("SEARCH m USING INTEGER PRIMARY KEY"),
                outer,
            );
            let counts = at(
                &|step| step.contains("asset_tags") || step.contains("idx_asset_tags"),
                outer,
            );
            assert!(meta > outer && counts > outer, "{name}: {steps:?}");
        }
    }

    #[test]
    fn the_tags_page_filters_by_name_and_category_with_counts() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        let b = asset(&conn, "/m/b.jpg");
        set_asset_tags(&conn, a, &tags(&["anna", "berlin", "zoo"])).unwrap();
        set_asset_tags(&conn, b, &tags(&["anna"])).unwrap();
        let people = create_tag_category(&mut conn, "People", None, None).unwrap();
        let places = create_tag_category(&mut conn, "Places", None, None).unwrap();
        let id = tag(&conn, "anna");
        set_tag_category(&mut conn, id, Some(people.id)).unwrap();
        let id = tag(&conn, "berlin");
        set_tag_category(&mut conn, id, Some(places.id)).unwrap();
        // A defined tag without assets is listed too.
        create_tag(&mut conn, "Bob", Some(people.id)).unwrap();
        let id = tag(&conn, "anna");
        set_tag_meta_tags(&mut conn, id, &tags(&["person", "human"])).unwrap();

        let all = list_tag_definitions(&conn, "", TagCategoryFilter::All, 0, 50).unwrap();
        let rows: Vec<_> = all
            .items
            .iter()
            .map(|row| (row.tag.name.as_str(), row.media_count, row.meta_tag_count))
            .collect();
        assert_eq!(
            rows,
            [
                ("anna", 2, 2),
                ("berlin", 1, 0),
                ("bob", 0, 0),
                ("human", 0, 0),
                ("person", 0, 0),
                ("zoo", 1, 0)
            ]
        );
        assert_eq!(all.total, 6);

        let names = |query: &str, category| {
            let page = list_tag_definitions(&conn, query, category, 0, 50).unwrap();
            let names: Vec<_> = page.items.into_iter().map(|row| row.tag.name).collect();
            (names, page.total)
        };
        assert_eq!(
            names("", TagCategoryFilter::Category(people.id)),
            (tags(&["anna", "bob"]), 2)
        );
        assert_eq!(
            names("", TagCategoryFilter::Uncategorized),
            (tags(&["human", "person", "zoo"]), 3)
        );
        assert_eq!(
            names("B", TagCategoryFilter::All),
            (tags(&["berlin", "bob"]), 2)
        );
        assert_eq!(names("%", TagCategoryFilter::All), (Vec::new(), 0));
        let second = list_tag_definitions(&conn, "", TagCategoryFilter::All, 2, 2).unwrap();
        assert_eq!(second.total, 6);
        assert_eq!(second.items[0].tag.name, "bob");
        assert_eq!(second.items.len(), 2);

        let anna = get_tag_definition(&conn, tag(&conn, "anna"))
            .unwrap()
            .unwrap();
        assert_eq!((anna.media_count, anna.meta_tag_count), (2, 2));
        assert_eq!(get_tag_definition(&conn, 9999).unwrap(), None);
    }

    #[test]
    fn a_created_tag_is_defined_and_outlives_the_orphan_sweep() {
        let mut conn = open();
        let revision_before = revision(&conn);
        let created = create_tag(&mut conn, "  Blond ", None).unwrap();
        assert_eq!(created, TagInfo::plain(created.id, "blond"));
        sweep(&conn);
        assert!(get_tag_info(&conn, created.id).unwrap().is_some());
        assert_eq!(revision(&conn), revision_before, "no query changes");

        assert_eq!(
            error_text(create_tag(&mut conn, "BLOND", None)),
            tag_errors::TAG_EXISTS
        );
        assert_eq!(
            error_text(create_tag(&mut conn, "red", Some(42))),
            tag_errors::CATEGORY_NOT_FOUND
        );
        assert!(error_text(create_tag(&mut conn, "two words", None)).contains("Invalid tag"));
        assert!(create_tag(&mut conn, "  ", None).is_err());
        assert_eq!(list_tags_page(&conn, "", 0, 10).unwrap().names(), ["blond"]);
    }

    #[test]
    fn style_and_category_writes_define_the_tag_and_change_no_query() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        set_asset_tags(&conn, a, &tags(&["cat"])).unwrap();
        let cat = tag(&conn, "cat");
        let people = create_tag_category(&mut conn, "People", Some(1), Some(2)).unwrap();
        let before = revision(&conn);

        let styled = update_tag_style(&mut conn, cat, Some(0x112233ff), Some(0)).unwrap();
        assert_eq!(
            (styled.text_color, styled.bg_color),
            (Some(0x112233ff), Some(0))
        );
        let filed = set_tag_category(&mut conn, cat, Some(people.id)).unwrap();
        assert_eq!(filed.category_id, Some(people.id));
        assert_eq!(filed.text_color, Some(0x112233ff), "the style stays");
        let cleared = update_tag_style(&mut conn, cat, None, None).unwrap();
        assert_eq!((cleared.text_color, cleared.bg_color), (None, None));
        assert_eq!(cleared.category_id, Some(people.id), "the category stays");
        assert_eq!(revision(&conn), before);

        assert_eq!(
            error_text(set_tag_category(&mut conn, cat, Some(99))),
            tag_errors::CATEGORY_NOT_FOUND
        );
        assert_eq!(
            error_text(update_tag_style(&mut conn, 99, None, None)),
            tag_errors::TAG_NOT_FOUND
        );
        // Defined: the tag outlives its last asset.
        set_asset_tags(&conn, a, &[]).unwrap();
        sweep(&conn);
        assert_eq!(get_tag_info(&conn, cat).unwrap().unwrap().name, "cat");
    }

    #[test]
    fn icon_versions_are_unique_in_the_library_and_icons_are_read_in_batches() {
        let mut conn = open();
        let first = create_tag(&mut conn, "first", None).unwrap().id;
        let second = create_tag(&mut conn, "second", None).unwrap().id;

        let v1 = set_tag_icon(&mut conn, first, &png(1))
            .unwrap()
            .icon_version
            .unwrap();
        let v2 = set_tag_icon(&mut conn, second, &png(2))
            .unwrap()
            .icon_version
            .unwrap();
        assert!(v2 > v1);
        assert_eq!(
            clear_tag_icon(&mut conn, second).unwrap().icon_version,
            None
        );
        // Clearing the newest icon does not hand its version out again.
        let v3 = set_tag_icon(&mut conn, second, &png(3))
            .unwrap()
            .icon_version
            .unwrap();
        assert!(v3 > v2);
        let v4 = set_tag_icon(&mut conn, first, &png(4))
            .unwrap()
            .icon_version
            .unwrap();
        assert!(v4 > v3);

        let icons = get_tag_icons(&conn, &[second, 999, first, second]).unwrap();
        assert_eq!(
            icons,
            [
                TagIcon {
                    tag_id: first,
                    version: v4,
                    png: png(4)
                },
                TagIcon {
                    tag_id: second,
                    version: v3,
                    png: png(3)
                }
            ]
        );
        assert_eq!(
            error_text(set_tag_icon(
                &mut conn,
                first,
                &vec![0; MAX_TAG_ICON_BYTES + 1]
            )),
            tag_errors::ICON_FILE_TOO_LARGE
        );
        assert_eq!(
            error_text(set_tag_icon(&mut conn, 999, &png(5))),
            tag_errors::TAG_NOT_FOUND
        );
        let before = revision(&conn);
        clear_tag_icon(&mut conn, first).unwrap();
        assert_eq!(revision(&conn), before);
    }

    #[test]
    fn meta_tags_replace_the_set_create_defined_tags_and_refuse_cycles() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        set_asset_tags(&conn, a, &tags(&["dana"])).unwrap();
        let dana = tag(&conn, "dana");
        let before = revision(&conn);

        let linked = set_tag_meta_tags(&mut conn, dana, &tags(&["blond", "person"])).unwrap();
        assert!(linked.vocabulary_changed);
        assert!(linked.tag.has_links);
        let metas: Vec<_> = linked.meta_tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(metas, ["blond", "person"]);
        assert!(linked.revision > before, "links change queries");
        let blond = tag(&conn, "blond");
        assert_eq!(
            get_tag_links(&conn, blond).unwrap(),
            TagLinks {
                meta_tags: Vec::new(),
                members: vec![get_tag_info(&conn, dana).unwrap().unwrap()],
            }
        );

        // The same set again changes nothing.
        let again = set_tag_meta_tags(&mut conn, dana, &tags(&["person", "blond"])).unwrap();
        assert!(!again.vocabulary_changed);
        assert_eq!(again.revision, linked.revision);

        // blond > light, then light > dana would close dana > blond > light > dana.
        set_tag_meta_tags(&mut conn, blond, &tags(&["light"])).unwrap();
        let light = tag(&conn, "light");
        let state = |conn: &Connection| {
            let mut stmt = conn
                .prepare("SELECT tag_id, meta_tag_id FROM tag_links ORDER BY 1, 2")
                .unwrap();
            stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        let links = state(&conn);
        let revision_before = revision(&conn);
        assert_eq!(
            error_text(set_tag_meta_tags(&mut conn, light, &tags(&["new", "dana"]))),
            tag_errors::LINK_CYCLE
        );
        assert_eq!(
            error_text(set_tag_meta_tags(&mut conn, light, &tags(&["light"]))),
            tag_errors::SELF_LINK
        );
        assert_eq!(state(&conn), links, "a refused write changes nothing");
        assert_eq!(tag_id_by_name(&conn, "new").unwrap(), None);
        assert_eq!(revision(&conn), revision_before);

        // Removing the links leaves the created meta-tags defined while the
        // originally undefined asset-backed tag is no longer pinned by an
        // empty tag_meta row once its last asset is removed.
        set_tag_meta_tags(&mut conn, dana, &[]).unwrap();
        set_tag_meta_tags(&mut conn, blond, &[]).unwrap();
        set_asset_tags(&conn, a, &[]).unwrap();
        sweep(&conn);
        assert_eq!(
            list_tags_page(&conn, "", 0, 10).unwrap().names(),
            ["blond", "light", "person"]
        );
        assert_eq!(
            error_text(set_tag_meta_tags(&mut conn, 999, &[])),
            tag_errors::TAG_NOT_FOUND
        );
    }

    #[test]
    fn empty_meta_tags_do_not_leave_an_all_null_tag_meta_row_on_an_undefined_tag() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        set_asset_tags(&conn, a, &tags(&["cat", "styled"])).unwrap();
        let cat = tag(&conn, "cat");
        let styled = tag(&conn, "styled");
        let has_tag_meta = |conn: &Connection, id: i64| -> bool {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM tag_meta WHERE tag_id = ?1)",
                [id],
                |row| row.get(0),
            )
            .unwrap()
        };

        // Saving an empty list on an undefined tag creates no tag_meta row.
        let before = revision(&conn);
        let noop = set_tag_meta_tags(&mut conn, cat, &[]).unwrap();
        assert_eq!(noop.revision, before);
        assert!(!has_tag_meta(&conn, cat));

        // Adding a meta-tag defines the tag and bumps the revision; removing
        // that last meta-tag removes the all-NULL tag_meta row again.
        let linked = set_tag_meta_tags(&mut conn, cat, &tags(&["blond"])).unwrap();
        assert!(linked.revision > before);
        assert!(has_tag_meta(&conn, cat));
        let cleared = set_tag_meta_tags(&mut conn, cat, &[]).unwrap();
        assert!(cleared.revision > linked.revision);
        assert!(!has_tag_meta(&conn, cat));
        let meta_row: (Option<i64>, Option<i64>, Option<i64>, Option<i64>) = conn
            .query_row(
                "SELECT tm.tag_id, tm.category_id, tm.text_color, tm.bg_color
                 FROM tags t LEFT JOIN tag_meta tm ON tm.tag_id = t.id
                 WHERE t.name = 'cat'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(meta_row, (None, None, None, None));

        // A tag with a real definition (style/category/icon) keeps its tag_meta row
        // when its last meta-tag is removed.
        update_tag_style(&mut conn, styled, Some(0xff0000ff), None).unwrap();
        set_tag_meta_tags(&mut conn, styled, &tags(&["blond"])).unwrap();
        set_tag_meta_tags(&mut conn, styled, &[]).unwrap();
        assert!(has_tag_meta(&conn, styled));

        // An explicitly created zero-asset tag also keeps its tag_meta row after
        // adding and removing a meta-tag so it survives orphan cleanup.
        let manual = create_tag(&mut conn, "manual", None).unwrap().id;
        set_tag_meta_tags(&mut conn, manual, &tags(&["blond"])).unwrap();
        set_tag_meta_tags(&mut conn, manual, &[]).unwrap();
        assert!(has_tag_meta(&conn, manual));

        set_asset_tags(&conn, a, &[]).unwrap();
        sweep(&conn);
        assert_eq!(
            list_tags_page(&conn, "", 0, 10).unwrap().names(),
            ["blond", "manual", "styled"]
        );
    }

    #[test]
    fn categories_keep_dense_positions_and_a_deleted_one_leaves_its_tags_uncategorized() {
        let mut conn = open();
        let names = |conn: &Connection| {
            list_tag_categories(conn)
                .unwrap()
                .into_iter()
                .map(|category| (category.name, category.position))
                .collect::<Vec<_>>()
        };
        let people = create_tag_category(&mut conn, " People ", Some(0xff), None).unwrap();
        assert_eq!((people.name.as_str(), people.position), ("People", 0));
        let places = create_tag_category(&mut conn, "Places to go", None, None).unwrap();
        let things = create_tag_category(&mut conn, "Things", None, Some(7)).unwrap();
        assert_eq!(things.position, 2);
        assert_eq!(
            error_text(create_tag_category(&mut conn, "people", None, None)),
            tag_errors::CATEGORY_EXISTS
        );
        for invalid in ["   ", "a\tb", &"x".repeat(MAX_TAG_CATEGORY_NAME_CHARS + 1)] {
            assert_eq!(
                error_text(create_tag_category(&mut conn, invalid, None, None)),
                tag_errors::CATEGORY_NAME_INVALID
            );
        }

        let renamed =
            update_tag_category(&mut conn, places.id, "Places", Some(1), Some(2)).unwrap();
        assert_eq!(
            (renamed.name.as_str(), renamed.text_color, renamed.bg_color),
            ("Places", Some(1), Some(2))
        );
        assert_eq!(
            error_text(update_tag_category(
                &mut conn, places.id, "THINGS", None, None
            )),
            tag_errors::CATEGORY_EXISTS
        );
        update_tag_category(&mut conn, places.id, "PLACES", Some(1), Some(2)).unwrap();

        let moved = move_tag_category(&mut conn, things.id, TagCategoryMove::Up).unwrap();
        let order: Vec<_> = moved.iter().map(|c| c.id).collect();
        assert_eq!(order, [people.id, things.id, places.id]);
        move_tag_category(&mut conn, people.id, TagCategoryMove::Up).unwrap();
        move_tag_category(&mut conn, places.id, TagCategoryMove::Down).unwrap();
        assert_eq!(
            names(&conn),
            [
                ("People".into(), 0),
                ("Things".into(), 1),
                ("PLACES".into(), 2)
            ]
        );

        let anna = create_tag(&mut conn, "anna", Some(people.id)).unwrap().id;
        let bob = create_tag(&mut conn, "bob", Some(people.id)).unwrap().id;
        let car = create_tag(&mut conn, "car", Some(things.id)).unwrap().id;
        assert_eq!(delete_tag_category(&mut conn, people.id).unwrap(), 2);
        assert_eq!(names(&conn), [("Things".into(), 0), ("PLACES".into(), 1)]);
        for id in [anna, bob] {
            assert_eq!(get_tag_info(&conn, id).unwrap().unwrap().category_id, None);
        }
        assert_eq!(
            get_tag_info(&conn, car).unwrap().unwrap().category_id,
            Some(things.id)
        );
        sweep(&conn);
        assert_eq!(list_tags_page(&conn, "", 0, 10).unwrap().total, 3);
        assert_eq!(
            error_text(delete_tag_category(&mut conn, people.id)),
            tag_errors::CATEGORY_NOT_FOUND
        );
        assert_eq!(
            error_text(move_tag_category(
                &mut conn,
                people.id,
                TagCategoryMove::Down
            )),
            tag_errors::CATEGORY_NOT_FOUND
        );
    }

    #[test]
    fn moving_a_category_down_swaps_it_with_the_next_one_and_the_last_stays() {
        let mut conn = open();
        let first = create_tag_category(&mut conn, "First", None, None).unwrap();
        let second = create_tag_category(&mut conn, "Second", None, None).unwrap();
        let third = create_tag_category(&mut conn, "Third", None, None).unwrap();
        let order = |categories: Vec<TagCategory>| -> Vec<i64> {
            categories.iter().map(|category| category.id).collect()
        };

        let moved = move_tag_category(&mut conn, first.id, TagCategoryMove::Down).unwrap();
        assert_eq!(order(moved), [second.id, first.id, third.id]);
        let moved = move_tag_category(&mut conn, first.id, TagCategoryMove::Down).unwrap();
        assert_eq!(order(moved), [second.id, third.id, first.id]);
        let moved = move_tag_category(&mut conn, first.id, TagCategoryMove::Down).unwrap();
        assert_eq!(order(moved), [second.id, third.id, first.id]);
        let positions: Vec<_> = list_tag_categories(&conn)
            .unwrap()
            .iter()
            .map(|category| category.position)
            .collect();
        assert_eq!(positions, [0, 1, 2]);
    }

    #[test]
    fn a_tag_is_found_by_its_normalized_name() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        set_asset_tags(&conn, a, &tags(&["cat"])).unwrap();
        let cat = tag(&conn, "cat");
        create_tag(&mut conn, "dana", None).unwrap();

        let found = find_tag_definition(&conn, " CAT ").unwrap().unwrap();
        assert_eq!((found.tag.id, found.media_count), (cat, 1));
        assert_eq!(
            find_tag_definition(&conn, "dana")
                .unwrap()
                .unwrap()
                .media_count,
            0
        );
        assert_eq!(find_tag_definition(&conn, "blond").unwrap(), None);
        assert!(find_tag_definition(&conn, "two words").is_err());
        assert!(find_tag_definition(&conn, "  ").is_err());
    }

    #[test]
    fn renaming_a_tag_keeps_its_id_and_bumps_the_revision() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        set_asset_tags(&conn, a, &tags(&["cat"])).unwrap();
        let cat = tag(&conn, "cat");
        let before = revision(&conn);

        let same = rename_tag(&mut conn, cat, "cat").unwrap();
        assert_eq!(
            (same.merged, same.assets_updated, same.revision),
            (false, 0, before)
        );

        let renamed = rename_tag(&mut conn, cat, "kitten").unwrap();
        assert_eq!(renamed.tag.id, cat);
        assert_eq!(renamed.tag.name, "kitten");
        assert_eq!((renamed.merged, renamed.assets_updated), (false, 1));
        assert!(renamed.revision > before);
        assert_eq!(list_asset_tags(&conn, a).unwrap(), ["kitten"]);
        assert_eq!(
            error_text(rename_tag(&mut conn, 999, "x")),
            tag_errors::TAG_NOT_FOUND
        );
    }

    #[test]
    fn renaming_onto_an_existing_name_merges_assets_definitions_and_links() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        let b = asset(&conn, "/m/b.jpg");
        let c = asset(&conn, "/m/c.jpg");
        set_asset_tags(&conn, a, &tags(&["kitty", "cat", "x"])).unwrap();
        set_asset_tags(&conn, b, &tags(&["kitty"])).unwrap();
        set_asset_tags(&conn, c, &tags(&["cat"])).unwrap();
        let (kitty, cat) = (tag(&conn, "kitty"), tag(&conn, "cat"));
        let people = create_tag_category(&mut conn, "Animals", None, None).unwrap();
        update_tag_style(&mut conn, kitty, Some(1), Some(2)).unwrap();
        set_tag_category(&mut conn, kitty, Some(people.id)).unwrap();
        update_tag_style(&mut conn, cat, Some(9), None).unwrap();
        set_tag_icon(&mut conn, kitty, &png(1)).unwrap();
        // kitty > pet, kitty > cat (a self-link after the merge, dropped),
        // member > kitty and cat > animal.
        set_tag_meta_tags(&mut conn, kitty, &tags(&["pet", "cat"])).unwrap();
        set_tag_meta_tags(&mut conn, cat, &tags(&["animal"])).unwrap();
        create_tag(&mut conn, "member", None).unwrap();
        let id = tag(&conn, "member");
        set_tag_meta_tags(&mut conn, id, &tags(&["kitty"])).unwrap();
        let before = revision(&conn);

        let merged = rename_tag(&mut conn, kitty, " CAT ").unwrap();
        assert!(merged.merged);
        assert_eq!(merged.assets_updated, 2);
        assert!(merged.revision > before);
        assert_eq!(merged.tag.id, cat);
        // The kept tag wins: its text colour stays, the rest comes from the renamed tag.
        assert_eq!(
            (
                merged.tag.text_color,
                merged.tag.bg_color,
                merged.tag.category_id
            ),
            (Some(9), Some(2), Some(people.id))
        );
        assert!(merged.tag.icon_version.is_some());
        assert_eq!(get_tag_info(&conn, kitty).unwrap(), None);
        assert_eq!(list_asset_tags(&conn, a).unwrap(), ["cat", "x"]);
        assert_eq!(list_asset_tags(&conn, b).unwrap(), ["cat"]);
        assert_eq!(list_asset_tags(&conn, c).unwrap(), ["cat"]);
        assert_eq!((tag_count(&conn, a), tag_count(&conn, b)), (2, 1));
        let links = get_tag_links(&conn, cat).unwrap();
        let metas: Vec<_> = links.meta_tags.iter().map(|t| t.name.as_str()).collect();
        let members: Vec<_> = links.members.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(metas, ["animal", "pet"]);
        assert_eq!(members, ["member"]);
        let fk_violation = conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap();
        assert!(!fk_violation);
    }

    #[test]
    fn deleting_a_tag_removes_it_from_every_asset_with_its_definition() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        let b = asset(&conn, "/m/b.jpg");
        set_asset_tags(&conn, a, &tags(&["cat", "dog"])).unwrap();
        set_asset_tags(&conn, b, &tags(&["cat"])).unwrap();
        let cat = tag(&conn, "cat");
        set_tag_icon(&mut conn, cat, &png(1)).unwrap();
        set_tag_meta_tags(&mut conn, cat, &tags(&["pet"])).unwrap();
        let id = tag(&conn, "dog");
        set_tag_meta_tags(&mut conn, id, &tags(&["cat"])).unwrap();
        let before = revision(&conn);

        let deleted = delete_tag(&mut conn, cat).unwrap();
        assert_eq!(deleted.assets_updated, 2);
        assert!(deleted.revision > before);
        assert_eq!(list_asset_tags(&conn, a).unwrap(), ["dog"]);
        assert!(list_asset_tags(&conn, b).unwrap().is_empty());
        assert_eq!((tag_count(&conn, a), tag_count(&conn, b)), (1, 0));
        for table in ["tag_meta", "tag_icons"] {
            let rows: i64 = conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE tag_id = ?1"),
                    [cat],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(rows, 0, "{table}");
        }
        let links: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tag_links WHERE tag_id = ?1 OR meta_tag_id = ?1",
                [cat],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(links, 0);
        assert_eq!(get_tag_info(&conn, cat).unwrap(), None);
        assert_eq!(
            error_text(delete_tag(&mut conn, cat)),
            tag_errors::TAG_NOT_FOUND
        );
    }

    #[test]
    fn a_tag_write_creates_new_tags_in_the_given_category_only() {
        let mut conn = open();
        let a = asset(&conn, "/m/a.jpg");
        set_asset_tags(&conn, a, &tags(&["old"])).unwrap();
        let people = create_tag_category(&mut conn, "People", None, None).unwrap();

        let saved = set_asset_tags_in_category_with_revision(
            &mut conn,
            a,
            &tags(&["old", "anna"]),
            Some(people.id),
        )
        .unwrap();
        assert_eq!(saved.tags, ["anna", "old"]);
        assert!(saved.vocabulary_changed);
        assert_eq!(
            get_tag_info(&conn, tag(&conn, "anna"))
                .unwrap()
                .unwrap()
                .category_id,
            Some(people.id)
        );
        assert_eq!(
            get_tag_info(&conn, tag(&conn, "old"))
                .unwrap()
                .unwrap()
                .category_id,
            None,
            "an existing tag keeps its category"
        );

        assert_eq!(
            error_text(set_asset_tags_in_category_with_revision(
                &mut conn,
                a,
                &tags(&["new"]),
                Some(99)
            )),
            tag_errors::CATEGORY_NOT_FOUND
        );
        assert_eq!(list_asset_tags(&conn, a).unwrap(), ["anna", "old"]);
        assert_eq!(tag_id_by_name(&conn, "new").unwrap(), None);
    }
}
