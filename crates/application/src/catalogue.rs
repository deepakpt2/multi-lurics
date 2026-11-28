//! Catalogue use cases for artists and albums, and the helpers every catalogue write shares. Songs are in
//! [`crate::songs`].
//!
//! Every write runs in one transaction that locks the row, checks authorization and `expected_version`,
//! validates the full resulting state, writes, and audits. Database constraints back up each rule, so a
//! lost race surfaces as a typed conflict, never as bad data.

use crate::localization::{self as loc, Listed, Names};
use crate::pagination::{self, Cursor, Page};
use crate::{authz, App, AppError, RequestMeta};
use domain::catalogue::{self as dc, AlbumKind, ArtistKind};
use domain::localization::EntityType;
use domain::{Principal, Role, Violations};
use infrastructure::audit::{self, AuditEntry};
use infrastructure::catalogue::{self as repo, *};
use infrastructure::AppTx;
use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

pub(crate) const DETAIL_CAP: i64 = 100;
const ALBUM_SONGS_CAP: i64 = 999;

// ---------- inputs ----------

/// For PATCH: `None` = leave unchanged. Nullable fields use `Option<Option<_>>` (`Some(None)` clears).
#[derive(Debug, Clone, Default)]
pub struct ArtistInput {
    pub name: Option<String>,
    pub kind: Option<String>,
    pub disambiguation: Option<Option<String>>,
}

#[derive(Debug, Clone, Default)]
pub struct AlbumInput {
    pub title: Option<String>,
    pub kind: Option<String>,
    pub release_year: Option<Option<i32>>,
}

// ---------- views ----------

pub struct ArtistDetail {
    pub artist: ArtistRow,
    pub credits: Vec<ArtistCreditRow>,
    pub names: Names,
}

pub struct AlbumDetail {
    pub album: AlbumRow,
    pub songs: Vec<AlbumSongRow>,
    pub names: Names,
}

pub(crate) type Ref = (EntityType, Uuid, String);

/// Every read path resolves display through this one call.
pub(crate) async fn resolve_names(
    conn: &mut PgConnection,
    lang: Option<&str>,
    refs: &[Ref],
) -> Result<Names, AppError> {
    let req = loc::resolve_requested(conn, lang).await?;
    loc::names(conn, &req, refs).await
}

// ---------- shared helpers ----------

pub(crate) fn not_found(entity: &'static str) -> AppError {
    AppError::NotFound { entity }
}

pub(crate) fn check_version(expected: Option<i32>, current: i32) -> Result<(), AppError> {
    match expected {
        None => Err(domain::DomainError::invalid("expected_version", "required").into()),
        Some(v) if v == current => Ok(()),
        Some(_) => Err(AppError::StaleVersion {
            current_version: current,
        }),
    }
}

/// Turns constraint violations that escaped the pre-checks (lost races) into typed conflicts.
pub(crate) fn settle<T>(r: Result<T, AppError>) -> Result<T, AppError> {
    let Err(AppError::Internal(e)) = r else { return r };
    let Some(v) = e.downcast_ref::<sqlx::Error>().and_then(repo::violation) else {
        return Err(AppError::Internal(e));
    };
    Err(match v {
        DbViolation::Unique(c) if c == "localizations_slot_key" => AppError::Taken {
            code: "localization_slot_taken",
            existing_id: None,
        },
        DbViolation::Unique(c) if c == "localizations_preferred_key" => AppError::Taken {
            code: "preferred_slot_taken",
            existing_id: None,
        },
        DbViolation::Unique(c) if c == "contributions_primary_key" => AppError::Taken {
            code: "primary_slot_taken",
            existing_id: None,
        },
        DbViolation::Unique(c) if c == "entity_proposals_pending_key" => AppError::Taken {
            code: "proposal_pending",
            existing_id: None,
        },
        DbViolation::Unique(c) if c == "reports_open_key" => AppError::Taken {
            code: "report_exists",
            existing_id: None,
        },
        DbViolation::Unique(c) if c == "appeals_open_key" => AppError::Taken {
            code: "appeal_pending",
            existing_id: None,
        },
        DbViolation::Unique(c) if c == "takedown_appeals_open_key" => AppError::Taken {
            code: "appeal_pending",
            existing_id: None,
        },
        DbViolation::Unique(c) if c == "aliases_key" => AppError::Taken {
            code: "alias_exists",
            existing_id: None,
        },
        DbViolation::Unique(_) => AppError::Conflict {
            code: "concurrent_update",
            current_revision_id: None,
        },
        DbViolation::ForeignKey(_) => AppError::Conflict {
            code: "referential_conflict",
            current_revision_id: None,
        },
        DbViolation::Concurrency => AppError::Conflict {
            code: "concurrent_update",
            current_revision_id: None,
        },
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn record(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    action: &str,
    target_type: &str,
    id: Uuid,
    before: Option<Value>,
    after: Option<Value>,
) -> Result<(), AppError> {
    audit::record(
        conn,
        AuditEntry {
            actor_id: Some(p.user_id),
            request_id: meta.request_id.as_deref(),
            before,
            after,
            ..AuditEntry::new(action, target_type, Some(id))
        },
    )
    .await?;
    Ok(())
}

pub(crate) fn snapshot<T: Serialize>(v: &T) -> Option<Value> {
    serde_json::to_value(v).ok()
}

fn parse_kind<K: Copy>(v: &mut Violations, raw: &str, parse: fn(&str) -> Option<K>) -> Option<K> {
    let k = parse(raw);
    if k.is_none() {
        v.push(
            "kind",
            if raw.trim().is_empty() {
                "required"
            } else {
                "invalid_choice"
            },
        );
    }
    k
}

pub(crate) fn page<T>(rows: Vec<T>, limit: i64, key: impl Fn(&T) -> Cursor) -> Page<T> {
    Page::from_overfetch(rows, limit, key)
}

pub(crate) fn after(cursor: Option<&str>) -> Result<Option<(chrono::DateTime<chrono::Utc>, Uuid)>, AppError> {
    Ok(cursor.map(Cursor::decode).transpose()?.map(|c| (c.ts, c.id)))
}

/// A record that was taken down is restored before anyone changes it.
pub(crate) async fn refuse_hidden(conn: &mut PgConnection, kind: &'static str, id: Uuid) -> Result<(), AppError> {
    if repo::is_hidden(conn, kind, id).await? {
        return Err(AppError::Conflict {
            code: "removed",
            current_revision_id: None,
        });
    }
    Ok(())
}

// ---------- filling in what is missing ----------

/// Each rule below says: nothing that already has a value changes. A blank field may be filled; a filled
/// one is left alone (changing it is for the record's creator and moderators).
pub(crate) fn fillable<T: PartialEq>(cur: &Option<T>, new: &Option<T>) -> bool {
    cur.is_none() || cur == new
}

fn fills_artist(cur: &ArtistData, new: &ArtistData) -> bool {
    new.name == cur.name && new.kind == cur.kind && fillable(&cur.disambiguation, &new.disambiguation)
}

fn fills_album(cur: &AlbumData, new: &AlbumData) -> bool {
    new.title == cur.title && new.kind == cur.kind && fillable(&cur.release_year, &new.release_year)
}

// ---------- artists ----------

fn artist_data(v: &mut Violations, i: ArtistInput, base: Option<ArtistData>) -> Option<ArtistData> {
    let b = base.unwrap_or(ArtistData {
        name: String::new(),
        kind: String::new(),
        disambiguation: None,
    });
    let name = v.check(dc::title("name", &i.name.unwrap_or(b.name)));
    let kind = parse_kind(v, &i.kind.unwrap_or(b.kind), ArtistKind::parse);
    let disambiguation = v.check(dc::optional_note(
        "disambiguation",
        i.disambiguation.unwrap_or(b.disambiguation).as_deref(),
    ));
    Some(ArtistData {
        name: name?,
        kind: kind?.as_str().to_owned(),
        disambiguation: disambiguation?,
    })
}

pub async fn create_artist(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    i: ArtistInput,
) -> Result<ArtistDetail, AppError> {
    let id = settle(
        async {
            let mut v = Violations::default();
            let d = artist_data(&mut v, i, None);
            v.finish()?;
            let d = d.expect("valid when no violations");
            let mut tx = AppTx::begin(&app.pool).await?;
            let row = repo::insert_artist(&mut tx, &d, p.user_id).await?;
            record(
                &mut tx,
                p,
                meta,
                "artist.created",
                "artist",
                row.id,
                None,
                snapshot(&row),
            )
            .await?;
            tx.commit().await?;
            Ok(row.id)
        }
        .await,
    )?;
    get_artist(app, Some(p), id, None).await
}

pub async fn update_artist(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: Option<i32>,
    i: ArtistInput,
) -> Result<ArtistDetail, AppError> {
    settle(
        async {
            let mut tx = AppTx::begin(&app.pool).await?;
            let cur = repo::get_artist(&mut tx, id, true).await?.ok_or(not_found("artist"))?;
            refuse_hidden(&mut tx, "artist", id).await?;
            let editor = authz::is_editor(p, cur.created_by);
            check_version(expected_version, cur.version)?;
            let mut v = Violations::default();
            let d = artist_data(&mut v, i, Some(cur.data()));
            v.finish()?;
            let d = d.expect("valid when no violations");
            if !editor && !fills_artist(&cur.data(), &d) {
                return Err(AppError::Forbidden);
            }
            if d != cur.data() {
                let row = repo::update_artist(&mut tx, id, &d).await?;
                record(
                    &mut tx,
                    p,
                    meta,
                    "artist.updated",
                    "artist",
                    id,
                    snapshot(&cur),
                    snapshot(&row),
                )
                .await?;
            }
            tx.commit().await?;
            Ok(())
        }
        .await,
    )?;
    get_artist(app, Some(p), id, None).await
}

pub(crate) fn viewer(p: Option<&Principal>) -> Viewer {
    Viewer {
        user: p.map(|p| p.user_id),
        moderator: p.is_some_and(|p| p.has_role(Role::Moderator)),
    }
}

pub async fn get_artist(
    app: &App,
    p: Option<&Principal>,
    id: Uuid,
    lang: Option<&str>,
) -> Result<ArtistDetail, AppError> {
    let mut conn = app.pool.acquire().await?;
    let artist = repo::get_artist(&mut conn, id, false)
        .await?
        .ok_or(not_found("artist"))?;
    let seen = viewer(p);
    if !seen.moderator && repo::is_hidden(&mut conn, "artist", id).await? {
        return Err(not_found("artist"));
    }
    let credits = repo::artist_credits(&mut conn, id, seen, DETAIL_CAP).await?;
    let mut refs: Vec<Ref> = vec![(EntityType::Artist, id, artist.name.clone())];
    for c in &credits {
        refs.push((EntityType::Song, c.song_id, c.title.clone()));
        refs.push((EntityType::CreditRole, c.role_id, c.role_label.clone()));
    }
    let names = resolve_names(&mut conn, lang, &refs).await?;
    Ok(ArtistDetail { artist, credits, names })
}

pub async fn list_artists(
    app: &App,
    p: Option<&Principal>,
    mut f: ArtistFilter,
    cursor: Option<&str>,
    limit: Option<i64>,
    lang: Option<&str>,
) -> Result<Listed<ArtistRow>, AppError> {
    let limit = pagination::limit(limit)?;
    let after = after(cursor)?;
    let mut v = Violations::default();
    if let Some(k) = &f.kind {
        parse_kind(&mut v, k, ArtistKind::parse);
    }
    v.finish()?;
    let mut conn = app.pool.acquire().await?;
    f.viewer = viewer(p);
    let rows = repo::list_artists(&mut conn, &f, after, limit + 1).await?;
    let page = page(rows, limit, |r| Cursor {
        ts: r.created_at,
        id: r.id,
    });
    let refs: Vec<Ref> = page
        .items
        .iter()
        .map(|r| (EntityType::Artist, r.id, r.name.clone()))
        .collect();
    let names = resolve_names(&mut conn, lang, &refs).await?;
    Ok(Listed { page, names })
}

// ---------- albums ----------

fn album_data(v: &mut Violations, i: &AlbumInput, base: Option<AlbumData>) -> Option<AlbumData> {
    let b = base.unwrap_or(AlbumData {
        title: String::new(),
        kind: String::new(),
        release_year: None,
    });
    let title = v.check(dc::title("title", i.title.as_deref().unwrap_or(&b.title)));
    let kind = parse_kind(v, i.kind.as_deref().unwrap_or(&b.kind), AlbumKind::parse);
    let year = v.check(dc::year(
        "release_year",
        i.release_year.unwrap_or(b.release_year.map(i32::from)),
    ));
    Some(AlbumData {
        title: title?,
        kind: kind?.as_str().to_owned(),
        release_year: year?,
    })
}

/// Creates an album inside the caller's transaction (the song form does, for an album not yet there).
pub(crate) async fn create_album_in_tx(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    i: AlbumInput,
) -> Result<Uuid, AppError> {
    let mut v = Violations::default();
    let d = album_data(&mut v, &i, None);
    v.finish()?;
    let d = d.expect("valid when no violations");
    let row = repo::insert_album(conn, &d, p.user_id).await?;
    record(conn, p, meta, "album.created", "album", row.id, None, snapshot(&row)).await?;
    Ok(row.id)
}

pub async fn create_album(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    i: AlbumInput,
) -> Result<AlbumDetail, AppError> {
    let id = settle(
        async {
            let mut tx = AppTx::begin(&app.pool).await?;
            let id = create_album_in_tx(&mut tx, p, meta, i).await?;
            tx.commit().await?;
            Ok(id)
        }
        .await,
    )?;
    get_album(app, Some(p), id, None).await
}

pub async fn update_album(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: Option<i32>,
    i: AlbumInput,
) -> Result<AlbumDetail, AppError> {
    settle(
        async {
            let mut tx = AppTx::begin(&app.pool).await?;
            let cur = repo::get_album(&mut tx, id, true).await?.ok_or(not_found("album"))?;
            refuse_hidden(&mut tx, "album", id).await?;
            let editor = authz::is_editor(p, cur.created_by);
            check_version(expected_version, cur.version)?;
            let mut v = Violations::default();
            let d = album_data(&mut v, &i, Some(cur.data()));
            v.finish()?;
            let d = d.expect("valid when no violations");
            if !editor && !fills_album(&cur.data(), &d) {
                return Err(AppError::Forbidden);
            }
            if d == cur.data() {
                return Ok(());
            }
            let row = repo::update_album(&mut tx, id, &d).await?;
            record(
                &mut tx,
                p,
                meta,
                "album.updated",
                "album",
                id,
                snapshot(&cur),
                snapshot(&row),
            )
            .await?;
            tx.commit().await?;
            Ok(())
        }
        .await,
    )?;
    get_album(app, Some(p), id, None).await
}

pub async fn get_album(
    app: &App,
    p: Option<&Principal>,
    id: Uuid,
    lang: Option<&str>,
) -> Result<AlbumDetail, AppError> {
    let mut conn = app.pool.acquire().await?;
    let album = repo::get_album(&mut conn, id, false).await?.ok_or(not_found("album"))?;
    let seen = viewer(p);
    if !seen.moderator && repo::is_hidden(&mut conn, "album", id).await? {
        return Err(not_found("album"));
    }
    let songs = repo::album_songs(&mut conn, id, seen, ALBUM_SONGS_CAP).await?;
    let mut refs: Vec<Ref> = vec![(EntityType::Album, id, album.title.clone())];
    refs.extend(songs.iter().map(|s| (EntityType::Song, s.id, s.title.clone())));
    let names = resolve_names(&mut conn, lang, &refs).await?;
    Ok(AlbumDetail { album, songs, names })
}

pub async fn list_albums(
    app: &App,
    p: Option<&Principal>,
    mut f: AlbumFilter,
    cursor: Option<&str>,
    limit: Option<i64>,
    lang: Option<&str>,
) -> Result<Listed<AlbumRow>, AppError> {
    let limit = pagination::limit(limit)?;
    let after = after(cursor)?;
    let mut v = Violations::default();
    if let Some(k) = &f.kind {
        parse_kind(&mut v, k, AlbumKind::parse);
    }
    v.finish()?;
    let mut conn = app.pool.acquire().await?;
    f.viewer = viewer(p);
    let rows = repo::list_albums(&mut conn, &f, after, limit + 1).await?;
    let page = page(rows, limit, |r| Cursor {
        ts: r.created_at,
        id: r.id,
    });
    let refs: Vec<Ref> = page
        .items
        .iter()
        .map(|r| (EntityType::Album, r.id, r.title.clone()))
        .collect();
    let names = resolve_names(&mut conn, lang, &refs).await?;
    Ok(Listed { page, names })
}
