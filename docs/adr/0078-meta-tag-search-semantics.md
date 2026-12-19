# 0078: Meta-tag search semantics

- Status: Accepted; covering excluded-tag anti-join moved to Rust `ExcludedIdSet` by [ADR 0091](0091-favorites-sort-index-and-covering-excluded-tag-scans.md)
- Date: 2026-12-05
- Areas: database, query sessions, search, client query impact
- Related: [database](../subsystems/database.md#filter-semantics), [search, tags and media groups](../subsystems/search-tags-and-media-groups.md#meta-tags-in-search), [library query and gallery](../subsystems/library-query-and-gallery.md#the-query-model), plan [tags v2](../plans/tags-v2/README.md) (stage 3), [ADR 0004](0004-trigger-maintained-gallery-sort-keys.md), [ADR 0076](0076-tag-definitions-schema-version-4-and-the-orphan-rule.md), [ADR 0077](0077-tag-definitions-on-the-backend-port.md), [ADR 0091](0091-favorites-sort-index-and-covering-excluded-tag-scans.md)

## Context

[ADR 0076](0076-tag-definitions-schema-version-4-and-the-orphan-rule.md) stores meta-tags as `tag_links(tag_id, meta_tag_id)`: `dana` has the meta-tag `blond`. The plan's decision 3 makes them part of search: searching `blond` also finds the assets tagged `dana`, transitively, and excluding `-blond` also hides them. Nothing is assigned to assets. Until now an included tag list was `a.id IN (SELECT asset_id FROM asset_tags WHERE tag_id IN (…) GROUP BY asset_id HAVING COUNT(*) = n)` and the exclusion `a.id NOT IN (SELECT asset_id FROM asset_tags WHERE tag_id IN (…))` ([ADR 0004](0004-trigger-maintained-gallery-sort-keys.md)). A count of matching assignments is wrong as soon as two included tags have overlapping groups: an asset tagged only `dana` is in the groups of both `blond` and `person` with one assignment.

A query session is a snapshot of ordered IDs that stays current while the `query_revision:` markers it depends on are unchanged (`general`, `favorites`, `tag_count`, `tag:<name>`); tag writes bump only `tag:<name>` of the tags whose assignments changed, and the client restarts its query only when the write's `TagQueryImpact` names a tag of its applied filters. With meta-tags, a write on `dana` changes the result of a search for `blond`, which neither mechanism sees.

The scale target is 1,000,000 assets; links are expected in the thousands (people, families of characters).

## Options considered

1. **The closure in the query, computed by recursive CTEs of the same statement; one semi-join per included tag; the write widens its impact to the meta-tags above the changed tags.** Chosen.
2. **A correlated `EXISTS(SELECT 1 FROM asset_tags … AND tag_id IN G(T))` per included tag**, the plan's first wording. Same meaning as a semi-join, but SQLite evaluates it per row of `assets`: in the measurement below it did not finish within minutes for a 5,000-member family over 1M assets. Rejected for the uncorrelated form `a.id IN (SELECT asset_id … WHERE tag_id IN (SELECT id FROM G(T)))`, which is the same predicate because `asset_id` is `NOT NULL`.
3. **The session depends on the `tag:<name>` markers of every member of every closure** (the plan's first wording). Correct, but every page, position, ID-range and sections read checks the dependency revision with lookups of 500 keys, so a family of thousands of members makes each of those reads dozens of statements, and the client would still need its own rule (a `has_links` flag from `TagInfo` in its known tags, which it does not hold before plan stage 4 and which can be stale). Rejected for option 1's widened impact.
4. **The client refreshes whenever its filter has a tag and a changed tag has links** (the plan's `has_links` rule). Coarse (a write on any linked tag restarts every tag query) and depends on the client's vocabulary being current. Rejected: the core answers exactly which tag queries the write can change.
5. **A materialized closure table** (`tag_closure(tag_id, member_id)`, rebuilt when links change). Saves the recursive CTE, but the measurement shows the CTE costs 1.4 ms for a 5,000-member family; the cost of a wide family is the set of assets carrying any member, which a closure table does not remove. Kept as a fallback only if deep link graphs turn out slow; it would need its own ADR.

## Decision

- **Closure.** For an included or excluded tag `T`, `G(T) = {T} ∪ {A : A has a meta-tag in G(T)}`, transitively. It is a recursive CTE of the filtered statement (`meta_tag_closure_cte` in `db/queries.rs`): seeded with `T`'s ID, each step a search of `idx_tag_links_meta (meta_tag_id=?)`, `UNION` so every tag is visited once (the recursion also ends on a cyclic link set, which the writers and the backup check refuse). Names resolve to IDs with `tags.name` `COLLATE NOCASE`. Because the closures are part of the statement, they are read in the session's read transaction with its revision and rows.
- **Inclusion.** Each distinct included tag adds `a.id IN (SELECT asset_id FROM asset_tags WHERE tag_id IN (SELECT id FROM included_k))`, ANDed (`filtered_order_query`). The assignments are read through `idx_asset_tags_tag_asset (tag_id=?)`. An unknown included tag has an empty closure and the result is empty, as before. Two names for one tag are one clause.
- **Exclusion.** The excluded tags share one closure; `a.id NOT IN (SELECT asset_id FROM asset_tags WHERE tag_id IN (SELECT id FROM excluded))` drops every asset carrying any tag of it. Unknown excluded names are dropped; with none left, the filter disappears.
- **Unchanged.** `tags`/`tags:N` count direct assignments (`assets.tag_count`), `gN:` and the unfiltered query are as before, and so are the ordering, paging, timeline sections and ID ranges, which all read the session vector this statement builds.
- **Widened impact.** `bump_tag_revision`, the only writer of `tag:<name>` markers, first adds to a `TagQueryImpact::Tags` every tag reachable from a changed tag over links (`tag_id` → `meta_tag_id`, transitively; `widen_impact_to_meta_tags` in `db/query_revisions.rs`, primary-key searches of `tag_links`). Those are exactly the tags `M` with a changed tag in `G(M)`. Their markers are bumped in the same transaction and the widened impact is what the write returns (single, bulk and selection-spec tag writes alike). A session keeps depending on the tags its filter names; a session of `blond` goes stale when `dana` is written.
- **Link, rename and delete writes** bump `general` in their transaction ([ADR 0077](0077-tag-definitions-on-the-backend-port.md)); every session depends on it, so a changed closure never leaves a session current.
- **Client.** `query_impact.rs` keeps its name match: a widened impact names the meta-tag the filter holds, so a filter on `blond` restarts after a write on `dana`, and writes on plain tags keep the cheap rule.

## Consequences

- `TagQueryImpact::Tags.changed_tags` now means "tags whose search result the write can change": the changed tags and every meta-tag above them. The serialized shape is unchanged.
- The cost of a family of thousands of members (about 2.2× a plain tag with the same matches, 227 ms against 103 ms for 364,500 matches) is accepted: such families are rare, an inclusion stays under the 300 ms target for a first page (an exclusion of that family takes 489 ms against 335 ms for excluding a plain tag of the same size, 1.5×), and small families and chains cost the same as a plain tag. If it matters later, the next step is to collect and sort the matching asset IDs in Rust and pass them back to SQLite through `rusqlite`'s `array` feature (no new crate), under a new ADR.
- A new writer of tag assignments must report its impact through `bump_tag_revision` (or bump `general`); a scoped bump of `tag:<name>` elsewhere would miss the meta-tags.
- Measurement (`tests/measure/meta_tag_search.rs`, release build, 1,000,000 assets, 20,000 vocabulary tags with 0–3 per asset, 10,000 links: 50 chains of 21 tags, a family of 5,000 members, one of 3,000 members overlapping it in 2,000, ten of 100; first page = session build plus its first page after a revision bump, median of 7):

  | Query | Matches | First page | ID range of the whole result |
  | --- | --- | --- | --- |
  | plain tag `large` | 364,500 | 103 ms | 0.16 ms |
  | meta-tag `family-wide` (5,001 tags) | 364,500 | 227 ms | 0.16 ms |
  | plain tag `common` | 200,000 | 91 ms | 0.09 ms |
  | plain tag `rare` | 5,000 | 5.9 ms | 0.01 ms |
  | meta-tag of a 100-member family | 7,500 | 5.1 ms | 0.01 ms |
  | top of a 21-tag chain | 1,500 | 1.9 ms | < 0.01 ms |
  | `-large` | 635,500 | 335 ms | 0.29 ms |
  | `-family-wide` | 635,500 | 489 ms | 0.29 ms |
  | `-common` | 800,000 | 407 ms | 0.35 ms |
  | `family-wide family-mid` (overlapping) | 162,500 | 266 ms | 0.08 ms |
  | `family-wide common` | 72,900 | 189 ms | 0.04 ms |
  | `family-wide -family-mid` | 202,000 | 289 ms | 0.09 ms |

  A page read stays at 0.1–0.2 ms. The statement alone for `common` takes 47 ms in the new form against 57 ms for the former `HAVING COUNT(*)` form. A tag write at the bottom of a chain, widened to 20 meta-tags, takes 0.3 ms. The closure of the 5,000-member family is read in 1.4 ms and its 375,000 assignments in 10.5 ms; the extra time of a wide family (about 115 ms at 364,500 matches) is SQLite building the set of matching asset IDs from assignments that do not come in asset order, which a sorted subquery, a `DISTINCT` join or a scan of `assets` with a probe did not improve (148–227 ms). A query on a family of thousands of member tags therefore costs about twice a plain tag with the same number of matches; small families and chains cost the same as a plain tag.
- Tests: `db/meta_tag_search_tests.rs` (transitive chain, diamond, exclusion of a closure, two included meta-tags with overlapping closures, case-insensitive names, `tags:N` on direct tags only, the widened impact of single, bulk and selection writes and its markers, the plan's index searches), `services/asset_query_service.rs` (`a_meta_tag_session_follows_link_changes_and_member_writes`), the port test `a_search_for_a_meta_tag_finds_its_members_and_a_member_write_reports_the_meta_tag` and `library/query_impact.rs` in the client.
