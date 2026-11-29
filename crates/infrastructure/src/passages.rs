//! SQL for the links between songs and Library passages.

use sqlx::PgConnection;
use uuid::Uuid;

type Res<T> = Result<T, sqlx::Error>;

/// A song's link to a passage, with whether it still leads there.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PassageRow {
    pub song_id: Uuid,
    pub section_id: Uuid,
    pub verse_from: Option<i32>,
    pub verse_to: Option<i32>,
    pub relation: String,
    pub work_id: Uuid,
    /// `ok`, `verses_missing` or `unavailable`.
    pub status: String,
}

const PASSAGE: &str = "
    SELECT p.song_id, p.section_id, p.verse_from, p.verse_to, p.relation, p.work_id, p.status
    FROM song_passage_states p";

/// A song's links, in the order they were given.
pub async fn of_song(conn: &mut PgConnection, song_id: Uuid) -> Res<Vec<PassageRow>> {
    sqlx::query_as(&format!("{PASSAGE} WHERE p.song_id = $1 ORDER BY p.position"))
        .bind(song_id)
        .fetch_all(conn)
        .await
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassageData {
    pub section_id: Uuid,
    pub verse_from: Option<i32>,
    pub verse_to: Option<i32>,
    pub relation: String,
}

/// Replaces a song's links.
pub async fn replace(conn: &mut PgConnection, song_id: Uuid, list: &[PassageData], by: Uuid) -> Res<()> {
    sqlx::query("DELETE FROM song_passages WHERE song_id = $1")
        .bind(song_id)
        .execute(&mut *conn)
        .await?;
    for (position, p) in list.iter().enumerate() {
        sqlx::query(
            "INSERT INTO song_passages (song_id, section_id, verse_from, verse_to, relation, position, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(song_id)
        .bind(p.section_id)
        .bind(p.verse_from)
        .bind(p.verse_to)
        .bind(&p.relation)
        .bind(position as i32)
        .bind(by)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Whether a link can be made to a chapter: it is public, and has the verses asked for.
#[derive(Debug, Clone, Copy, sqlx::FromRow)]
pub struct Target {
    pub is_chapter: bool,
    pub public: bool,
    pub has_verses: bool,
}

pub async fn target(
    conn: &mut PgConnection,
    section_id: Uuid,
    from: Option<i32>,
    to: Option<i32>,
) -> Res<Option<Target>> {
    sqlx::query_as(
        "SELECT x.depth = cardinality(w.levels) AS is_chapter,
                w.hidden_at IS NULL AND t.readable AS public,
                $2::int IS NULL OR t.covers AS has_verses
         FROM library_sections x
         JOIN library_works w ON w.id = x.work_id
         CROSS JOIN LATERAL (
             SELECT count(*) > 0 AS readable,
                    coalesce(bool_or(t.verses @> $2::int AND t.verses @> $3::int), false) AS covers
             FROM library_texts t
             WHERE t.section_id = x.id AND t.published_revision_id IS NOT NULL
         ) t
         WHERE x.id = $1",
    )
    .bind(section_id)
    .bind(from)
    .bind(to)
    .fetch_optional(conn)
    .await
}

/// A public song that links to a chapter.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UsedInRow {
    pub song_id: Uuid,
    pub slug: String,
    pub title: String,
    pub original_title: Option<String>,
    pub verse_from: Option<i32>,
    pub verse_to: Option<i32>,
    pub relation: String,
}

/// The songs readers can open that link to this chapter, by verse and then name.
pub async fn used_in(conn: &mut PgConnection, section_id: Uuid, limit: i64) -> Res<Vec<UsedInRow>> {
    sqlx::query_as(
        "SELECT s.id AS song_id, song_address(s.id) AS slug, s.title, s.original_title, p.verse_from, p.verse_to,
                p.relation
         FROM song_passages p JOIN songs s ON s.id = p.song_id
         WHERE p.section_id = $1 AND s.hidden_at IS NULL AND seo_is_public('song', s.id)
         ORDER BY p.verse_from NULLS FIRST, p.verse_to, lower(s.title), s.id
         LIMIT $2",
    )
    .bind(section_id)
    .bind(limit)
    .fetch_all(conn)
    .await
}

/// A link a moderator should look at.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AttentionRow {
    pub song_id: Uuid,
    pub slug: String,
    pub title: String,
    pub section_id: Uuid,
    pub verse_from: Option<i32>,
    pub verse_to: Option<i32>,
    pub relation: String,
    pub work_id: Uuid,
    pub status: String,
}

/// Links that no longer lead where they did, with the total.
pub async fn attention(conn: &mut PgConnection, limit: i64) -> Res<(Vec<AttentionRow>, i64)> {
    const FROM: &str = "FROM song_passage_states p JOIN songs s ON s.id = p.song_id
                        WHERE p.status <> 'ok' AND s.hidden_at IS NULL";
    let rows = sqlx::query_as(&format!(
        "SELECT s.id AS song_id, song_address(s.id) AS slug, s.title, p.section_id, p.verse_from, p.verse_to,
                p.relation, p.work_id, p.status
         {FROM} ORDER BY lower(s.title), s.id, p.position LIMIT $1"
    ))
    .bind(limit)
    .fetch_all(&mut *conn)
    .await?;
    let total = sqlx::query_scalar(&format!("SELECT count(*) {FROM}"))
        .fetch_one(conn)
        .await?;
    Ok((rows, total))
}

/// Has the pages of the songs that link into a work drawn again, after its names or visibility change.
pub async fn refresh_songs(conn: &mut PgConnection, work_id: Uuid) -> Res<()> {
    sqlx::query(
        "SELECT search_enqueue('song', x.song_id) FROM (
             SELECT DISTINCT p.song_id FROM song_passages p JOIN library_sections s ON s.id = p.section_id
             WHERE s.work_id = $1
         ) x",
    )
    .bind(work_id)
    .execute(conn)
    .await?;
    Ok(())
}
