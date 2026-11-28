//! Taking content down and putting it back. Nothing is deleted: each takedown changes the record so the
//! public no longer sees it and writes a row holding what is needed to restore it.

use crate::catalogue::record;
use crate::community;
use crate::pagination::{self, Cursor, Page};
use crate::{App, AppError, RequestMeta};
use chrono::{DateTime, Utc};
use domain::{DomainError, Principal};
use infrastructure::community as com;
use infrastructure::lyrics as lyr;
use infrastructure::{legal, outbox, AppTx};
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

/// What can be taken down, in the order a bulk restore needs: a song, artist or album comes back before
/// the things attached to it.
pub const KINDS: [&str; 8] = [
    "song",
    "artist",
    "album",
    "lyric",
    "comment",
    "image",
    "translation",
    "alias",
];

pub const MAX_REASON: usize = 1000;

pub(crate) fn conflict(code: &'static str) -> AppError {
    AppError::Conflict {
        code,
        current_revision_id: None,
    }
}

fn missing(entity: &'static str) -> AppError {
    AppError::NotFound { entity }
}

pub(crate) fn kind_of(raw: &str) -> Result<&'static str, AppError> {
    KINDS
        .into_iter()
        .find(|k| *k == raw)
        .ok_or_else(|| DomainError::invalid("kind", "invalid_choice").into())
}

/// A trimmed, non-empty reason.
pub(crate) fn reason(raw: &str) -> Result<String, AppError> {
    let r = raw.trim();
    if r.is_empty() {
        return Err(DomainError::invalid("reason", "required").into());
    }
    if r.chars().count() > MAX_REASON {
        return Err(DomainError::invalid("reason", "too_long").into());
    }
    Ok(r.to_owned())
}

/// The name audit entries use for what a removal acted on.
fn audit_target(kind: &str) -> &'static str {
    match kind {
        "lyric" => "contribution",
        "comment" => "comment",
        "song" => "song",
        "artist" => "artist",
        "album" => "album",
        "image" => "entity_image",
        "translation" => "entity_localization",
        _ => "entity_alias",
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Takedown<'a> {
    pub kind: &'static str,
    pub target: Uuid,
    pub reason: &'a str,
    /// Removals made together when an account is disabled.
    pub batch: Option<Uuid>,
    pub parent: Option<Uuid>,
    /// A comment hidden on its own for breaking the rules costs its author reputation.
    pub penalise: bool,
}

/// Writes the removal row. A row left open by a change made elsewhere (a name verified again, say) is
/// closed first, so the new one is the only open one.
async fn open(conn: &mut PgConnection, p: &Principal, t: &Takedown<'_>, previous: Value) -> Result<Uuid, AppError> {
    sqlx::query(
        "UPDATE content_removals SET restored_at = now(), restored_by = $3
         WHERE kind = $1 AND target_id = $2 AND restored_at IS NULL",
    )
    .bind(t.kind)
    .bind(t.target)
    .bind(p.user_id)
    .execute(&mut *conn)
    .await?;
    Ok(sqlx::query_scalar(
        "INSERT INTO content_removals (kind, target_id, subject_user, removed_by, reason, previous, batch_id, parent_id)
         VALUES ($1, $2, content_author($1, $2), $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(t.kind)
    .bind(t.target)
    .bind(p.user_id)
    .bind(t.reason)
    .bind(previous)
    .bind(t.batch)
    .bind(t.parent)
    .fetch_one(conn)
    .await?)
}

async fn remove_lyric(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    t: &Takedown<'_>,
) -> Result<Uuid, AppError> {
    let c = lyr::get_contribution(conn, t.target, true)
        .await?
        .ok_or(missing("contribution"))?;
    if c.status == "removed" {
        return Err(conflict("already_removed"));
    }
    lyr::lock_slot(conn, c.song_id, &c.kind, c.language_id, c.script_id).await?;
    let previous = json!({
        "status": c.status, "published_revision_id": c.published_revision_id,
        "is_primary": c.is_primary, "review_note": c.review_note,
    });
    let id = open(conn, p, t, previous.clone()).await?;
    legal::withdraw(conn, c.id, "removed", t.reason).await?;
    if c.published_revision_id.is_some() {
        outbox::enqueue(
            conn,
            "lyrics.unpublished",
            "contribution",
            c.id,
            json!({ "contribution_id": c.id, "song_id": c.song_id }),
        )
        .await?;
    }
    record(
        conn,
        p,
        meta,
        "contribution.removed",
        "contribution",
        c.id,
        Some(previous),
        Some(json!({ "status": "removed", "reason": t.reason, "removal_id": id })),
    )
    .await?;
    Ok(id)
}

async fn remove_comment(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    t: &Takedown<'_>,
) -> Result<Uuid, AppError> {
    let c = com::get_comment(conn, t.target, true)
        .await?
        .ok_or(missing("comment"))?;
    if c.status != "visible" {
        return Err(conflict("comment_not_visible"));
    }
    let id = open(conn, p, t, json!({})).await?;
    // The moderator is recorded so an appeal is decided by someone else.
    com::set_comment_status(conn, c.id, "hidden", Some(p.user_id)).await?;
    if t.penalise {
        let s = community::load_settings(conn).await?;
        com::add_reputation(
            conn,
            c.author_id,
            "comment_removed",
            s.points_for("comment_removed"),
            "comment",
            c.id,
        )
        .await?;
    }
    record(
        conn,
        p,
        meta,
        "comment.hidden",
        "comment",
        c.id,
        Some(json!({ "status": c.status })),
        Some(json!({ "status": "hidden", "note": t.reason, "removal_id": id })),
    )
    .await?;
    Ok(id)
}

/// Locks a song, artist or album and says whether it is hidden. `table` is a fixed name.
async fn lock_hidden(conn: &mut PgConnection, kind: &'static str, id: Uuid) -> Result<bool, AppError> {
    let table = match kind {
        "song" => "songs",
        "artist" => "artists",
        _ => "albums",
    };
    sqlx::query_scalar(&format!(
        "SELECT hidden_at IS NOT NULL FROM {table} WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(conn)
    .await?
    .ok_or(missing(kind))
}

/// Hidden records also leave the suggestions and the search index (and come back to them).
async fn reindex(conn: &mut PgConnection, kind: &str, id: Uuid) -> Result<(), AppError> {
    match kind {
        "song" => {
            sqlx::query("SELECT search_enqueue_song($1)")
                .bind(id)
                .execute(conn)
                .await?;
        }
        _ => {
            sqlx::query("SELECT search_keys_refresh($1, $2), search_enqueue($1, $2)")
                .bind(kind)
                .bind(id)
                .execute(conn)
                .await?;
        }
    }
    Ok(())
}

/// Takes down a song, artist or album. A song's lyrics come down with it; an artist is taken off the
/// songs that credit it and an album off its songs, remembered so a restore puts them back.
async fn remove_record(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    t: &Takedown<'_>,
) -> Result<Uuid, AppError> {
    if lock_hidden(conn, t.kind, t.target).await? {
        return Err(conflict("already_removed"));
    }
    let previous: Value = match t.kind {
        "artist" => {
            sqlx::query_scalar(
                "SELECT jsonb_build_object('credits', coalesce(jsonb_agg(jsonb_build_object(
                        'song_id', song_id, 'role', role, 'position', position)), '[]'::jsonb))
                 FROM song_credits WHERE artist_id = $1",
            )
            .bind(t.target)
            .fetch_one(&mut *conn)
            .await?
        }
        "album" => {
            sqlx::query_scalar(
                "SELECT jsonb_build_object('songs', coalesce(jsonb_agg(id), '[]'::jsonb))
                 FROM songs WHERE album_id = $1",
            )
            .bind(t.target)
            .fetch_one(&mut *conn)
            .await?
        }
        _ => json!({}),
    };
    let id = open(conn, p, t, previous.clone()).await?;
    match t.kind {
        "song" => {
            let lyrics: Vec<Uuid> = sqlx::query_scalar(
                "SELECT id FROM contributions WHERE song_id = $1 AND status IN ('pending', 'approved', 'published')
                 ORDER BY id",
            )
            .bind(t.target)
            .fetch_all(&mut *conn)
            .await?;
            for lyric in lyrics {
                let child = Takedown {
                    kind: "lyric",
                    target: lyric,
                    parent: Some(id),
                    ..*t
                };
                remove_lyric(conn, p, meta, &child).await?;
            }
            sqlx::query("UPDATE songs SET hidden_at = now(), version = version + 1, updated_at = now() WHERE id = $1")
                .bind(t.target)
                .execute(&mut *conn)
                .await?;
        }
        "artist" => {
            sqlx::query("DELETE FROM song_credits WHERE artist_id = $1")
                .bind(t.target)
                .execute(&mut *conn)
                .await?;
            sqlx::query(
                "UPDATE artists SET hidden_at = now(), version = version + 1, updated_at = now() WHERE id = $1",
            )
            .bind(t.target)
            .execute(&mut *conn)
            .await?;
        }
        _ => {
            sqlx::query("UPDATE songs SET album_id = NULL, updated_at = now() WHERE album_id = $1")
                .bind(t.target)
                .execute(&mut *conn)
                .await?;
            sqlx::query("UPDATE albums SET hidden_at = now(), version = version + 1, updated_at = now() WHERE id = $1")
                .bind(t.target)
                .execute(&mut *conn)
                .await?;
        }
    }
    reindex(conn, t.kind, t.target).await?;
    record(
        conn,
        p,
        meta,
        &format!("{}.hidden", t.kind),
        t.kind,
        t.target,
        Some(previous),
        Some(json!({ "reason": t.reason, "removal_id": id })),
    )
    .await?;
    Ok(id)
}

#[derive(sqlx::FromRow)]
struct Reviewed {
    state: String,
    verified_by: Option<Uuid>,
    verified_at: Option<DateTime<Utc>>,
    preferred: bool,
}

/// A picture, translated name or alternative name.
async fn remove_attachment(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    t: &Takedown<'_>,
) -> Result<Uuid, AppError> {
    let previous = if t.kind == "image" {
        let found: Option<(String, bool)> =
            sqlx::query_as("SELECT status, entity_id IS NOT NULL FROM entity_images WHERE id = $1 FOR UPDATE")
                .bind(t.target)
                .fetch_optional(&mut *conn)
                .await?;
        let (status, attached) = found.ok_or(missing("image"))?;
        match status.as_str() {
            "removed" => return Err(conflict("already_removed")),
            "approved" | "pending" if attached => {}
            _ => return Err(conflict("invalid_state_transition")),
        }
        json!({ "status": status })
    } else {
        let sql = if t.kind == "translation" {
            "SELECT verification_state AS state, verified_by, verified_at, is_preferred AS preferred
             FROM entity_localizations WHERE id = $1 FOR UPDATE"
        } else {
            "SELECT verification_state AS state, verified_by, verified_at, false AS preferred
             FROM entity_aliases WHERE id = $1 FOR UPDATE"
        };
        let r: Reviewed = sqlx::query_as(sql)
            .bind(t.target)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or(missing(t.kind))?;
        if r.state == "rejected" {
            return Err(conflict("already_removed"));
        }
        json!({ "state": r.state, "verified_by": r.verified_by, "verified_at": r.verified_at, "preferred": r.preferred })
    };
    let id = open(conn, p, t, previous.clone()).await?;
    match t.kind {
        "image" => {
            sqlx::query(
                "UPDATE entity_images SET status = 'removed', decided_by = $2, decided_at = now(), decision_note = $3
                 WHERE id = $1",
            )
            .bind(t.target)
            .bind(p.user_id)
            .bind(t.reason)
            .execute(&mut *conn)
            .await?;
        }
        "translation" => {
            sqlx::query(
                "UPDATE entity_localizations SET verification_state = 'rejected', is_preferred = false,
                        updated_at = now() WHERE id = $1",
            )
            .bind(t.target)
            .execute(&mut *conn)
            .await?;
        }
        _ => {
            sqlx::query("UPDATE entity_aliases SET verification_state = 'rejected' WHERE id = $1")
                .bind(t.target)
                .execute(&mut *conn)
                .await?;
        }
    }
    record(
        conn,
        p,
        meta,
        &format!("{}.removed", audit_target(t.kind)),
        audit_target(t.kind),
        t.target,
        Some(previous),
        Some(json!({ "reason": t.reason, "removal_id": id })),
    )
    .await?;
    Ok(id)
}

/// Takes one thing down inside the caller's transaction. The caller has checked who is asking.
pub(crate) async fn remove_in_tx(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    t: Takedown<'_>,
) -> Result<Uuid, AppError> {
    match t.kind {
        "lyric" => remove_lyric(conn, p, meta, &t).await,
        "comment" => remove_comment(conn, p, meta, &t).await,
        "song" | "artist" | "album" => remove_record(conn, p, meta, &t).await,
        _ => remove_attachment(conn, p, meta, &t).await,
    }
}

#[derive(Debug, sqlx::FromRow)]
struct Open {
    kind: String,
    target_id: Uuid,
    previous: Value,
    restored: bool,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn uuid(v: &Value, key: &str) -> Option<Uuid> {
    text(v, key).and_then(|s| s.parse().ok())
}

async fn restore_lyric(conn: &mut PgConnection, id: Uuid, previous: &Value) -> Result<(), AppError> {
    let c = lyr::get_contribution(conn, id, true)
        .await?
        .ok_or(missing("contribution"))?;
    if c.status != "removed" {
        return Err(conflict("changed_since"));
    }
    if infrastructure::catalogue::is_hidden(conn, "song", c.song_id).await? {
        return Err(conflict("song_hidden"));
    }
    lyr::lock_slot(conn, c.song_id, &c.kind, c.language_id, c.script_id).await?;
    let status = text(previous, "status").unwrap_or("pending").to_owned();
    let published = uuid(previous, "published_revision_id");
    // The slot keeps exactly one primary: this takes the place back only if nobody holds it.
    let primary = published.is_some()
        && lyr::slot_primary(conn, c.song_id, &c.kind, c.language_id, c.script_id)
            .await?
            .is_none();
    sqlx::query(
        "UPDATE contributions SET status = $2, published_revision_id = $3, is_primary = $4, review_note = $5,
                updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&status)
    .bind(published)
    .bind(primary)
    .bind(text(previous, "review_note"))
    .execute(&mut *conn)
    .await?;
    if let Some(revision) = published {
        outbox::enqueue(
            conn,
            "lyrics.published",
            "contribution",
            id,
            json!({ "contribution_id": id, "revision_id": revision, "song_id": c.song_id, "primary": primary }),
        )
        .await?;
    }
    Ok(())
}

async fn restore_comment(conn: &mut PgConnection, id: Uuid) -> Result<(), AppError> {
    let c = com::get_comment(conn, id, true).await?.ok_or(missing("comment"))?;
    if c.status != "hidden" {
        return Err(conflict("changed_since"));
    }
    com::set_comment_status(conn, c.id, "visible", None).await?;
    com::reverse_penalties(conn, c.author_id, "comment", c.id).await?;
    Ok(())
}

async fn restore_record(
    conn: &mut PgConnection,
    kind: &'static str,
    id: Uuid,
    previous: &Value,
) -> Result<(), AppError> {
    if !lock_hidden(conn, kind, id).await? {
        return Err(conflict("changed_since"));
    }
    match kind {
        "song" => {
            let merged: bool = sqlx::query_scalar("SELECT merged_into_id IS NOT NULL FROM songs WHERE id = $1")
                .bind(id)
                .fetch_one(&mut *conn)
                .await?;
            if merged {
                return Err(conflict("merged"));
            }
            sqlx::query("UPDATE songs SET hidden_at = NULL, version = version + 1, updated_at = now() WHERE id = $1")
                .bind(id)
                .execute(&mut *conn)
                .await?;
        }
        "artist" => {
            sqlx::query("UPDATE artists SET hidden_at = NULL, version = version + 1, updated_at = now() WHERE id = $1")
                .bind(id)
                .execute(&mut *conn)
                .await?;
            // A song merged since takes the credit to the song that survived.
            sqlx::query(
                "INSERT INTO song_credits (song_id, artist_id, role, position)
                 SELECT coalesce(s.merged_into_id, s.id), $1, x.role, x.position
                 FROM jsonb_to_recordset($2->'credits') AS x(song_id uuid, role text, position integer)
                 JOIN songs s ON s.id = x.song_id
                 ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(previous)
            .execute(&mut *conn)
            .await?;
        }
        _ => {
            sqlx::query("UPDATE albums SET hidden_at = NULL, version = version + 1, updated_at = now() WHERE id = $1")
                .bind(id)
                .execute(&mut *conn)
                .await?;
            sqlx::query(
                "UPDATE songs SET album_id = $1, updated_at = now()
                 WHERE album_id IS NULL AND id IN (SELECT x::uuid FROM jsonb_array_elements_text($2->'songs') x)",
            )
            .bind(id)
            .bind(previous)
            .execute(&mut *conn)
            .await?;
        }
    }
    reindex(conn, kind, id).await
}

async fn restore_attachment(
    conn: &mut PgConnection,
    p: &Principal,
    kind: &str,
    id: Uuid,
    previous: &Value,
) -> Result<(), AppError> {
    if kind == "image" {
        let found: Option<(String, String, Uuid, Uuid)> = sqlx::query_as(
            "SELECT status, entity_type, entity_id, created_by FROM entity_images WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
        let (status, entity_type, entity, owner) = found.ok_or(missing("image"))?;
        if status != "removed" {
            return Err(conflict("changed_since"));
        }
        let back = text(previous, "status").unwrap_or("pending");
        // The record must still exist, and nothing newer may hold the picture's place.
        let (exists, taken): (bool, bool) = sqlx::query_as(
            "SELECT localization_entity_exists($1, $2),
                    EXISTS (SELECT 1 FROM entity_images WHERE entity_type = $1 AND entity_id = $2 AND status = $3
                              AND ($3 = 'approved' OR created_by = $4))",
        )
        .bind(&entity_type)
        .bind(entity)
        .bind(back)
        .bind(owner)
        .fetch_one(&mut *conn)
        .await?;
        if !exists {
            return Err(conflict("changed_since"));
        }
        if taken {
            return Err(conflict("replaced"));
        }
        sqlx::query(
            "UPDATE entity_images SET status = $2, decision_note = NULL,
                    decided_by = CASE WHEN $2 = 'approved' THEN $3 END,
                    decided_at = CASE WHEN $2 = 'approved' THEN now() END WHERE id = $1",
        )
        .bind(id)
        .bind(back)
        .bind(p.user_id)
        .execute(&mut *conn)
        .await?;
        return Ok(());
    }
    let translation = kind == "translation";
    let table = if translation {
        "entity_localizations"
    } else {
        "entity_aliases"
    };
    let state: String = sqlx::query_scalar(&format!(
        "SELECT verification_state FROM {table} WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(missing(if translation { "translation" } else { "alias" }))?;
    if state != "rejected" {
        return Err(conflict("changed_since"));
    }
    let preferred = if translation {
        ", updated_at = now(), is_preferred = $5 AND NOT EXISTS (
              SELECT 1 FROM entity_localizations k WHERE k.is_preferred AND k.entity_type = t.entity_type
                AND k.entity_id = t.entity_id AND k.language_id = t.language_id)"
    } else {
        ""
    };
    let sql = format!(
        "UPDATE {table} t SET verification_state = $2, verified_by = $3, verified_at = $4{preferred} WHERE id = $1"
    );
    let verified_at: Option<DateTime<Utc>> = text(previous, "verified_at").and_then(|s| s.parse().ok());
    let mut q = sqlx::query(&sql)
        .bind(id)
        .bind(text(previous, "state").unwrap_or("pending"))
        .bind(uuid(previous, "verified_by"))
        .bind(verified_at);
    if translation {
        q = q.bind(previous.get("preferred").and_then(Value::as_bool).unwrap_or(false));
    }
    q.execute(conn).await?;
    Ok(())
}

/// Puts one removal back inside the caller's transaction. The caller has checked who is asking.
pub(crate) async fn restore_in_tx(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    removal: Uuid,
) -> Result<(), AppError> {
    let r: Open = sqlx::query_as(
        "SELECT kind, target_id, previous, restored_at IS NOT NULL AS restored
         FROM content_removals WHERE id = $1 FOR UPDATE",
    )
    .bind(removal)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(missing("removal"))?;
    if r.restored {
        return Err(conflict("already_restored"));
    }
    let kind = kind_of(&r.kind)?;
    match kind {
        "lyric" => restore_lyric(conn, r.target_id, &r.previous).await?,
        "comment" => restore_comment(conn, r.target_id).await?,
        "song" | "artist" | "album" => restore_record(conn, kind, r.target_id, &r.previous).await?,
        _ => restore_attachment(conn, p, kind, r.target_id, &r.previous).await?,
    }
    close(conn, p, removal).await?;
    // The lyrics that came down with a song come back with it.
    let children: Vec<(Uuid, Uuid, Value)> = sqlx::query_as(
        "SELECT id, target_id, previous FROM content_removals WHERE parent_id = $1 AND restored_at IS NULL
         ORDER BY removed_at, id FOR UPDATE",
    )
    .bind(removal)
    .fetch_all(&mut *conn)
    .await?;
    for (child, target, previous) in children {
        restore_lyric(conn, target, &previous).await?;
        close(conn, p, child).await?;
    }
    record(
        conn,
        p,
        meta,
        &format!("{}.removal_undone", audit_target(kind)),
        audit_target(kind),
        r.target_id,
        None,
        Some(json!({ "removal_id": removal })),
    )
    .await
}

async fn close(conn: &mut PgConnection, p: &Principal, removal: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE content_removals SET restored_at = now(), restored_by = $2 WHERE id = $1")
        .bind(removal)
        .bind(p.user_id)
        .execute(conn)
        .await?;
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Removal {
    pub id: Uuid,
    pub kind: String,
    pub target_id: Uuid,
    pub subject_user: Option<Uuid>,
    pub subject_name: Option<String>,
    pub removed_by: Uuid,
    pub removed_by_name: String,
    pub reason: String,
    /// Set when it was removed while disabling an account.
    pub batch_id: Option<Uuid>,
    pub removed_at: DateTime<Utc>,
    pub restored_at: Option<DateTime<Utc>>,
    pub restored_by_name: Option<String>,
    pub label: Option<String>,
    pub context: Option<String>,
    pub song_id: Option<Uuid>,
}

const REMOVAL: &str = "SELECT x.id, x.kind, x.target_id, x.subject_user,
        (SELECT display_name FROM users WHERE id = x.subject_user) AS subject_name, x.removed_by,
        (SELECT display_name FROM users WHERE id = x.removed_by) AS removed_by_name, x.reason, x.batch_id,
        x.removed_at, x.restored_at, (SELECT display_name FROM users WHERE id = x.restored_by) AS restored_by_name,
        content_label(x.kind, x.target_id) AS label, content_context(x.kind, x.target_id) AS context,
        content_song(x.kind, x.target_id) AS song_id
    FROM content_removals x";

async fn one(conn: &mut PgConnection, id: Uuid) -> Result<Removal, AppError> {
    sqlx::query_as(&format!("{REMOVAL} WHERE x.id = $1"))
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or(missing("removal"))
}

pub async fn remove(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    kind: &str,
    target: Uuid,
    why: &str,
) -> Result<Removal, AppError> {
    community::moderator(app, p, meta, "content.remove", "removal", Some(target)).await?;
    let kind = kind_of(kind)?;
    let why = reason(why)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let id = remove_in_tx(
        &mut tx,
        p,
        meta,
        Takedown {
            kind,
            target,
            reason: &why,
            batch: None,
            parent: None,
            penalise: true,
        },
    )
    .await?;
    let row = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn restore(app: &App, p: &Principal, meta: &RequestMeta, id: Uuid) -> Result<Removal, AppError> {
    community::moderator(app, p, meta, "content.restore", "removal", Some(id)).await?;
    let mut tx = AppTx::begin(&app.pool).await?;
    restore_in_tx(&mut tx, p, meta, id).await?;
    let row = one(&mut tx, id).await?;
    tx.commit().await?;
    Ok(row)
}

#[derive(Debug, Clone, Default)]
pub struct RemovalFilter {
    /// `removed` (still down, the default), `restored` or `all`.
    pub state: Option<String>,
    pub kind: Option<String>,
    /// Content made by this account.
    pub user_id: Option<Uuid>,
}

/// Newest first. Lyrics that came down with their song are part of the song's entry.
pub async fn list(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    f: RemovalFilter,
    cursor: Option<&str>,
    limit: Option<i64>,
) -> Result<Page<Removal>, AppError> {
    community::moderator(app, p, meta, "content.removals", "removal", None).await?;
    let restored = match f.state.as_deref().unwrap_or("removed") {
        "removed" => Some(false),
        "restored" => Some(true),
        "all" => None,
        _ => return Err(DomainError::invalid("state", "invalid_choice").into()),
    };
    let kind = f.kind.as_deref().map(kind_of).transpose()?;
    let limit = pagination::limit(limit)?;
    let after = crate::catalogue::after(cursor)?;
    let mut conn = app.pool.acquire().await?;
    let rows: Vec<Removal> = sqlx::query_as(&format!(
        "{REMOVAL} WHERE x.parent_id IS NULL
           AND ($1::bool IS NULL OR (x.restored_at IS NOT NULL) = $1)
           AND ($2::text IS NULL OR x.kind = $2)
           AND ($3::uuid IS NULL OR x.subject_user = $3)
           AND ($4::timestamptz IS NULL OR (x.removed_at, x.id) < ($4, $5))
         ORDER BY x.removed_at DESC, x.id DESC LIMIT $6"
    ))
    .bind(restored)
    .bind(kind)
    .bind(f.user_id)
    .bind(after.map(|a| a.0))
    .bind(after.map(|a| a.1))
    .bind(limit + 1)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Page::from_overfetch(rows, limit, |r| Cursor {
        ts: r.removed_at,
        id: r.id,
    }))
}
