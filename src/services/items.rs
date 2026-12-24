//! Items (parts, assemblies, documents, software) and their search.

use chrono::Utc;
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::ids::{ItemId, ProjectId, RevisionId};
use crate::{
    auth::Actor,
    domain::{self, Classification, ItemType, LifecycleState, ProjectVisibility, Role},
    error::{AppError, AppResult},
    models::{Item, ItemSummary, Revision, WhereUsed, WhereUsedLevel},
    services::{
        access, attributes, audit, files, notifications, projects, revisions, simulations,
        thumbnails, Page,
    },
};

pub(crate) const ITEM_SELECT: &str = "
    SELECT i.id, i.number, i.item_type, i.unit, i.project_id, p.code AS project_code,
           i.created_by, u.display_name AS created_by_name, i.created_at, i.classification,
           i.owner_id, ou.display_name AS owner_name, i.folder,
           i.archived_at, au.display_name AS archived_by_name, i.archive_reason
    FROM items i
    LEFT JOIN projects p ON p.id = i.project_id
    JOIN users u ON u.id = i.created_by
    JOIN users ou ON ou.id = i.owner_id
    LEFT JOIN users au ON au.id = i.archived_by";

#[derive(Clone, Debug, Default)]
pub struct ItemFilter {
    /// Free text matched against number, name and description.
    pub query: Option<String>,
    pub item_type: Option<ItemType>,
    pub project_id: Option<Uuid>,
    /// State of the latest revision.
    pub state: Option<LifecycleState>,
    /// CAD program (`cadformat::SYSTEMS` id): only items whose latest revision
    /// has a file of one of its formats.
    pub system: Option<String>,
    pub classification: Option<Classification>,
    /// Custom attribute key: only items whose latest revision has a value
    /// matching `attribute_value` (see `domain::parse_attribute_condition`).
    pub attribute: Option<String>,
    pub attribute_value: Option<String>,
    /// Simulations whose latest revision has a result value in this state
    /// (see `domain::ResultFilter`), optionally only for values whose name
    /// contains `result_name`.
    pub result: Option<domain::ResultFilter>,
    pub result_name: Option<String>,
    /// Archived items: left out by default (`domain::ArchivedFilter`).
    pub archived: domain::ArchivedFilter,
    /// Only these items (`None`: all): which of some items a list shows,
    /// for the live updates of a list page ([`matching`]).
    pub only: Option<Vec<Uuid>>,
}

impl ItemFilter {
    /// The search text when it is the only condition – no type, group, state,
    /// CAD program, classification, attribute or result filter. A search like
    /// that which finds nothing lists similar items instead (#583).
    pub fn text_only(&self) -> Option<&str> {
        fn blank(s: &Option<String>) -> bool {
            s.as_deref().is_none_or(|v| v.trim().is_empty())
        }
        let query = self
            .query
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())?;
        (self.item_type.is_none()
            && self.project_id.is_none()
            && self.state.is_none()
            && blank(&self.system)
            && self.classification.is_none()
            && blank(&self.attribute)
            && self.result.is_none()
            && blank(&self.result_name)
            && self.archived == domain::ArchivedFilter::Exclude
            && self.only.is_none())
        .then_some(query)
    }
}

/// Bind values of an attribute condition: key, LIKE pattern, yes/no, min, max.
type AttributeBinds = (
    Option<String>,
    Option<String>,
    Option<bool>,
    Option<f64>,
    Option<f64>,
);

async fn attribute_binds(pool: &PgPool, filter: &ItemFilter) -> AppResult<AttributeBinds> {
    let Some(key) = filter.attribute.as_deref().filter(|k| !k.trim().is_empty()) else {
        return Ok((None, None, None, None, None));
    };
    let def = attributes::get_by_key(pool, key)
        .await
        .map_err(|_| AppError::BadRequest(format!("Unknown attribute '{}'.", key.trim())))?;
    let data_type =
        domain::AttributeType::parse(&def.data_type).unwrap_or(domain::AttributeType::Text);
    let condition = domain::parse_attribute_condition(
        &def.label,
        data_type,
        filter.attribute_value.as_deref().unwrap_or(""),
    )?;
    let key = Some(def.key);
    Ok(match condition {
        domain::AttributeCondition::Present => (key, None, None, None, None),
        domain::AttributeCondition::Contains(text) => {
            (key, Some(domain::like_pattern(&text)), None, None, None)
        }
        domain::AttributeCondition::Bool(b) => (key, None, Some(b), None, None),
        domain::AttributeCondition::Range(min, max) => (key, None, None, min, max),
    })
}

/// Searches items the actor may read; every row carries its latest revision.
///
/// The latest revision of an item is looked up per item, so the query never
/// does that for the whole vault: a search text, a state, a CAD program or
/// an attribute condition first narrows the items to candidates found
/// set-based (any revision matches – a superset, the exact conditions on
/// the latest revision are checked afterwards), and the total comes from the
/// same query (`COUNT(*) OVER ()`). Without such a filter only the requested
/// page of items (by number) is looked up, and the total is a plain count.
///
/// Every candidate branch is index-backed (trigram GIN on number, name,
/// description, material, attribute values and file name; GIN on both
/// search vectors; `files_format_idx`), so the cost grows with the number of
/// matches, not with the vault. A query that names a file format can match
/// most of the vault; for those rows the format is checked before the text
/// conditions (#316).
pub async fn search(
    pool: &PgPool,
    actor: &Actor,
    filter: &ItemFilter,
    page: Page,
) -> AppResult<(Vec<ItemSummary>, i64)> {
    // $1 = LIKE pattern, $5 = prefix tsquery, $6 = formats the query names
    // ("SolidWorks", "NX", "STEP"), $7 = formats of the CAD program filter,
    // $8/$9 = limit/offset, $10 = the actor's hidden project groups,
    // $11 = classification, $12–$16 = attribute key, LIKE pattern, yes/no,
    // min, max, $17 = result filter, $18 = LIKE pattern of a result name,
    // $19 = only these item ids (`ItemFilter::only`).
    // A match is any of: item number, name/description/material or a custom
    // attribute value (substring or full-text), a file name, the extracted
    // text of the current version of a file of the latest revision, or a file
    // of a format the query names.
    const JOINS: &str = "
        LEFT JOIN projects p ON p.id = i.project_id
        CROSS JOIN LATERAL (
            SELECT r.id, r.code, r.state, r.name, r.description, r.material, r.search_vector,
                   r.attributes
            FROM revisions r WHERE r.item_id = i.id ORDER BY r.seq DESC LIMIT 1
        ) lr";
    // A file of the latest revision whose name, content or format matches.
    // In the condition it is checked last (only for items that match
    // nothing else); the file name is only looked up for the rows of the
    // page (PostgreSQL computes such sub-selects after ORDER BY / LIMIT).
    const FILE_MATCH: &str = "
        FROM files f
        JOIN file_versions fv ON fv.file_id = f.id AND fv.version = f.current_version
        WHERE $1::text IS NOT NULL AND f.revision_id = lr.id
          AND (f.filename ILIKE $1
               OR ($5::text IS NOT NULL AND fv.content_vector @@ to_tsquery('simple', $5))
               OR f.format = ANY($6::text[]))";
    // A result value of the revision: its name and its state against the limits.
    const RESULT_MATCH: &str = "($18::text IS NULL OR sr.name ILIKE $18)
          AND ($17::text IS NULL
               OR ($17 = 'failed' AND (RESULT_FAILED))
               OR ($17 = 'passed' AND (sr.lower_limit IS NOT NULL OR sr.upper_limit IS NOT NULL)
                   AND NOT (RESULT_FAILED))
               OR ($17 = 'above_limit' AND sr.upper_limit IS NOT NULL AND sr.value > sr.upper_limit)
               OR ($17 = 'below_limit' AND sr.lower_limit IS NOT NULL AND sr.value < sr.lower_limit))";
    let result_match = RESULT_MATCH.replace("RESULT_FAILED", simulations::RESULT_FAILED_SQL);
    let visible = access::item_visible("i", 10);
    let archived = filter.archived.sql("i");
    // conditions on the item itself (also applied to the page of items)
    let item_conditions = format!(
        "($2::text IS NULL OR i.item_type = $2)
          AND ($3::uuid IS NULL OR i.project_id = $3)
          AND ($11::text IS NULL OR i.classification = $11)
          AND {archived}
          AND {visible}"
    );
    // A query that names a file format ("solidworks", "step") matches most
    // of a vault through that format (#316: 73 % of the items of the scale
    // check). The format of a file of the latest revision is therefore
    // checked first: PostgreSQL evaluates the arms of an OR in order and
    // stops at the first true one, so such rows skip the substring and
    // full-text checks. The arm is implied by FILE_MATCH below, so the rows
    // and the total stay exactly the same; without a named format it is
    // skipped by its first condition.
    let where_ = format!(
        "($1::text IS NULL
               OR (cardinality($6::text[]) > 0 AND EXISTS (
                     SELECT 1 FROM files nf WHERE nf.revision_id = lr.id AND nf.format = ANY($6::text[])))
               OR i.number ILIKE $1 OR lr.name ILIKE $1 OR lr.description ILIKE $1 OR lr.material ILIKE $1
               OR jsonb_path_query_array(lr.attributes, '$.*')::text ILIKE $1
               OR ($5::text IS NOT NULL AND lr.search_vector @@ to_tsquery('simple', $5))
               OR EXISTS (SELECT 1 {FILE_MATCH}))
          AND {item_conditions}
          AND ($4::text IS NULL OR lr.state = $4)
          AND ($7::text[] IS NULL OR EXISTS (
                SELECT 1 FROM files sf WHERE sf.revision_id = lr.id AND sf.format = ANY($7::text[])))
          AND ($12::text IS NULL OR (lr.attributes ? $12
               AND ($13::text IS NULL OR lr.attributes ->> $12 ILIKE $13)
               AND ($14::boolean IS NULL OR lr.attributes -> $12 = to_jsonb($14::boolean))
               AND ($15::float8 IS NULL OR CASE WHEN jsonb_typeof(lr.attributes -> $12) = 'number'
                    THEN (lr.attributes ->> $12)::float8 >= $15 ELSE FALSE END)
               AND ($16::float8 IS NULL OR CASE WHEN jsonb_typeof(lr.attributes -> $12) = 'number'
                    THEN (lr.attributes ->> $12)::float8 <= $16 ELSE FALSE END)))
          AND ($17::text IS NULL AND $18::text IS NULL OR EXISTS (
                SELECT 1 FROM simulation_results sr WHERE sr.revision_id = lr.id AND {result_match}))
          AND ($19::uuid[] IS NULL OR i.id = ANY($19::uuid[]))"
    );
    let columns = format!(
        "i.id, i.number, i.item_type, i.unit, p.code AS project_code, i.created_at,
         lr.id AS latest_revision_id, lr.code AS latest_code, lr.state AS latest_state, lr.name,
         (SELECT rr.code FROM revisions rr WHERE rr.item_id = i.id AND rr.state = 'released'
          ORDER BY rr.seq DESC LIMIT 1) AS released_code,
         (SELECT f.filename {FILE_MATCH} ORDER BY f.filename LIMIT 1) AS matched_file,
         i.classification, lr.attributes, i.archived_at"
    );
    const ORDER: &str = "ORDER BY CASE WHEN $5::text IS NULL THEN 0
                       ELSE ts_rank(lr.search_vector, to_tsquery('simple', $5)) END DESC,
                  i.number";
    // Items with a revision or file that matches the text (in any revision).
    const TEXT_CANDIDATES: &str = "
        SELECT ci.id FROM items ci WHERE ci.number ILIKE $1
        UNION
        SELECT cr.item_id FROM revisions cr
        WHERE cr.name ILIKE $1 OR cr.description ILIKE $1 OR cr.material ILIKE $1
           OR jsonb_path_query_array(cr.attributes, '$.*')::text ILIKE $1
           OR ($5::text IS NOT NULL AND cr.search_vector @@ to_tsquery('simple', $5))
        UNION
        SELECT cr.item_id FROM files cf JOIN revisions cr ON cr.id = cf.revision_id
        WHERE cf.filename ILIKE $1 OR cf.format = ANY($6::text[])
        UNION
        SELECT cr.item_id FROM file_versions cv
        JOIN files cf ON cf.id = cv.file_id AND cv.version = cf.current_version
        JOIN revisions cr ON cr.id = cf.revision_id
        WHERE $5::text IS NOT NULL AND cv.content_vector @@ to_tsquery('simple', $5)";
    const STATE_CANDIDATES: &str = "SELECT cr.item_id FROM revisions cr WHERE cr.state = $4";
    const SYSTEM_CANDIDATES: &str = "
        SELECT cr.item_id FROM files cf JOIN revisions cr ON cr.id = cf.revision_id
        WHERE cf.format = ANY($7::text[])";
    const ATTRIBUTE_CANDIDATES: &str =
        "SELECT cr.item_id FROM revisions cr WHERE cr.attributes ? $12";
    // a handful of items (ItemFilter::only): never the page of all items
    const ONLY_CANDIDATES: &str = "SELECT unnest($19::uuid[])";
    let result_candidates = format!(
        "SELECT cr.item_id FROM simulation_results sr JOIN revisions cr ON cr.id = sr.revision_id
         WHERE {result_match}"
    );

    let classification = filter.classification.map(Classification::as_str);
    let (attr_key, attr_pattern, attr_bool, attr_min, attr_max) =
        attribute_binds(pool, filter).await?;
    // composed (NFC) like the stored texts, for the full-text query as well
    let query = filter.query.as_deref().map(|q| crate::util::nfc(q.trim()));
    let query = query.as_deref().filter(|q| !q.is_empty());
    let pattern = query.map(domain::like_pattern);
    let tsquery = query.and_then(crate::textindex::prefix_query);
    let result_state = filter.result.map(domain::ResultFilter::as_str);
    let result_pattern = filter
        .result_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(domain::like_pattern);
    let item_type = filter.item_type.map(ItemType::as_str);
    let state = filter.state.map(LifecycleState::as_str);
    let named_formats = query
        .map(crate::cadformat::ids_named_by)
        .unwrap_or_default();
    let system_formats = filter
        .system
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(crate::cadformat::ids_of_system);

    let mut narrow: Vec<&str> = Vec::new();
    if pattern.is_some() {
        narrow.push(TEXT_CANDIDATES);
    }
    if state.is_some() {
        narrow.push(STATE_CANDIDATES);
    }
    if system_formats.is_some() {
        narrow.push(SYSTEM_CANDIDATES);
    }
    if attr_key.is_some() {
        narrow.push(ATTRIBUTE_CANDIDATES);
    }
    if result_state.is_some() || result_pattern.is_some() {
        narrow.push(&result_candidates);
    }
    if filter.only.is_some() {
        narrow.push(ONLY_CANDIDATES);
    }
    let candidates: String = narrow
        .iter()
        .map(|c| format!(" AND i.id IN ({c})"))
        .collect();

    #[derive(sqlx::FromRow)]
    struct Row {
        #[sqlx(flatten)]
        item: ItemSummary,
        total: i64,
    }
    let rows_sql = if narrow.is_empty() {
        // Only the page of (visible) items is looked up; every item has at
        // least one revision (created together, revisions are never deleted
        // alone), so the latest-revision conditions cannot drop any item here.
        format!(
            "WITH page AS (
                 SELECT i.id FROM items i
                 WHERE {item_conditions}
                 ORDER BY i.number LIMIT $8 OFFSET $9
             )
             SELECT {columns}, 0::bigint AS total
             FROM page JOIN items i ON i.id = page.id {JOINS}
             WHERE {where_}
             {ORDER}"
        )
    } else {
        format!(
            "SELECT {columns}, COUNT(*) OVER () AS total
             FROM items i {JOINS}
             WHERE {where_} {candidates}
             {ORDER}
             LIMIT $8 OFFSET $9"
        )
    };
    let rows = sqlx::query_as::<_, Row>(sqlx::AssertSqlSafe(rows_sql))
        .bind(&pattern)
        .bind(item_type)
        .bind(filter.project_id)
        .bind(state)
        .bind(&tsquery)
        .bind(&named_formats)
        .bind(&system_formats)
        .bind(page.limit)
        .bind(page.offset)
        .bind(&actor.hidden_projects)
        .bind(classification)
        .bind(&attr_key)
        .bind(&attr_pattern)
        .bind(attr_bool)
        .bind(attr_min)
        .bind(attr_max)
        .bind(result_state)
        .bind(&result_pattern)
        .bind(&filter.only)
        .fetch_all(pool)
        .await?;
    // The window total is there whenever the page has rows; a page behind
    // the last one (and the unfiltered listing) needs the count query.
    let total = match rows.first() {
        _ if narrow.is_empty() => {
            sqlx::query_scalar::<_, i64>(sql!(
                "SELECT COUNT(*) FROM items i
                 WHERE ($1::text IS NULL OR i.item_type = $1) AND ($2::uuid IS NULL OR i.project_id = $2)
                   AND ($4::text IS NULL OR i.classification = $4)
                   AND {} AND {}",
                access::item_visible("i", 3),
                filter.archived.sql("i")
            ))
            .bind(item_type)
            .bind(filter.project_id)
            .bind(&actor.hidden_projects)
            .bind(classification)
            .fetch_one(pool)
            .await?
        }
        Some(row) => row.total,
        None if page.offset == 0 => 0,
        None => {
            // same parameter positions as the page query ($8/$9 unused)
            sqlx::query_scalar::<_, i64>(sql!(
                "SELECT COUNT(*) FROM items i {JOINS} WHERE {where_} {candidates}
                   AND $8::bigint IS NOT NULL AND $9::bigint IS NOT NULL"
            ))
            .bind(&pattern)
            .bind(item_type)
            .bind(filter.project_id)
            .bind(state)
            .bind(&tsquery)
            .bind(&named_formats)
            .bind(&system_formats)
            .bind(page.limit)
            .bind(page.offset)
            .bind(&actor.hidden_projects)
            .bind(classification)
            .bind(&attr_key)
            .bind(&attr_pattern)
            .bind(attr_bool)
            .bind(attr_min)
            .bind(attr_max)
            .bind(result_state)
            .bind(&result_pattern)
            .bind(&filter.only)
            .fetch_one(pool)
            .await?
        }
    };
    let mut items: Vec<ItemSummary> = rows.into_iter().map(|r| r.item).collect();
    with_thumbnails(pool, &mut items).await?;
    Ok((items, total))
}

/// Most items one [`matching`] call checks.
pub const MATCHING_MAX: usize = 50;

/// Which of `ids` the page `page` of the item list of `filter` shows now,
/// with the actor's read rights – the live updates of a list page ask it for
/// the items the change feed named that the page does not show yet (#603):
/// a new item, or one that a change brought into the filter, counts only
/// when it lands on this very page. First the filter narrowed to those
/// items ([`ItemFilter::only`], cheap); only when one falls into it, the
/// page's own query ([`search`]). At most [`MATCHING_MAX`] ids are checked.
pub async fn matching(
    pool: &PgPool,
    actor: &Actor,
    filter: &ItemFilter,
    page: Page,
    ids: &[Uuid],
) -> AppResult<Vec<Uuid>> {
    let ids: Vec<Uuid> = ids.iter().copied().take(MATCHING_MAX).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let narrowed = ItemFilter {
        only: Some(ids.clone()),
        ..filter.clone()
    };
    let all = Page {
        limit: i64::try_from(ids.len()).unwrap_or(1),
        offset: 0,
    };
    let (rows, _) = search(pool, actor, &narrowed, all).await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let (shown, _) = search(pool, actor, filter, page).await?;
    Ok(rows
        .into_iter()
        .map(|r| r.id)
        .filter(|id| shown.iter().any(|s| s.id == *id))
        .collect())
}

/// Fills the main thumbnail of each row's latest revision, in one query for
/// the whole page (#420).
async fn with_thumbnails(pool: &PgPool, items: &mut [ItemSummary]) -> AppResult<()> {
    let ids: Vec<Uuid> = items.iter().map(|i| i.latest_revision_id).collect();
    let thumbs = thumbnails::main_for_revisions(pool, &ids).await?;
    for item in items.iter_mut() {
        if let Some(thumb) = thumbs.get(&item.latest_revision_id) {
            item.thumbnail_file_id = Some(thumb.file_id);
            item.thumbnail_sha256 = Some(thumb.sha256.clone());
        }
    }
    Ok(())
}

/// Most suggestions the component picker and the search field show (#419, #583).
pub const SUGGEST_MAX: i64 = 10;
/// Shortest search text the suggestions answer (shorter: nothing).
pub const SUGGEST_MIN_CHARS: usize = 2;
/// Longest search text the suggestions take (longer: cut).
const SUGGEST_MAX_CHARS: usize = 200;
/// Rows of the item search the suggestions are ranked from (#583): enough
/// that the exact number or a name that starts with the text is among them
/// although the search orders by text rank and number.
const SUGGEST_POOL: i64 = 50;
/// Shortest text for which similar items – a typing error, a letter missing
/// or swapped – are looked for (#583); shorter texts match too much.
pub const SIMILAR_MIN_CHARS: usize = 4;
/// Most similar items a search without a match lists (#583).
pub const SIMILAR_MAX: i64 = 25;
/// How close a similar item must be: pg_trgm word similarity of the text to
/// a part of the item number or of the name (0..1): the share of the text's
/// trigrams found in it. 0.5 finds `brackt` for *Bracket* (5 of 7) and
/// `gegenrole` for *Gegenrolle* (9 of 10), but not `bolt` for *Belt* (2 of 5).
const SIMILAR_THRESHOLD: &str = "0.5";

/// One suggestion of the component picker and the search field: an item
/// the actor may read whose number, name, description, attributes or file
/// name matched (#419), or whose number or name is similar to the text
/// (`similar`, #583).
#[derive(Clone, Debug, serde::Serialize)]
pub struct Suggestion {
    pub id: Uuid,
    pub number: String,
    pub item_type: String,
    pub unit: String,
    pub name: String,
    pub latest_code: String,
    pub latest_state: String,
    pub project_code: Option<String>,
    /// The file whose name or content matched, if that was the match.
    pub matched_file: Option<String>,
    /// A file of the latest revision with an embedded preview image
    /// (`/files/{id}/thumbnail`), if there is one.
    pub thumbnail_file_id: Option<Uuid>,
    /// The content hash of that picture (image URL `?v=`, the desktop's
    /// picture cache).
    pub thumbnail_sha256: Option<String>,
    /// Not a match of the text but an item whose number or name is close
    /// to it (a typing error, #583); listed after the matches.
    pub similar: bool,
}

/// Place of a matching item among the suggestions for `query` (#583), best
/// first: 0 the exact item number, 1 a number that starts with the text,
/// 2 a name that starts with it or has a word that does, 3 a number or name
/// that contains it, 4 anything else the search matched (description,
/// attribute values, file name or content). Case does not count.
pub fn suggest_rank(query: &str, number: &str, name: &str) -> u8 {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return 4;
    }
    let number = number.to_lowercase();
    let name = name.to_lowercase();
    if number == q {
        0
    } else if number.starts_with(&q) {
        1
    } else if name.starts_with(&q)
        || name
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word.starts_with(&q))
    {
        2
    } else if number.contains(&q) || name.contains(&q) {
        3
    } else {
        4
    }
}

/// Suggestions of the component picker of the BOM (web *Add component*,
/// desktop *Add line*, #419) and of the search field of web and desktop
/// (#583): the item search ([`search`]) with the actor's read rights –
/// restricted groups the actor does not belong to stay invisible – ranked
/// by [`suggest_rank`], at most [`SUGGEST_MAX`] rows, nothing for a text
/// shorter than [`SUGGEST_MIN_CHARS`] characters. When fewer items match,
/// items with a similar number or name fill up the list ([`similar`],
/// marked `similar`).
pub async fn suggest(
    pool: &PgPool,
    actor: &Actor,
    query: &str,
    limit: Option<i64>,
) -> AppResult<Vec<Suggestion>> {
    let query: String = query.trim().chars().take(SUGGEST_MAX_CHARS).collect();
    if query.chars().count() < SUGGEST_MIN_CHARS {
        return Ok(Vec::new());
    }
    let limit = limit.unwrap_or(SUGGEST_MAX).clamp(1, SUGGEST_MAX);
    let filter = ItemFilter {
        query: Some(query.clone()),
        ..ItemFilter::default()
    };
    let page = Page {
        limit: SUGGEST_POOL,
        offset: 0,
    };
    let (mut rows, _) = search(pool, actor, &filter, page).await?;
    // stable: within a rank the order of the search stays
    rows.sort_by_key(|r| suggest_rank(&query, &r.number, &r.name));
    rows.truncate(usize::try_from(limit).unwrap_or(0));
    let mut found: Vec<Suggestion> = rows
        .into_iter()
        .map(|r| Suggestion {
            thumbnail_file_id: r.thumbnail_file_id,
            thumbnail_sha256: r.thumbnail_sha256,
            id: r.id,
            number: r.number,
            item_type: r.item_type,
            unit: r.unit,
            name: r.name,
            latest_code: r.latest_code,
            latest_state: r.latest_state,
            project_code: r.project_code,
            matched_file: r.matched_file,
            similar: false,
        })
        .collect();
    let missing = limit - i64::try_from(found.len()).unwrap_or(limit);
    if missing > 0 {
        let skip: Vec<Uuid> = found.iter().map(|s| s.id).collect();
        found.extend(similar_except(pool, actor, &query, missing, &skip).await?);
    }
    Ok(found)
}

/// Items the actor may read whose number or name is similar to `query` – a
/// typing error, a letter missing or swapped (#583) – best first, at most
/// `limit` (capped at [`SIMILAR_MAX`]); nothing for a text shorter than
/// [`SIMILAR_MIN_CHARS`]. The search lists them when it found nothing.
pub async fn similar(
    pool: &PgPool,
    actor: &Actor,
    query: &str,
    limit: i64,
) -> AppResult<Vec<Suggestion>> {
    let query: String = query.trim().chars().take(SUGGEST_MAX_CHARS).collect();
    similar_except(pool, actor, &query, limit.clamp(1, SIMILAR_MAX), &[]).await
}

/// [`similar`] without the items in `skip`. pg_trgm's word similarity
/// (`<%`) of the text to the item number and to the name of any revision
/// finds the candidates through the trigram indexes (`items_number_trgm_idx`,
/// `revisions_name_trgm_idx`); the latest revision decides. The threshold is
/// set for this transaction only.
async fn similar_except(
    pool: &PgPool,
    actor: &Actor,
    query: &str,
    limit: i64,
    skip: &[Uuid],
) -> AppResult<Vec<Suggestion>> {
    if query.chars().count() < SIMILAR_MIN_CHARS || limit < 1 {
        return Ok(Vec::new());
    }
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        number: String,
        item_type: String,
        unit: String,
        project_code: Option<String>,
        latest_revision_id: Uuid,
        latest_code: String,
        latest_state: String,
        name: String,
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('pg_trgm.word_similarity_threshold', $1, true)")
        .bind(SIMILAR_THRESHOLD)
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query_as::<_, Row>(sql!(
        "SELECT i.id, i.number, i.item_type, i.unit, p.code AS project_code,
                lr.id AS latest_revision_id, lr.code AS latest_code, lr.state AS latest_state,
                lr.name
         FROM items i
         LEFT JOIN projects p ON p.id = i.project_id
         CROSS JOIN LATERAL (
             SELECT r.id, r.code, r.state, r.name FROM revisions r
             WHERE r.item_id = i.id ORDER BY r.seq DESC LIMIT 1
         ) lr
         WHERE i.id IN (SELECT ci.id FROM items ci WHERE $1 <% ci.number
                        UNION
                        SELECT cr.item_id FROM revisions cr WHERE $1 <% cr.name)
           AND ($1 <% i.number OR $1 <% lr.name)
           AND NOT (i.id = ANY($4))
           AND i.archived_at IS NULL
           AND {}
         ORDER BY GREATEST(word_similarity($1, i.number), word_similarity($1, lr.name)) DESC,
                  i.number
         LIMIT $2",
        access::item_visible("i", 3)
    ))
    .bind(query)
    .bind(limit)
    .bind(&actor.hidden_projects)
    .bind(skip)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    let revision_ids: Vec<Uuid> = rows.iter().map(|r| r.latest_revision_id).collect();
    let thumbs = thumbnails::main_for_revisions(pool, &revision_ids).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let thumb = thumbs.get(&r.latest_revision_id);
            Suggestion {
                thumbnail_file_id: thumb.map(|t| t.file_id),
                thumbnail_sha256: thumb.map(|t| t.sha256.clone()),
                id: r.id,
                number: r.number,
                item_type: r.item_type,
                unit: r.unit,
                name: r.name,
                latest_code: r.latest_code,
                latest_state: r.latest_state,
                project_code: r.project_code,
                matched_file: None,
                similar: true,
            }
        })
        .collect())
}

pub(crate) async fn get_unchecked(pool: impl sqlx::PgExecutor<'_>, id: Uuid) -> AppResult<Item> {
    sqlx::query_as::<_, Item>(sql!("{ITEM_SELECT} WHERE i.id = $1"))
        .bind(id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::not_found("Item not found."))
}

pub(crate) async fn get_by_number_unchecked(pool: &PgPool, number: &str) -> AppResult<Item> {
    let number = number.trim().to_ascii_uppercase();
    sqlx::query_as::<_, Item>(sql!("{ITEM_SELECT} WHERE i.number = $1"))
        .bind(&number)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::not_found(format!("Item '{number}' not found.")))
}

/// All revisions of an item, newest first.
pub(crate) async fn revisions_unchecked(pool: &PgPool, item_id: Uuid) -> AppResult<Vec<Revision>> {
    Ok(sqlx::query_as::<_, Revision>(sql!(
        "{} WHERE r.item_id = $1 ORDER BY r.seq DESC",
        revisions::REVISION_SELECT
    ))
    .bind(item_id)
    .fetch_all(pool)
    .await?)
}

pub(crate) async fn latest_revision_unchecked(pool: &PgPool, item_id: Uuid) -> AppResult<Revision> {
    sqlx::query_as::<_, Revision>(sql!(
        "{} WHERE r.item_id = $1 ORDER BY r.seq DESC LIMIT 1",
        revisions::REVISION_SELECT
    ))
    .bind(item_id)
    .fetch_optional(pool)
    .await?
    // every item has a revision: none means no item, and the message must
    // be the one of a hidden item (`latest_revision`)
    .ok_or_else(access::not_found_item)
}

/// The in-work or in-review revision of an item, if any.
pub(crate) async fn open_revision_unchecked(
    pool: &PgPool,
    item_id: Uuid,
) -> AppResult<Option<Revision>> {
    Ok(sqlx::query_as::<_, Revision>(sql!(
        "{} WHERE r.item_id = $1 AND r.state IN ('in_work', 'in_review')",
        revisions::REVISION_SELECT
    ))
    .bind(item_id)
    .fetch_optional(pool)
    .await?)
}

/// An item the actor may read; hidden items answer like missing ones.
pub async fn get(pool: &PgPool, actor: &Actor, id: ItemId) -> AppResult<Item> {
    let item = get_unchecked(pool, id.uuid()).await?;
    access::ensure_visible(actor, item.project_id, access::not_found_item())?;
    Ok(item)
}

/// An item by number, if the actor may read it. A hidden item gives exactly
/// the message of an unknown number.
pub async fn get_by_number(pool: &PgPool, actor: &Actor, number: &str) -> AppResult<Item> {
    let item = get_by_number_unchecked(pool, number).await?;
    access::ensure_visible(
        actor,
        item.project_id,
        AppError::not_found(format!(
            "Item '{}' not found.",
            number.trim().to_ascii_uppercase()
        )),
    )?;
    Ok(item)
}

/// All revisions of an item the actor may read, newest first.
pub async fn revisions(pool: &PgPool, actor: &Actor, item_id: Uuid) -> AppResult<Vec<Revision>> {
    let revs = revisions_unchecked(pool, item_id).await?;
    if let Some(first) = revs.first() {
        access::ensure_visible(actor, first.project_id, access::not_found_item())?;
    }
    Ok(revs)
}

/// The latest revision of an item the actor may read.
pub async fn latest_revision(pool: &PgPool, actor: &Actor, item_id: Uuid) -> AppResult<Revision> {
    let rev = latest_revision_unchecked(pool, item_id).await?;
    access::ensure_visible(actor, rev.project_id, access::not_found_item())?;
    Ok(rev)
}

/// The in-work or in-review revision of an item the actor may read.
pub async fn open_revision(
    pool: &PgPool,
    actor: &Actor,
    item_id: Uuid,
) -> AppResult<Option<Revision>> {
    let rev = open_revision_unchecked(pool, item_id).await?;
    if let Some(rev) = &rev {
        access::ensure_visible(actor, rev.project_id, access::not_found_item())?;
    }
    Ok(rev)
}

#[derive(Clone, Debug)]
pub struct NewItem {
    /// Leave empty to generate a number such as `PRT-000042`.
    pub number: Option<String>,
    pub item_type: ItemType,
    pub unit: String,
    pub project_id: Option<Uuid>,
    pub name: String,
    pub description: String,
    pub material: String,
    pub mass_kg: Option<f64>,
    pub unit_cost: Option<f64>,
    /// Make, purchased or standard part.
    pub classification: Classification,
    /// Custom attribute values, `key → value as text` (empty ones are skipped).
    pub attributes: Vec<(String, String)>,
    /// Folder inside the project group (`chassis/brackets`; empty = the top),
    /// normalised by `domain::normalize_folder`: where the file browser lists
    /// the item while it has no file, and the folder of its files whose upload
    /// names none.
    pub folder: String,
}

fn validate_unit(unit: &str) -> AppResult<String> {
    let unit = unit.trim();
    if unit.is_empty() {
        return Ok("each".into());
    }
    domain::limit_text("Unit", unit, 16)
}

/// Creates an item together with its first revision `A` (in work) and
/// returns that revision.
///
/// # Invariants
///
/// * **Permission:** editor role (403 otherwise); a project group is required
///   (400), it must exist and be visible (400 "Unknown project"), not
///   archived (400) and the actor a member of it (403).
/// * **Locks:** the project group row (`FOR SHARE`, so a visibility change
///   cannot move the counters meanwhile) and the number counter row, which
///   stays locked until the commit.
/// * **Audit:** `item.create`.
/// * **Notifications:** none; the creator only starts watching the item.
/// * **Webhooks:** none.
/// * **Data:** a generated number steps the group's counter (numbers already
///   taken are skipped); the first revision `A` is in work and checked out by
///   the creator. A failed creation rolls the counter back with it. The
///   item's folder is normalised (`domain::normalize_folder`, 400 for `..`,
///   absolute paths and names invalid on Windows).
/// * **Atomic:** one transaction; concurrent creations get distinct numbers
///   (`tests/numbering_and_watches.rs`).
pub async fn create(pool: &PgPool, actor: &Actor, input: NewItem) -> AppResult<Revision> {
    let mut tx = pool.begin().await?;
    let created = create_tx(&mut tx, actor, input).await?;
    tx.commit().await?;
    revisions::get(pool, actor, RevisionId(created.revision_id)).await
}

/// The longest idempotency key accepted.
pub const MAX_IDEMPOTENCY_KEY: usize = 255;

/// Validates a client-supplied idempotency key (printable ASCII, 1..=255).
pub fn validate_idempotency_key(key: &str) -> AppResult<&str> {
    let key = key.trim();
    if key.is_empty()
        || key.len() > MAX_IDEMPOTENCY_KEY
        || !key.bytes().all(|b| (0x21..=0x7e).contains(&b))
    {
        return Err(AppError::BadRequest(format!(
            "idempotency_key must be 1 to {MAX_IDEMPOTENCY_KEY} printable ASCII characters without spaces."
        )));
    }
    Ok(key)
}

/// [`create`] with an idempotency key: the first request with a key creates
/// the item; a repetition by the same user with the same `payload_hash`
/// returns that item (second value `true`, nothing is created); the same key
/// with another payload is a conflict (409).
///
/// # Invariants
///
/// * **Permission / locks / audit / data:** as [`create`]; a replay is a
///   read: the original revision is returned only while the actor may read it.
/// * **Atomic:** the key row is inserted first, in the creation's transaction.
///   Two simultaneous requests with one key meet at the primary key: the
///   second waits for the first to commit (replay) or roll back (it then
///   creates the item itself), so exactly one item exists. A refused or
///   failed creation leaves no key behind.
pub async fn create_idempotent(
    pool: &PgPool,
    actor: &Actor,
    input: NewItem,
    key: &str,
    payload_hash: &str,
) -> AppResult<(Revision, bool)> {
    let key = validate_idempotency_key(key)?;
    let mut tx = pool.begin().await?;
    let inserted = sqlx::query(
        "INSERT INTO item_idempotency (user_id, key, payload_hash) VALUES ($1, $2, $3)
         ON CONFLICT (user_id, key) DO NOTHING",
    )
    .bind(actor.id)
    .bind(key)
    .bind(payload_hash)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        let (hash, revision_id) = sqlx::query_as::<_, (String, Option<Uuid>)>(
            "SELECT payload_hash, revision_id FROM item_idempotency WHERE user_id = $1 AND key = $2",
        )
        .bind(actor.id)
        .bind(key)
        .fetch_one(&mut *tx)
        .await?;
        drop(tx);
        if hash != payload_hash {
            return Err(AppError::Conflict(
                "This idempotency key was used for a different request; use a new key for a different item.".into(),
            ));
        }
        let revision_id = revision_id.ok_or_else(|| {
            AppError::Conflict("The request with this idempotency key is still running.".into())
        })?;
        return Ok((
            revisions::get(pool, actor, RevisionId(revision_id)).await?,
            true,
        ));
    }
    let created = create_tx(&mut tx, actor, input).await?;
    sqlx::query("UPDATE item_idempotency SET revision_id = $3 WHERE user_id = $1 AND key = $2")
        .bind(actor.id)
        .bind(key)
        .bind(created.revision_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((
        revisions::get(pool, actor, RevisionId(created.revision_id)).await?,
        false,
    ))
}

/// Creates an item and stores its first files in the new revision – one
/// transaction, so there is never an item without the files it was created
/// with. The revision stays checked out by the creator.
///
/// # Invariants
///
/// * **Permission / locks / audit / data:** as [`create`], then the new
///   revision is locked (`revisions::lock`) and the files are stored like in
///   [`files::attach`] (`file.upload` per file); a file whose upload names no
///   folder goes into the item's folder.
/// * **Notifications:** none; the creator only starts watching the item.
/// * **Webhooks:** `simulation.result_added` when the item is a simulation
///   and result values are read from the uploaded files (see
///   [`files::attach`]); otherwise none.
/// * **Atomic:** one transaction; a refused upload leaves no item behind.
pub async fn create_with_files(
    pool: &PgPool,
    actor: &Actor,
    input: NewItem,
    uploads: &[files::Upload],
) -> AppResult<Revision> {
    let mut tx = pool.begin().await?;
    let created = create_tx(&mut tx, actor, input).await?;
    if !uploads.is_empty() {
        let rev = revisions::lock(&mut tx, created.revision_id).await?;
        files::store_uploads(&mut tx, actor, &rev, uploads, "").await?;
    }
    tx.commit().await?;
    revisions::get(pool, actor, RevisionId(created.revision_id)).await
}

/// What [`create_tx`] created.
#[derive(Clone, Debug)]
pub(crate) struct Created {
    pub item_id: Uuid,
    pub revision_id: Uuid,
    pub number: String,
}

/// Creates an item inside the caller's transaction (imports create many items
/// atomically). The first revision is checked out by the actor.
pub(crate) async fn create_tx(
    conn: &mut PgConnection,
    actor: &Actor,
    input: NewItem,
) -> AppResult<Created> {
    actor.require(Role::Editor)?;
    let attrs = revisions::RevisionUpdate {
        name: input.name,
        description: input.description,
        material: input.material,
        mass_kg: input.mass_kg,
        unit_cost: input.unit_cost,
        attributes: input.attributes,
    }
    .validated()?;
    let unit = validate_unit(&input.unit)?;
    let folder = domain::normalize_folder(&input.folder)?;
    let attribute_values = attributes::apply_changes(
        &mut *conn,
        input.item_type.as_str(),
        &serde_json::json!({}),
        &attrs.attributes,
    )
    .await?;
    let manual_number = match input.number.as_deref().map(str::trim) {
        Some(n) if !n.is_empty() => Some(domain::normalize_item_number(n)?),
        _ => None,
    };

    // Every new item belongs to a project group the author is a member of.
    let project_id = input.project_id.ok_or_else(|| {
        AppError::BadRequest("Choose the project group the item belongs to.".into())
    })?;
    let tx = conn;
    let (code, active, scheme, visibility) =
        sqlx::query_as::<_, (String, bool, Option<String>, String)>(
            // FOR SHARE: a visibility change moves the counters (number_counter)
            "SELECT code, active, number_scheme, visibility FROM projects WHERE id = $1 FOR SHARE",
        )
        .bind(project_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(access::unknown_project)?;
    access::ensure_visible(actor, Some(project_id), access::unknown_project())?;
    if !active {
        return Err(AppError::BadRequest(format!(
            "The project group {code} is archived."
        )));
    }
    if !actor.can_edit_project(Some(project_id)) {
        return Err(AppError::Forbidden(format!(
            "You are not a member of the project group {code}; ask an admin to add you."
        )));
    }

    let number = match manual_number {
        Some(n) => n,
        None => {
            // The project group's numbering scheme; numbers that were already
            // entered manually (or by another scheme) are skipped.
            let scheme = domain::NumberScheme::of_project(scheme.as_deref())?;
            let ctx = domain::number_context(&code, input.item_type, Utc::now());
            let (counter, seed) = projects::number_counter(project_id, &visibility, &scheme, &ctx);
            let own_scheme = scheme != domain::NumberScheme::default_scheme();
            let mut attempts = 0;
            let mut jumped = false;
            loop {
                let next = projects::next_number(tx, &counter, seed.as_deref()).await?;
                let generated = scheme.format(&ctx, next);
                let candidate = domain::normalize_item_number(&generated).map_err(|_| {
                    AppError::BadRequest(format!(
                        "The numbering scheme of the project group {code} gives the invalid item number '{generated}'; enter a number or change the scheme."
                    ))
                })?;
                // the group of the item that holds the number already
                let taken = sqlx::query_scalar::<_, Option<Uuid>>(
                    "SELECT project_id FROM items WHERE number = $1",
                )
                .bind(&candidate)
                .fetch_optional(&mut *tx)
                .await?;
                let Some(holder) = taken else {
                    break candidate;
                };
                // A scheme of the group's own that runs into the numbers of a
                // group the actor may not see (e.g. one copying a restricted
                // group's prefix) stops instead of skipping: skipping would
                // count the hidden items in one call, follow every new one
                // and use up the hidden group's next numbers. The error says
                // no more than typing that one number in (and the counter
                // stays where it was). The built-in shared counter has
                // counted past every generated number already, so it only
                // meets typed-in numbers and keeps skipping them.
                if own_scheme && !actor.can_see_project(holder) {
                    return Err(AppError::Conflict(format!(
                        "The numbering scheme of the project group {code} gives the item number '{candidate}', which is already in use; change the scheme or enter a number."
                    )));
                }
                if !jumped {
                    // Numbers of this pattern exist already (entered by hand,
                    // imported, or a scheme that continues an old
                    // convention): continue after the highest one at once.
                    // Only items the actor can see count, so the jump tells
                    // nothing about hidden groups (their numbers are met
                    // one by one as above).
                    jumped = true;
                    let (prefix, _) = scheme.around_seq(&ctx);
                    let pattern = format!(
                        "{}%",
                        prefix
                            .replace('\\', "\\\\")
                            .replace('%', "\\%")
                            .replace('_', "\\_")
                    );
                    let highest = sqlx::query_as::<_, (String, Option<Uuid>)>(
                        "SELECT number, project_id FROM items WHERE number LIKE $1 ESCAPE '\\'",
                    )
                    .bind(&pattern)
                    .fetch_all(&mut *tx)
                    .await?
                    .iter()
                    .filter(|(_, project)| actor.can_see_project(*project))
                    .filter_map(|(n, _)| scheme.seq_of(&ctx, n))
                    .max();
                    if let Some(highest) = highest {
                        sqlx::query(
                            "UPDATE counters SET value = GREATEST(value, $2) WHERE name = $1",
                        )
                        .bind(&counter)
                        .bind(highest)
                        .execute(&mut *tx)
                        .await?;
                    }
                    continue;
                }
                attempts += 1;
                if attempts > 1000 {
                    return Err(AppError::Conflict(
                        "Could not allocate an item number.".into(),
                    ));
                }
            }
        }
    };

    let item_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO items (id, number, item_type, unit, project_id, created_by, owner_id, classification,
                            folder)
         VALUES ($1, $2, $3, $4, $5, $6, $6, $7, $8)",
    )
    .bind(item_id)
    .bind(&number)
    .bind(input.item_type.as_str())
    .bind(&unit)
    .bind(project_id)
    .bind(actor.id)
    .bind(input.classification.as_str())
    .bind(&folder)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        AppError::unique_violation(e, format!("The item number '{number}' is already in use."))
    })?;

    let rev_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO revisions (id, item_id, seq, code, state, name, description, material,
                                mass_kg, unit_cost, created_by, checked_out_by, checked_out_at,
                                attributes)
         VALUES ($1, $2, 1, $3, 'in_work', $4, $5, $6, $7, $8, $9, $9, now(), $10)",
    )
    .bind(rev_id)
    .bind(item_id)
    .bind(domain::revision_code(1))
    .bind(&attrs.name)
    .bind(&attrs.description)
    .bind(&attrs.material)
    .bind(attrs.mass_kg)
    .bind(attrs.unit_cost)
    .bind(actor.id)
    .bind(&attribute_values)
    .execute(&mut *tx)
    .await?;

    audit::record(
        tx,
        Some(actor),
        "item.create",
        "item",
        Some(item_id),
        format!(
            "Created {} {number} – {}",
            input.item_type.label(),
            attrs.name
        ),
        json!({
            "revision_id": rev_id,
            "item_type": input.item_type.as_str(),
            "folder": folder
        }),
    )
    .await?;
    // The creator follows the item (notifications about checks and releases).
    notifications::add_watch(tx, actor.id, "item", item_id).await?;

    Ok(Created {
        item_id,
        revision_id: rev_id,
        number,
    })
}

/// Updates item master data. The unit can only change while nothing has
/// been released yet, because released BOMs depend on it.
///
/// # Invariants
///
/// * **Permission:** editor role (403); the item is visible to the actor
///   ("not found" otherwise) and the actor a member of its project group and
///   of the target group (403). A missing target group is a 400. Moving out
///   of a restricted group needs a manager of that group or an admin (403,
///   `ensure_may_take_out`).
/// * **Locks:** the item row (`FOR UPDATE`).
/// * **Audit:** `item.update`.
/// * **Notifications / webhooks:** none.
/// * **Data:** an archived item is refused (409). The unit cannot change once
///   a revision is in review, released or obsolete (409). `folder` (`None` keeps it) is the item's folder in
///   its group, normalised (`domain::normalize_folder`, 400); the folders of
///   its files do not change.
/// * **Atomic:** one transaction.
pub async fn update_master(
    pool: &PgPool,
    actor: &Actor,
    item_id: ItemId,
    project_id: Option<ProjectId>,
    unit: &str,
    classification: Option<Classification>,
    folder: Option<&str>,
) -> AppResult<Item> {
    let (item_id, project_id) = (item_id.uuid(), project_id.map(ProjectId::uuid));
    actor.require(Role::Editor)?;
    let unit = validate_unit(unit)?;
    let folder = folder.map(domain::normalize_folder).transpose()?;
    let mut tx = pool.begin().await?;
    let current = sqlx::query_as::<_, Item>(sql!("{ITEM_SELECT} WHERE i.id = $1 FOR UPDATE OF i"))
        .bind(item_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::not_found("Item not found."))?;
    access::ensure_visible(actor, current.project_id, access::not_found_item())?;
    // Moving an item requires membership in the old and the new project group.
    if !actor.can_edit_project(current.project_id) {
        return Err(AppError::Forbidden(format!(
            "Only members of the project group {} can change {}.",
            current.project_code.as_deref().unwrap_or("?"),
            current.number
        )));
    }
    // an archived item is read-only until it is restored (services::archive)
    if current.archived_at.is_some() {
        return Err(AppError::Conflict(format!(
            "{} is archived and cannot be changed. A manager of its project group can restore it from the archive.",
            current.number
        )));
    }
    let Some(pid) = project_id else {
        return Err(AppError::BadRequest("Choose a project group.".into()));
    };
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM projects WHERE id = $1)")
            .bind(pid)
            .fetch_one(&mut *tx)
            .await?;
    if !exists {
        return Err(access::unknown_project());
    }
    access::ensure_visible(actor, Some(pid), access::unknown_project())?;
    if !actor.can_edit_project(Some(pid)) {
        return Err(AppError::Forbidden(
            "You can only move items into project groups you are a member of.".into(),
        ));
    }
    // Moving out of a restricted group declassifies the item: only a manager
    // of that group (or an admin) may do it.
    if current.project_id != Some(pid) {
        if let Some(source) = current.project_id {
            ensure_may_take_out(&mut tx, actor, source, "Moving").await?;
        }
    }
    if unit != current.unit {
        let released = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM revisions WHERE item_id = $1 AND state IN ('released', 'obsolete', 'in_review'))",
        )
        .bind(item_id)
        .fetch_one(&mut *tx)
        .await?;
        if released {
            return Err(AppError::Conflict(
                "The unit cannot be changed after a revision was submitted or released.".into(),
            ));
        }
    }
    let classification = classification
        .map(Classification::as_str)
        .unwrap_or(current.classification.as_str());
    let folder = folder.unwrap_or_else(|| current.folder.clone());
    sqlx::query(
        "UPDATE items SET project_id = $2, unit = $3, classification = $4, folder = $5 WHERE id = $1",
    )
    .bind(item_id)
    .bind(project_id)
    .bind(&unit)
    .bind(classification)
    .bind(&folder)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        Some(actor),
        "item.update",
        "item",
        Some(item_id),
        format!("Updated master data of {}", current.number),
        json!({
            "project_id": project_id,
            "unit": unit,
            "classification": classification,
            "folder": folder
        }),
    )
    .await?;
    tx.commit().await?;
    get(pool, actor, ItemId(item_id)).await
}

/// Fails unless the actor may move or copy data out of the project group
/// `source`: always allowed for internal groups; for restricted groups only
/// for administrators and managers of the group. `what` = "Moving" or
/// "Copying".
pub(crate) async fn ensure_may_take_out(
    conn: &mut PgConnection,
    actor: &Actor,
    source: Uuid,
    what: &str,
) -> AppResult<()> {
    let restricted = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM projects WHERE id = $1 AND visibility = 'restricted')",
    )
    .bind(source)
    .fetch_one(&mut *conn)
    .await?;
    if restricted && !crate::services::projects::can_manage(conn, actor, source).await? {
        return Err(AppError::Forbidden(format!(
            "{what} out of a restricted group requires a manager of that group."
        )));
    }
    Ok(())
}

/// Deletes an item created by mistake. Only allowed while it has a single
/// in-work revision, is not used in any BOM, not part of any change, no
/// simulation basis, no design that units were built to and – in a
/// restricted group – no affected item of a change request.
///
/// # Invariants
///
/// * **Permission:** editor role (403); the item is visible to the actor
///   ("not found" otherwise); only its creator (as a member of the group) or
///   an admin may delete it (403).
/// * **Locks:** the item row (`FOR UPDATE`); the project group row
///   (`FOR SHARE`) when the item has one.
/// * **Audit:** `item.delete`; in an unrestricted group also
///   `change_request.remove_item` for every change request that named the item.
/// * **Notifications:** the people of those change requests (unrestricted
///   groups only).
/// * **Webhooks:** none.
/// * **Refused with 409:** more than one revision or one not in work, used in
///   a BOM, part of a change, basis of a simulation, units were recorded as
///   built to it (a build record names one of its revisions), or
///   (restricted group) an affected item of a change request.
/// * **Atomic:** one transaction.
pub async fn delete(pool: &PgPool, actor: &Actor, item_id: Uuid) -> AppResult<String> {
    actor.require(Role::Editor)?;
    let mut tx = pool.begin().await?;
    let item = sqlx::query_as::<_, Item>(sql!("{ITEM_SELECT} WHERE i.id = $1 FOR UPDATE OF i"))
        .bind(item_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| AppError::not_found("Item not found."))?;
    access::ensure_visible(actor, item.project_id, access::not_found_item())?;
    if (item.created_by != actor.id || !actor.can_edit_project(item.project_id))
        && !actor.is_admin()
    {
        return Err(AppError::Forbidden(
            "Only the creator (as member of the project group) or an administrator can delete an item.".into(),
        ));
    }
    let not_in_work = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM revisions WHERE item_id = $1 AND (state <> 'in_work' OR seq > 1)",
    )
    .bind(item_id)
    .fetch_one(&mut *tx)
    .await?;
    if not_in_work > 0 {
        return Err(AppError::Conflict(
            "Items that were ever submitted, released or revised cannot be deleted; mark them obsolete instead.".into(),
        ));
    }
    let used = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM bom_lines WHERE child_item_id = $1)",
    )
    .bind(item_id)
    .fetch_one(&mut *tx)
    .await?;
    if used {
        return Err(AppError::Conflict(
            "The item is used in a BOM; remove it from all BOMs first.".into(),
        ));
    }
    let in_change = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM change_items ci JOIN revisions r ON r.id = ci.revision_id WHERE r.item_id = $1)",
    )
    .bind(item_id)
    .fetch_one(&mut *tx)
    .await?;
    if in_change {
        return Err(AppError::Conflict(
            "The item is part of a change; remove it from the change first.".into(),
        ));
    }
    if crate::services::simulations::item_is_basis(&mut tx, item_id).await? {
        return Err(AppError::Conflict(
            "A simulation is based on the item; remove it from the simulation's basis first."
                .into(),
        ));
    }
    if crate::services::as_built::item_is_design(&mut tx, item_id).await? {
        return Err(AppError::Conflict(
            "Units were recorded as built to the item; it stays for their traceability.".into(),
        ));
    }
    // A request is hidden while it names a hidden item; deleting an item of
    // a restricted group (the row would cascade) would silently declassify
    // the request. Items of internal groups hide no request, so their rows
    // simply go: refusing would tell the creator of a public item about a
    // request they cannot see (and cannot edit).
    let restricted = match item.project_id {
        Some(p) => sqlx::query_scalar::<_, String>(
            "SELECT visibility FROM projects WHERE id = $1 FOR SHARE",
        )
        .bind(p)
        .fetch_optional(&mut *tx)
        .await?
        .is_some_and(|v| v == ProjectVisibility::Restricted.as_str()),
        None => false,
    };
    let in_request = restricted
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM change_request_items WHERE item_id = $1)",
        )
        .bind(item_id)
        .fetch_one(&mut *tx)
        .await?;
    if in_request {
        return Err(AppError::Conflict(
            "The item is an affected item of a change request; remove it from the request first."
                .into(),
        ));
    }
    if !restricted {
        // the rows go with the item: every request records it in its
        // history and tells its people (only readers of the request see it)
        crate::services::requests::item_deleted(&mut tx, actor, item_id, &item.number).await?;
    }
    sqlx::query("DELETE FROM items WHERE id = $1")
        .bind(item_id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        Some(actor),
        "item.delete",
        "item",
        Some(item_id),
        format!("Deleted item {}", item.number),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(item.number)
}

/// Parent revisions whose BOM contains the item, at most `limit` (a
/// standard part can be used in tens of thousands of BOMs) – only parents
/// the actor may read (see [`hidden_parents`] for the rest).
pub async fn where_used(
    pool: &PgPool,
    actor: &Actor,
    item_id: Uuid,
    limit: i64,
) -> AppResult<Vec<WhereUsed>> {
    Ok(sqlx::query_as::<_, WhereUsed>(sql!(
        "SELECT bl.id AS line_id, r.id AS parent_revision_id, i.id AS parent_item_id,
                i.number AS parent_number, r.code AS parent_code, r.name AS parent_name,
                r.state AS parent_state, bl.find_number, bl.quantity, rc.code AS released_child_code
         FROM bom_lines bl
         JOIN revisions r ON r.id = bl.parent_revision_id
         JOIN items i ON i.id = r.item_id
         LEFT JOIN revisions rc ON rc.id = bl.released_child_revision_id
         WHERE bl.child_item_id = $1 AND {}
         ORDER BY i.number, r.seq DESC
         LIMIT $3",
        access::item_visible("i", 2)
    ))
    .bind(item_id)
    .bind(&actor.hidden_projects)
    .bind(limit.max(1))
    .fetch_all(pool)
    .await?)
}

/// Number of distinct parent items that use the item but that the actor may
/// not read ("+N assemblies in groups you cannot see").
pub async fn hidden_parents(pool: &PgPool, actor: &Actor, item_id: Uuid) -> AppResult<i64> {
    if actor.hidden_projects.is_empty() {
        return Ok(0);
    }
    Ok(sqlx::query_scalar::<_, i64>(sql!(
        "SELECT COUNT(DISTINCT i.id)
         FROM bom_lines bl
         JOIN revisions r ON r.id = bl.parent_revision_id
         JOIN items i ON i.id = r.item_id
         WHERE bl.child_item_id = $1 AND NOT {}",
        access::item_visible("i", 2)
    ))
    .bind(item_id)
    .bind(&actor.hidden_projects)
    .fetch_one(pool)
    .await?)
}

/// Most levels a multi-level where-used report walks up.
pub const MAX_WHERE_USED_LEVELS: i32 = 25;
/// Most usages a multi-level where-used report returns.
pub const MAX_WHERE_USED_ROWS: i64 = 2000;

/// Multi-level where-used: every BOM line that uses the item or (up to
/// `levels` levels up) one of its parents. Like the single-level report it
/// looks at the BOMs of all revisions. Each item is reported on the lowest
/// level it is reached on: the walk goes up one level per query (the parents
/// not seen before form the next level), so a part used in thousands of
/// assemblies costs one query per level instead of a recursive expansion
/// of every path. The report stops at [`MAX_WHERE_USED_ROWS`] rows.
pub async fn where_used_levels(
    pool: &PgPool,
    actor: &Actor,
    item_id: Uuid,
    levels: i32,
) -> AppResult<Vec<WhereUsedLevel>> {
    let levels = levels.clamp(1, MAX_WHERE_USED_LEVELS);
    let mut out: Vec<WhereUsedLevel> = Vec::new();
    let mut seen = std::collections::HashSet::from([item_id]);
    let mut frontier = vec![item_id];
    // Only parents the actor may read are reported, and the walk goes up
    // only through them.
    let sql = format!(
        "SELECT $2::int AS level, ci.number AS child_number,
                bl.id AS line_id, r.id AS parent_revision_id, i.id AS parent_item_id,
                i.number AS parent_number, r.code AS parent_code, r.name AS parent_name,
                r.state AS parent_state, bl.find_number, bl.quantity, rc.code AS released_child_code
         FROM bom_lines bl
         JOIN items ci ON ci.id = bl.child_item_id
         JOIN revisions r ON r.id = bl.parent_revision_id
         JOIN items i ON i.id = r.item_id
         LEFT JOIN revisions rc ON rc.id = bl.released_child_revision_id
         WHERE bl.child_item_id = ANY($1) AND {}
         ORDER BY i.number, r.seq DESC, ci.number
         LIMIT $3",
        access::item_visible("i", 4)
    );
    for level in 1..=levels {
        let remaining = MAX_WHERE_USED_ROWS - out.len() as i64;
        if frontier.is_empty() || remaining <= 0 {
            break;
        }
        let rows = sqlx::query_as::<_, WhereUsedLevel>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(&frontier)
            .bind(level)
            .bind(remaining)
            .bind(&actor.hidden_projects)
            .fetch_all(pool)
            .await?;
        // A truncated level ends the report, so the next frontier is only
        // needed when every row of this level was read.
        frontier = rows
            .iter()
            .map(|r| r.usage.parent_item_id)
            .filter(|id| seen.insert(*id))
            .collect();
        out.extend(rows);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{suggest_rank, ItemFilter, LifecycleState};

    #[test]
    fn suggestions_rank_the_number_first_then_the_start_of_a_word() {
        // the exact number, then a number that starts with the text
        assert_eq!(suggest_rank("prt-000065", "PRT-000065", "Box"), 0);
        assert_eq!(suggest_rank(" PRT-0000 ", "PRT-000065", "Box"), 1);
        // a name or a word of it that starts with the text
        assert_eq!(suggest_rank("gegen", "PRT-000070", "Gegenrolle 40"), 2);
        assert_eq!(suggest_rank("rolle", "PRT-000070", "Gegen-Rolle"), 2);
        // inside a word or inside the number
        assert_eq!(suggest_rank("enrol", "PRT-000070", "Gegenrolle"), 3);
        assert_eq!(suggest_rank("000070", "PRT-000070", "Gegenrolle"), 3);
        // matched elsewhere (description, attributes, file name)
        assert_eq!(suggest_rank("kevlar", "PRT-000070", "Gegenrolle"), 4);
        assert_eq!(suggest_rank("  ", "PRT-000070", "Gegenrolle"), 4);
        // sorted by rank, the order of equal ranks stays
        let mut rows = [
            ("PRT-2", "Box cover"),
            ("PRT-1", "Cover plate"),
            ("COVER", "Lid"),
            ("PRT-3", "Hardcover"),
        ];
        rows.sort_by_key(|(number, name)| suggest_rank("cover", number, name));
        let numbers: Vec<&str> = rows.iter().map(|(n, _)| *n).collect();
        assert_eq!(numbers, ["COVER", "PRT-2", "PRT-1", "PRT-3"]);
    }

    #[test]
    fn only_a_plain_text_search_lists_similar_items() {
        let text = |q: &str| ItemFilter {
            query: Some(q.to_string()),
            ..ItemFilter::default()
        };
        assert_eq!(text(" brakt ").text_only(), Some("brakt"));
        assert_eq!(text("  ").text_only(), None);
        assert_eq!(ItemFilter::default().text_only(), None);
        let with_state = ItemFilter {
            state: Some(LifecycleState::Released),
            ..text("brakt")
        };
        assert_eq!(with_state.text_only(), None);
        let with_system = ItemFilter {
            system: Some("inventor".into()),
            ..text("brakt")
        };
        assert_eq!(with_system.text_only(), None);
        // an empty filter value counts as no filter
        let blank_system = ItemFilter {
            system: Some(" ".into()),
            ..text("brakt")
        };
        assert_eq!(blank_system.text_only(), Some("brakt"));
    }
}
