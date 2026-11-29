//! Moderation tools beyond single decisions: what is waiting in each queue, merging a duplicate song into
//! the one that stays, and correcting the names of ragas, deities and tags.

use crate::catalogue::{check_version, record, settle};
use crate::removals::conflict;
use crate::{authz, images, App, AppError, RequestMeta};
use domain::catalogue as dc;
use domain::{DomainError, Principal, Role};
use infrastructure::{catalogue as cat, outbox, AppTx};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

// ---------- what is waiting ----------

/// Open items per queue.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Summary {
    pub lyrics: i64,
    pub corrections: i64,
    pub reports: i64,
    pub appeals: i64,
    pub images: i64,
    pub proposals: i64,
    pub translations: i64,
    pub aliases: i64,
    pub legal_notices: i64,
    /// Only administrators decide these; zero for anyone else.
    pub legal_appeals: i64,
    /// Library chapter text waiting for review.
    pub library: i64,
    /// Links from songs to Library passages that no longer lead where they did.
    pub library_links: i64,
}

pub async fn summary(app: &App, p: &Principal) -> Result<Summary, AppError> {
    authz::require_role(p, Role::Moderator)?;
    Ok(sqlx::query_as(
        "SELECT
            (SELECT count(*) FROM contributions WHERE status IN ('pending', 'approved')) AS lyrics,
            (SELECT count(*) FROM lyric_corrections k JOIN contributions c ON c.id = k.contribution_id
             WHERE k.status = 'pending' AND c.published_revision_id IS NOT NULL) AS corrections,
            (SELECT count(*) FROM reports WHERE status = 'open') AS reports,
            (SELECT count(*) FROM appeals WHERE status = 'open') AS appeals,
            (SELECT count(*) FROM entity_images WHERE status = 'pending') AS images,
            (SELECT count(*) FROM entity_proposals WHERE status = 'pending') AS proposals,
            (SELECT count(*) FROM entity_localizations WHERE verification_state = 'pending') AS translations,
            (SELECT count(*) FROM entity_aliases WHERE verification_state = 'pending') AS aliases,
            (SELECT count(*) FROM legal_notices WHERE status = 'open') AS legal_notices,
            (SELECT count(*) FROM takedown_appeals WHERE status = 'open' AND $1) AS legal_appeals,
            (SELECT count(*) FROM library_revisions r
             WHERE NOT EXISTS (SELECT 1 FROM library_decisions d WHERE d.revision_id = r.id)) AS library,
            (SELECT count(*) FROM song_passage_states p JOIN songs s ON s.id = p.song_id
             WHERE p.status <> 'ok' AND s.hidden_at IS NULL) AS library_links",
    )
    .bind(p.has_role(Role::Admin))
    .fetch_one(&app.pool)
    .await?)
}

// ---------- duplicate songs ----------

#[derive(Debug, Clone)]
pub struct SongMerge {
    pub from_id: Uuid,
    pub into_id: Uuid,
    pub expected_from_version: Option<i32>,
    pub expected_into_version: Option<i32>,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SongMerged {
    pub from_id: Uuid,
    pub into_id: Uuid,
    /// Lyrics that moved to the surviving song.
    pub lyrics: i64,
}

#[derive(sqlx::FromRow)]
struct Locked {
    id: Uuid,
    title: String,
    version: i32,
    hidden: bool,
}

/// Moves a duplicate's lyrics, credits, tags and names onto the song that stays, fills that song's empty
/// details from it, and leaves the duplicate hidden, pointing at the survivor. It cannot be undone.
pub async fn merge_songs(app: &App, p: &Principal, meta: &RequestMeta, i: SongMerge) -> Result<SongMerged, AppError> {
    authz::require_role(p, Role::Admin)?;
    if i.from_id == i.into_id {
        return Err(DomainError::invalid("into_id", "same_entity").into());
    }
    let note = i.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > 1000) {
        return Err(DomainError::invalid("note", "too_long").into());
    }
    let (merged, retired) = settle(
        async {
            let mut tx = AppTx::begin(&app.pool).await?;
            let rows: Vec<Locked> = sqlx::query_as(
                "SELECT id, title, version, hidden_at IS NOT NULL AS hidden FROM songs WHERE id = ANY($1)
                 ORDER BY id FOR UPDATE",
            )
            .bind(vec![i.from_id, i.into_id])
            .fetch_all(&mut *tx)
            .await?;
            let find = |id| rows.iter().find(|r| r.id == id);
            let (Some(from), Some(into)) = (find(i.from_id), find(i.into_id)) else {
                return Err(AppError::NotFound { entity: "song" });
            };
            if from.hidden || into.hidden {
                return Err(conflict("removed"));
            }
            check_version(i.expected_from_version, from.version)?;
            check_version(i.expected_into_version, into.version)?;
            let lyrics = move_song(&mut tx, p, from.id, into.id).await?;
            let retired = images::on_merge(&mut tx, "song", from.id, into.id).await?;
            record(
                &mut tx,
                p,
                meta,
                "song.merged",
                "song",
                into.id,
                Some(json!({ "from_id": from.id, "title": from.title })),
                Some(json!({ "into_id": into.id, "lyrics": lyrics, "note": note })),
            )
            .await?;
            tx.commit().await?;
            let merged = SongMerged {
                from_id: i.from_id,
                into_id: i.into_id,
                lyrics,
            };
            Ok((merged, retired))
        }
        .await,
    )?;
    // Only once the merge is certain: files of the pictures it retired.
    for id in retired {
        let _ = app.media.delete_prefix(&id.to_string()).await;
    }
    Ok(merged)
}

async fn move_song(conn: &mut PgConnection, p: &Principal, from: Uuid, into: Uuid) -> Result<i64, AppError> {
    // Where the surviving song already has the primary lyric of a slot, the newcomer becomes an alternative.
    sqlx::query(
        "UPDATE contributions f SET is_primary = false WHERE f.song_id = $1 AND f.is_primary AND EXISTS (
            SELECT 1 FROM contributions i WHERE i.song_id = $2 AND i.is_primary AND i.type = f.type
              AND i.language_id = f.language_id AND i.script_id = f.script_id)",
    )
    .bind(from)
    .bind(into)
    .execute(&mut *conn)
    .await?;
    let moved: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "UPDATE contributions SET song_id = $2, updated_at = now() WHERE song_id = $1
         RETURNING id, published_revision_id",
    )
    .bind(from)
    .bind(into)
    .fetch_all(&mut *conn)
    .await?;
    for (id, published) in &moved {
        sqlx::query("SELECT lyric_search_refresh($1)")
            .bind(id)
            .execute(&mut *conn)
            .await?;
        if let Some(revision) = published {
            outbox::enqueue(
                conn,
                "lyrics.published",
                "contribution",
                *id,
                json!({ "contribution_id": id, "revision_id": revision, "song_id": into, "primary": false }),
            )
            .await?;
        }
    }
    for sql in [
        "INSERT INTO song_credits (song_id, artist_id, role, position)
         SELECT $2, artist_id, role,
                position + coalesce((SELECT max(position) + 1 FROM song_credits WHERE song_id = $2), 0)
         FROM song_credits WHERE song_id = $1
         ON CONFLICT DO NOTHING",
        "INSERT INTO song_tags (song_id, tag_id, position)
         SELECT $2, tag_id, position + coalesce((SELECT max(position) + 1 FROM song_tags WHERE song_id = $2), 0)
         FROM song_tags WHERE song_id = $1
         ON CONFLICT DO NOTHING",
        "INSERT INTO song_passages
             (song_id, section_id, verse_from, verse_to, relation, position, created_by, created_at)
         SELECT $2, section_id, verse_from, verse_to, relation,
                position + coalesce((SELECT max(position) + 1 FROM song_passages WHERE song_id = $2), 0),
                created_by, created_at
         FROM song_passages WHERE song_id = $1
         ON CONFLICT DO NOTHING",
        // Only empty details are filled. Devotional details apply to devotional songs, and the name in the
        // song's language only to a song in the same language.
        "UPDATE songs t SET
             album_id = coalesce(t.album_id, f.album_id),
             year = coalesce(t.year, f.year),
             raga_id = coalesce(t.raga_id, f.raga_id),
             youtube_id = coalesce(t.youtube_id, f.youtube_id),
             original_title = coalesce(t.original_title,
                 CASE WHEN t.language_id = f.language_id THEN f.original_title END),
             deity_id = CASE WHEN t.category = 'devotional' THEN coalesce(t.deity_id, f.deity_id) END,
             devotional_form = CASE WHEN t.category = 'devotional' THEN coalesce(t.devotional_form, f.devotional_form) END,
             source_work = CASE WHEN t.category = 'devotional' THEN coalesce(t.source_work, f.source_work) END,
             occasions = CASE WHEN t.category = 'devotional' AND t.occasions = '{}' THEN f.occasions ELSE t.occasions END,
             version = t.version + 1, updated_at = now()
         FROM songs f WHERE f.id = $1 AND t.id = $2",
        // Translated and alternative names move unless the survivor already holds that place.
        "UPDATE entity_localizations l SET entity_id = $2, is_preferred = l.is_preferred AND NOT EXISTS (
                SELECT 1 FROM entity_localizations k WHERE k.entity_type = 'song' AND k.entity_id = $2
                  AND k.language_id = l.language_id AND k.is_preferred), updated_at = now()
         WHERE l.entity_type = 'song' AND l.entity_id = $1 AND NOT EXISTS (
                SELECT 1 FROM entity_localizations k WHERE k.entity_type = 'song' AND k.entity_id = $2
                  AND k.language_id = l.language_id AND k.script_id IS NOT DISTINCT FROM l.script_id
                  AND k.merged_from_id IS NULL)",
        "UPDATE entity_aliases a SET entity_id = $2
         WHERE a.entity_type = 'song' AND a.entity_id = $1 AND NOT EXISTS (
                SELECT 1 FROM entity_aliases k WHERE k.entity_type = 'song' AND k.entity_id = $2
                  AND lower(k.alias) = lower(a.alias) AND k.language_id IS NOT DISTINCT FROM a.language_id
                  AND k.script_id IS NOT DISTINCT FROM a.script_id)",
    ] {
        sqlx::query(sql).bind(from).bind(into).execute(&mut *conn).await?;
    }
    // People still find the song by the duplicate's name.
    sqlx::query(
        "INSERT INTO entity_aliases (entity_type, entity_id, alias, source, verification_state, created_by,
                                     verified_by, verified_at)
         SELECT 'song', $2, f.title, 'Merged song ' || f.id::text, 'verified', $3, $3, now()
         FROM songs f JOIN songs t ON t.id = $2 WHERE f.id = $1 AND lower(f.title) <> lower(t.title)
         ON CONFLICT DO NOTHING",
    )
    .bind(from)
    .bind(into)
    .bind(p.user_id)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM editors_picks WHERE song_id = $1")
        .bind(from)
        .execute(&mut *conn)
        .await?;
    sqlx::query("UPDATE songs SET merged_into_id = $2 WHERE merged_into_id = $1")
        .bind(from)
        .bind(into)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE songs SET hidden_at = now(), merged_into_id = $2, version = version + 1, updated_at = now()
         WHERE id = $1",
    )
    .bind(from)
    .bind(into)
    .execute(&mut *conn)
    .await?;
    for id in [from, into] {
        sqlx::query("SELECT search_enqueue_song($1)")
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(moved.len() as i64)
}

// ---------- ragas, deities and tags ----------

/// The kind and its table. Fixed names, never user input.
fn term(kind: &str) -> Result<(&'static str, &'static str), AppError> {
    Ok(match kind {
        "raga" => ("raga", "ragas"),
        "deity" => ("deity", "deities"),
        "tag" => ("tag", "tags"),
        _ => return Err(AppError::NotFound { entity: "kind" }),
    })
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Term {
    pub id: Uuid,
    pub name: String,
    /// Needed to rename or merge it.
    pub version: i32,
    pub songs: i64,
}

fn term_select(kind: &str, table: &str) -> String {
    let uses = match kind {
        "raga" => "SELECT count(*) FROM songs s WHERE s.raga_id = t.id",
        "deity" => "SELECT count(*) FROM songs s WHERE s.deity_id = t.id",
        _ => "SELECT count(*) FROM song_tags s WHERE s.tag_id = t.id",
    };
    format!("SELECT t.id, t.name, t.version, ({uses}) AS songs FROM {table} t")
}

/// Up to 100 of one kind by name; `q` narrows to names containing it.
pub async fn terms(app: &App, p: &Principal, kind: &str, q: Option<&str>) -> Result<Vec<Term>, AppError> {
    authz::require_role(p, Role::Moderator)?;
    let (kind, table) = term(kind)?;
    let q = q
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| q.chars().take(100).collect::<String>());
    let select = term_select(kind, table);
    Ok(sqlx::query_as(&format!(
        "{select} WHERE $1::text IS NULL OR position(lower($1) IN lower(t.name)) > 0
         ORDER BY lower(t.name), t.id LIMIT 100"
    ))
    .bind(q)
    .fetch_all(&app.pool)
    .await?)
}

/// Corrects a name. A name another record of the same kind already answers to is refused, naming it, so
/// the two can be merged instead.
pub async fn rename_term(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    kind: &str,
    id: Uuid,
    name: &str,
    expected_version: Option<i32>,
) -> Result<Term, AppError> {
    authz::require_role(p, Role::Moderator)?;
    let (kind, table) = term(kind)?;
    let name = dc::short_name("name", Some(name))?.ok_or_else(|| DomainError::invalid("name", "required"))?;
    settle(
        async {
            let mut tx = AppTx::begin(&app.pool).await?;
            let (old, version): (String, i32) =
                sqlx::query_as(&format!("SELECT name, version FROM {table} WHERE id = $1 FOR UPDATE"))
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or(AppError::NotFound { entity: kind })?;
            check_version(expected_version, version)?;
            if old == name {
                return Err(DomainError::invalid("name", "unchanged").into());
            }
            if let Some(other) = cat::find_terms(&mut tx, kind, &name)
                .await?
                .into_iter()
                .find(|f| *f != id)
            {
                return Err(AppError::Taken {
                    code: "name_taken",
                    existing_id: Some(other),
                });
            }
            sqlx::query(&format!(
                "UPDATE {table} SET name = $2, version = version + 1, updated_at = now() WHERE id = $1"
            ))
            .bind(id)
            .bind(&name)
            .execute(&mut *tx)
            .await?;
            record(
                &mut tx,
                p,
                meta,
                &format!("{kind}.renamed"),
                kind,
                id,
                Some(json!({ "name": old })),
                Some(json!({ "name": name })),
            )
            .await?;
            let select = term_select(kind, table);
            let row = sqlx::query_as(&format!("{select} WHERE t.id = $1"))
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok(row)
        }
        .await,
    )
}
