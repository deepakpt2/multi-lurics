//! SQL for the Library: works, their tree of sections, editions, and chapter text with its review.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use sqlx::types::Json;
use sqlx::PgConnection;
use uuid::Uuid;

type Res<T> = Result<T, sqlx::Error>;

/// A deity or tag of a work, with the address of its Browse page once it has one.
#[derive(Debug, Clone, Deserialize)]
pub struct TermRow {
    pub id: Uuid,
    pub name: String,
    pub slug: Option<String>,
}

/// The work's name in one language.
#[derive(Debug, Clone, Deserialize)]
pub struct NameRow {
    pub language: String,
    pub name: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct WorkRow {
    pub id: Uuid,
    pub slug: String,
    pub title: String,
    pub original_title: Option<String>,
    pub description: Option<String>,
    pub religion: Option<String>,
    /// Who it is by, or is traditionally said to be by.
    pub author: Option<String>,
    pub category: Option<String>,
    pub deity: Option<Json<TermRow>>,
    pub tags: Json<Vec<TermRow>>,
    pub names: Json<Vec<NameRow>>,
    /// The public cover picture.
    pub cover: Option<Uuid>,
    /// Language code of the work as composed.
    pub language: String,
    pub levels: Vec<String>,
    pub hidden: bool,
    pub version: i32,
    /// Chapters the public can read.
    pub chapters: i64,
    pub updated_at: DateTime<Utc>,
}

const WORK: &str = "
    SELECT w.id, w.slug, w.title, w.original_title, w.description, w.religion, w.author, w.category,
           (SELECT jsonb_build_object('id', d.id, 'name', d.name, 'slug', b.slug) FROM deities d
              LEFT JOIN browse_slugs b ON b.entity_type = 'deity' AND b.entity_id = d.id AND b.is_current
             WHERE d.id = w.deity_id) AS deity,
           coalesce((SELECT jsonb_agg(jsonb_build_object('id', g.id, 'name', g.name, 'slug', b.slug) ORDER BY wt.position, g.id)
              FROM library_work_tags wt JOIN tags g ON g.id = wt.tag_id
              LEFT JOIN browse_slugs b ON b.entity_type = 'tag' AND b.entity_id = g.id AND b.is_current
             WHERE wt.work_id = w.id), '[]') AS tags,
           coalesce((SELECT jsonb_agg(jsonb_build_object('language', coalesce(nl.iso639_1, nl.iso639_3), 'name', n.name)
                                      ORDER BY nl.name_en, nl.id)
              FROM library_work_names n JOIN languages nl ON nl.id = n.language_id
             WHERE n.work_id = w.id), '[]') AS names,
           (SELECT i.id FROM entity_images i
             WHERE i.entity_type = 'library_work' AND i.entity_id = w.id AND i.status = 'approved') AS cover,
           coalesce(l.iso639_1, l.iso639_3) AS language, w.levels, w.hidden_at IS NOT NULL AS hidden, w.version,
           (SELECT count(DISTINCT t.section_id) FROM library_texts t JOIN library_sections s ON s.id = t.section_id
             WHERE s.work_id = w.id AND t.published_revision_id IS NOT NULL) AS chapters,
           w.updated_at
    FROM library_works w JOIN languages l ON l.id = w.language_id";

pub async fn works(conn: &mut PgConnection) -> Res<Vec<WorkRow>> {
    sqlx::query_as(&format!("{WORK} ORDER BY lower(w.title), w.id"))
        .fetch_all(conn)
        .await
}

pub async fn work_by_slug(conn: &mut PgConnection, slug: &str) -> Res<Option<WorkRow>> {
    sqlx::query_as(&format!("{WORK} WHERE w.slug = $1"))
        .bind(slug)
        .fetch_optional(conn)
        .await
}

pub async fn work(conn: &mut PgConnection, id: Uuid) -> Res<Option<WorkRow>> {
    sqlx::query_as(&format!("{WORK} WHERE w.id = $1"))
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// Takes the work's row lock, so changes to its structure do not interleave.
pub async fn lock_work(conn: &mut PgConnection, id: Uuid) -> Res<bool> {
    Ok(
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM library_works WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(conn)
            .await?
            .is_some(),
    )
}

pub async fn work_slug_taken(conn: &mut PgConnection, slug: &str) -> Res<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM library_works WHERE slug = $1)")
        .bind(slug)
        .fetch_one(conn)
        .await
}

pub struct WorkData<'a> {
    pub title: &'a str,
    pub original_title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub religion: Option<&'a str>,
    pub author: Option<&'a str>,
    pub category: Option<&'a str>,
    pub deity_id: Option<Uuid>,
    pub language_id: Uuid,
    pub levels: &'a [String],
}

pub async fn insert_work(conn: &mut PgConnection, slug: &str, d: &WorkData<'_>, by: Uuid) -> Res<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO library_works (slug, title, original_title, description, religion, language_id, levels, created_by,
                                    author, category, deity_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(slug)
    .bind(d.title)
    .bind(d.original_title)
    .bind(d.description)
    .bind(d.religion)
    .bind(d.language_id)
    .bind(d.levels)
    .bind(by)
    .bind(d.author)
    .bind(d.category)
    .bind(d.deity_id)
    .fetch_one(conn)
    .await
}

pub async fn update_work(conn: &mut PgConnection, id: Uuid, d: &WorkData<'_>, hidden: bool) -> Res<()> {
    sqlx::query(
        "UPDATE library_works SET title = $2, original_title = $3, description = $4, religion = $5, language_id = $6,
                levels = $7, hidden_at = CASE WHEN $8 THEN coalesce(hidden_at, now()) END,
                author = $9, category = $10, deity_id = $11, version = version + 1, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(d.title)
    .bind(d.original_title)
    .bind(d.description)
    .bind(d.religion)
    .bind(d.language_id)
    .bind(d.levels)
    .bind(hidden)
    .bind(d.author)
    .bind(d.category)
    .bind(d.deity_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// Makes these the work's tags, in this order.
pub async fn set_work_tags(conn: &mut PgConnection, work_id: Uuid, tags: &[Uuid]) -> Res<()> {
    sqlx::query("DELETE FROM library_work_tags WHERE work_id = $1")
        .bind(work_id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO library_work_tags (work_id, tag_id, position)
         SELECT $1, t.id, t.n - 1 FROM unnest($2::uuid[]) WITH ORDINALITY AS t(id, n)
         ON CONFLICT DO NOTHING",
    )
    .bind(work_id)
    .bind(tags)
    .execute(conn)
    .await?;
    Ok(())
}

/// Makes these the work's names in other languages: `(language, name)`.
pub async fn set_work_names(conn: &mut PgConnection, work_id: Uuid, names: &[(Uuid, String)]) -> Res<()> {
    sqlx::query("DELETE FROM library_work_names WHERE work_id = $1")
        .bind(work_id)
        .execute(&mut *conn)
        .await?;
    for (language, name) in names {
        sqlx::query("INSERT INTO library_work_names (work_id, language_id, name) VALUES ($1, $2, $3)")
            .bind(work_id)
            .bind(language)
            .bind(name)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

pub async fn delete_work(conn: &mut PgConnection, id: Uuid) -> Res<()> {
    sqlx::query("DELETE FROM library_works WHERE id = $1")
        .bind(id)
        .execute(conn)
        .await?;
    Ok(())
}

/// Whether any chapter text was ever sent for the work (such history is never deleted).
pub async fn work_has_text(conn: &mut PgConnection, id: Uuid) -> Res<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM library_texts t JOIN library_sections s ON s.id = t.section_id WHERE s.work_id = $1)",
    )
    .bind(id)
    .fetch_one(conn)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SectionRow {
    pub id: Uuid,
    pub work_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub depth: i16,
    pub number: i32,
    pub slug: String,
    pub title: Option<String>,
    pub original_title: Option<String>,
    /// Set when the chapter has text the public can read.
    pub published_at: Option<DateTime<Utc>>,
    /// Revisions waiting for review.
    pub pending: i64,
}

const SECTION: &str = "
    SELECT s.id, s.work_id, s.parent_id, s.depth, s.number, s.slug, s.title, s.original_title,
           (SELECT max(t.published_at) FROM library_texts t
             WHERE t.section_id = s.id AND t.published_revision_id IS NOT NULL) AS published_at,
           (SELECT count(*) FROM library_texts t JOIN library_revisions r ON r.text_id = t.id
             WHERE t.section_id = s.id
               AND NOT EXISTS (SELECT 1 FROM library_decisions d WHERE d.revision_id = r.id)) AS pending
    FROM library_sections s";

/// Every section of a work; siblings come in reading order.
pub async fn sections(conn: &mut PgConnection, work_id: Uuid) -> Res<Vec<SectionRow>> {
    sqlx::query_as(&format!("{SECTION} WHERE s.work_id = $1 ORDER BY s.depth, s.number"))
        .bind(work_id)
        .fetch_all(conn)
        .await
}

pub async fn section(conn: &mut PgConnection, id: Uuid) -> Res<Option<SectionRow>> {
    sqlx::query_as(&format!("{SECTION} WHERE s.id = $1"))
        .bind(id)
        .fetch_optional(conn)
        .await
}

pub async fn child_by_number(
    conn: &mut PgConnection,
    work_id: Uuid,
    parent: Option<Uuid>,
    number: i32,
) -> Res<Option<SectionRow>> {
    sqlx::query_as(&format!(
        "{SECTION} WHERE s.work_id = $1 AND s.parent_id IS NOT DISTINCT FROM $2 AND s.number = $3"
    ))
    .bind(work_id)
    .bind(parent)
    .bind(number)
    .fetch_optional(conn)
    .await
}

pub async fn next_number(conn: &mut PgConnection, work_id: Uuid, parent: Option<Uuid>) -> Res<i32> {
    sqlx::query_scalar(
        "SELECT coalesce(max(number), 0) + 1 FROM library_sections
         WHERE work_id = $1 AND parent_id IS NOT DISTINCT FROM $2",
    )
    .bind(work_id)
    .bind(parent)
    .fetch_one(conn)
    .await
}

pub async fn section_slug_taken(conn: &mut PgConnection, work_id: Uuid, parent: Option<Uuid>, slug: &str) -> Res<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM library_sections
          WHERE work_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND slug = $3)",
    )
    .bind(work_id)
    .bind(parent)
    .bind(slug)
    .fetch_one(conn)
    .await
}

pub struct NewSection<'a> {
    pub work_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub depth: i16,
    pub number: i32,
    pub slug: &'a str,
    pub title: Option<&'a str>,
    pub original_title: Option<&'a str>,
}

pub async fn insert_section(conn: &mut PgConnection, s: &NewSection<'_>, by: Uuid) -> Res<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO library_sections (work_id, parent_id, depth, number, slug, title, original_title, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(s.work_id)
    .bind(s.parent_id)
    .bind(s.depth)
    .bind(s.number)
    .bind(s.slug)
    .bind(s.title)
    .bind(s.original_title)
    .bind(by)
    .fetch_one(conn)
    .await
}

pub async fn update_section(
    conn: &mut PgConnection,
    id: Uuid,
    number: i32,
    title: Option<&str>,
    original_title: Option<&str>,
) -> Res<()> {
    sqlx::query(
        "UPDATE library_sections SET number = $2, title = $3, original_title = $4, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(number)
    .bind(title)
    .bind(original_title)
    .execute(conn)
    .await?;
    Ok(())
}

/// Whether a section has parts under it or ever had text: then it stays.
pub async fn section_in_use(conn: &mut PgConnection, id: Uuid) -> Res<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM library_sections WHERE parent_id = $1)
             OR EXISTS (SELECT 1 FROM library_texts WHERE section_id = $1)",
    )
    .bind(id)
    .fetch_one(conn)
    .await
}

pub async fn delete_section(conn: &mut PgConnection, id: Uuid) -> Res<()> {
    sqlx::query("DELETE FROM library_sections WHERE id = $1")
        .bind(id)
        .execute(conn)
        .await?;
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct EditionRow {
    pub id: Uuid,
    pub work_id: Uuid,
    pub kind: String,
    pub language: String,
    pub script: String,
    pub rtl: bool,
    pub name: String,
    pub source: String,
    pub licence: String,
    pub translator: Option<String>,
    pub year: Option<i16>,
    /// Chapters the public can read in this text.
    pub chapters: i64,
}

const EDITION: &str = "
    SELECT e.id, e.work_id, e.type AS kind, coalesce(l.iso639_1, l.iso639_3) AS language, s.iso15924 AS script,
           s.is_rtl AS rtl, e.name, e.source, e.licence, e.translator, e.year,
           (SELECT count(*) FROM library_texts t
             WHERE t.edition_id = e.id AND t.published_revision_id IS NOT NULL) AS chapters
    FROM library_editions e JOIN languages l ON l.id = e.language_id JOIN scripts s ON s.id = e.script_id";

/// A work's texts: originals first, then in the order they were added. The first is the one read when
/// none is asked for.
pub async fn editions(conn: &mut PgConnection, work_id: Uuid) -> Res<Vec<EditionRow>> {
    sqlx::query_as(&format!(
        "{EDITION} WHERE e.work_id = $1 ORDER BY (e.type = 'original') DESC, e.created_at, e.id"
    ))
    .bind(work_id)
    .fetch_all(conn)
    .await
}

pub async fn edition(conn: &mut PgConnection, id: Uuid) -> Res<Option<EditionRow>> {
    sqlx::query_as(&format!("{EDITION} WHERE e.id = $1"))
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// Whether the work has another edition of this kind, language, script and name.
pub async fn edition_taken(
    conn: &mut PgConnection,
    work_id: Uuid,
    d: &EditionData<'_>,
    except: Option<Uuid>,
) -> Res<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM library_editions
          WHERE work_id = $1 AND type = $2 AND language_id = $3 AND script_id = $4 AND lower(name) = lower($5)
            AND id IS DISTINCT FROM $6)",
    )
    .bind(work_id)
    .bind(d.kind)
    .bind(d.language_id)
    .bind(d.script_id)
    .bind(d.name)
    .bind(except)
    .fetch_one(conn)
    .await
}

/// Whether any text was ever sent in this edition (such history is never deleted).
pub async fn edition_has_text(conn: &mut PgConnection, id: Uuid) -> Res<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM library_texts WHERE edition_id = $1)")
        .bind(id)
        .fetch_one(conn)
        .await
}

pub async fn delete_edition(conn: &mut PgConnection, id: Uuid) -> Res<()> {
    sqlx::query("DELETE FROM library_editions WHERE id = $1")
        .bind(id)
        .execute(conn)
        .await?;
    Ok(())
}

pub struct EditionData<'a> {
    pub kind: &'a str,
    pub language_id: Uuid,
    pub script_id: Uuid,
    pub name: &'a str,
    pub source: &'a str,
    pub licence: &'a str,
    pub translator: Option<&'a str>,
    pub year: Option<i16>,
}

pub async fn insert_edition(conn: &mut PgConnection, work_id: Uuid, d: &EditionData<'_>, by: Uuid) -> Res<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO library_editions (work_id, type, language_id, script_id, name, source, licence, created_by,
                                       translator, year)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(work_id)
    .bind(d.kind)
    .bind(d.language_id)
    .bind(d.script_id)
    .bind(d.name)
    .bind(d.source)
    .bind(d.licence)
    .bind(by)
    .bind(d.translator)
    .bind(d.year)
    .fetch_one(conn)
    .await
}

pub async fn update_edition(conn: &mut PgConnection, id: Uuid, d: &EditionData<'_>) -> Res<()> {
    sqlx::query(
        "UPDATE library_editions SET type = $2, language_id = $3, script_id = $4, name = $5, source = $6,
                licence = $7, translator = $8, year = $9, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(d.kind)
    .bind(d.language_id)
    .bind(d.script_id)
    .bind(d.name)
    .bind(d.source)
    .bind(d.licence)
    .bind(d.translator)
    .bind(d.year)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TextRow {
    pub id: Uuid,
    pub section_id: Uuid,
    pub published_revision_id: Option<Uuid>,
}

/// The chapter's text slot in this edition, made if missing, and locked until the transaction ends.
pub async fn lock_text(conn: &mut PgConnection, section_id: Uuid, edition_id: Uuid) -> Res<TextRow> {
    sqlx::query(
        "INSERT INTO library_texts (section_id, edition_id) VALUES ($1, $2) ON CONFLICT (section_id, edition_id) DO NOTHING",
    )
    .bind(section_id)
    .bind(edition_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query_as(
        "SELECT id, section_id, published_revision_id FROM library_texts
         WHERE section_id = $1 AND edition_id = $2 FOR UPDATE",
    )
    .bind(section_id)
    .bind(edition_id)
    .fetch_one(conn)
    .await
}

pub async fn lock_text_of_revision(conn: &mut PgConnection, revision_id: Uuid) -> Res<Option<TextRow>> {
    sqlx::query_as(
        "SELECT t.id, t.section_id, t.published_revision_id FROM library_texts t
         JOIN library_revisions r ON r.text_id = t.id WHERE r.id = $1 FOR UPDATE OF t",
    )
    .bind(revision_id)
    .fetch_optional(conn)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RevisionRow {
    pub id: Uuid,
    pub section_id: Uuid,
    pub edition_id: Uuid,
    pub base_revision_id: Option<Uuid>,
    pub published_revision_id: Option<Uuid>,
    pub body: String,
    pub note: Option<String>,
    pub created_by: Uuid,
    pub created_by_name: String,
    pub created_at: DateTime<Utc>,
    /// `None` while it waits for review.
    pub decision: Option<String>,
    pub decision_note: Option<String>,
}

const REVISION: &str = "
    SELECT r.id, t.section_id, t.edition_id, r.base_revision_id, t.published_revision_id, r.body, r.note, r.created_by,
           u.display_name AS created_by_name, r.created_at, d.decision, d.note AS decision_note
    FROM library_revisions r
    JOIN library_texts t ON t.id = r.text_id
    JOIN users u ON u.id = r.created_by
    LEFT JOIN library_decisions d ON d.revision_id = r.id";

pub async fn revision(conn: &mut PgConnection, id: Uuid) -> Res<Option<RevisionRow>> {
    sqlx::query_as(&format!("{REVISION} WHERE r.id = $1"))
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// A chapter's revisions, newest first; `only_for` limits them to the published one and that person's own.
pub async fn history(
    conn: &mut PgConnection,
    section_id: Uuid,
    edition_id: Uuid,
    only_for: Option<Uuid>,
) -> Res<Vec<RevisionRow>> {
    sqlx::query_as(&format!(
        "{REVISION} WHERE t.section_id = $1 AND t.edition_id = $2
            AND ($3::uuid IS NULL OR r.created_by = $3 OR r.id = t.published_revision_id)
         ORDER BY r.created_at DESC, r.id DESC LIMIT 50"
    ))
    .bind(section_id)
    .bind(edition_id)
    .bind(only_for)
    .fetch_all(conn)
    .await
}

/// The published text of a chapter.
pub async fn published(conn: &mut PgConnection, section_id: Uuid, edition_id: Uuid) -> Res<Option<RevisionRow>> {
    sqlx::query_as(&format!(
        "{REVISION} WHERE t.section_id = $1 AND t.edition_id = $2 AND r.id = t.published_revision_id"
    ))
    .bind(section_id)
    .bind(edition_id)
    .fetch_optional(conn)
    .await
}

/// A chapter's published texts, one for each edition that has one.
pub async fn published_all(conn: &mut PgConnection, section_id: Uuid) -> Res<Vec<RevisionRow>> {
    sqlx::query_as(&format!(
        "{REVISION} WHERE t.section_id = $1 AND r.id = t.published_revision_id"
    ))
    .bind(section_id)
    .fetch_all(conn)
    .await
}

/// Whether this exact text is already published or waiting for review.
pub async fn text_known(conn: &mut PgConnection, text_id: Uuid, body: &str) -> Res<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS (
            SELECT 1 FROM library_revisions r JOIN library_texts t ON t.id = r.text_id
            WHERE t.id = $1 AND r.body = $2
              AND (r.id = t.published_revision_id
                   OR NOT EXISTS (SELECT 1 FROM library_decisions d WHERE d.revision_id = r.id)))",
    )
    .bind(text_id)
    .bind(body)
    .fetch_one(conn)
    .await
}

pub async fn insert_revision(
    conn: &mut PgConnection,
    text_id: Uuid,
    base: Option<Uuid>,
    body: &str,
    note: Option<&str>,
    by: Uuid,
) -> Res<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO library_revisions (text_id, base_revision_id, body, note, created_by, created_at)
         VALUES ($1, $2, $3, $4, $5, clock_timestamp()) RETURNING id",
    )
    .bind(text_id)
    .bind(base)
    .bind(body)
    .bind(note)
    .bind(by)
    .fetch_one(conn)
    .await
}

/// Closes this author's earlier waiting revisions of a text: only their newest one is reviewed.
pub async fn supersede(conn: &mut PgConnection, text_id: Uuid, author: Uuid) -> Res<u64> {
    Ok(sqlx::query(
        "INSERT INTO library_decisions (revision_id, decision, decided_by)
         SELECT r.id, 'superseded', $2 FROM library_revisions r
         WHERE r.text_id = $1 AND r.created_by = $2
           AND NOT EXISTS (SELECT 1 FROM library_decisions d WHERE d.revision_id = r.id)",
    )
    .bind(text_id)
    .bind(author)
    .execute(conn)
    .await?
    .rows_affected())
}

pub async fn decide(
    conn: &mut PgConnection,
    revision_id: Uuid,
    decision: &str,
    note: Option<&str>,
    by: Uuid,
) -> Res<()> {
    sqlx::query("INSERT INTO library_decisions (revision_id, decision, note, decided_by) VALUES ($1, $2, $3, $4)")
        .bind(revision_id)
        .bind(decision)
        .bind(note)
        .bind(by)
        .execute(conn)
        .await?;
    Ok(())
}

/// Moves what the public reads; `None` takes the chapter down. `verses` are the first and last number of
/// each verse of that text. Songs that link to the chapter have their pages drawn again.
pub async fn set_published(
    conn: &mut PgConnection,
    text_id: Uuid,
    revision: Option<Uuid>,
    verses: &[(i32, i32)],
) -> Res<()> {
    let (from, to): (Vec<i32>, Vec<i32>) = verses.iter().copied().unzip();
    sqlx::query(
        "UPDATE library_texts SET published_revision_id = $2,
                published_at = CASE WHEN $2::uuid IS NULL THEN NULL ELSE now() END,
                verses = CASE WHEN $2::uuid IS NULL THEN NULL ELSE
                    (SELECT coalesce(range_agg(int4range(v.a, v.b, '[]')), '{}'::int4multirange)
                     FROM unnest($3::int[], $4::int[]) AS v (a, b)) END
         WHERE id = $1",
    )
    .bind(text_id)
    .bind(revision)
    .bind(from)
    .bind(to)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "SELECT search_enqueue('song', x.song_id) FROM (
             SELECT DISTINCT p.song_id FROM song_passages p
             JOIN library_texts t ON t.section_id = p.section_id WHERE t.id = $1
         ) x",
    )
    .bind(text_id)
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PendingRow {
    pub revision_id: Uuid,
    pub work_id: Uuid,
    pub section_id: Uuid,
    pub edition_id: Uuid,
    pub note: Option<String>,
    pub created_by_name: String,
    pub created_at: DateTime<Utc>,
    /// The chapter already has published text.
    pub replaces: bool,
    /// The published text changed after this one was written: it can only be refused.
    pub stale: bool,
}

/// Everything waiting for review, by work and then reading order, with the total.
pub async fn pending(conn: &mut PgConnection, work: Option<Uuid>, limit: i64) -> Res<(Vec<PendingRow>, i64)> {
    let rows = sqlx::query_as(
        "WITH RECURSIVE place AS (
             SELECT id, work_id, ARRAY[number] AS at FROM library_sections WHERE parent_id IS NULL
             UNION ALL
             SELECT s.id, s.work_id, p.at || s.number FROM library_sections s JOIN place p ON p.id = s.parent_id
         )
         SELECT r.id AS revision_id, p.work_id, t.section_id, t.edition_id, r.note, u.display_name AS created_by_name, r.created_at,
                t.published_revision_id IS NOT NULL AS replaces,
                r.base_revision_id IS DISTINCT FROM t.published_revision_id AS stale
         FROM library_revisions r
         JOIN library_texts t ON t.id = r.text_id
         JOIN place p ON p.id = t.section_id
         JOIN library_works w ON w.id = p.work_id
         JOIN users u ON u.id = r.created_by
         WHERE NOT EXISTS (SELECT 1 FROM library_decisions d WHERE d.revision_id = r.id)
           AND ($1::uuid IS NULL OR p.work_id = $1)
         ORDER BY lower(w.title), w.id, p.at, t.edition_id, r.created_at
         LIMIT $2",
    )
    .bind(work)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;
    let total = sqlx::query_scalar(
        "SELECT count(*) FROM library_revisions r
         JOIN library_texts t ON t.id = r.text_id JOIN library_sections s ON s.id = t.section_id
         WHERE NOT EXISTS (SELECT 1 FROM library_decisions d WHERE d.revision_id = r.id)
           AND ($1::uuid IS NULL OR s.work_id = $1)",
    )
    .bind(work)
    .fetch_one(conn)
    .await?;
    Ok((rows, total))
}
