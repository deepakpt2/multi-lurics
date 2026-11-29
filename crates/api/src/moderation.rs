//! Moderation tools: taking content down and restoring it, queue counts, merging duplicate songs and
//! renaming ragas, deities and tags. Never cached.

use crate::extract::{Admin, ApiJson, ApiPath, ApiQuery, Meta, Moderator, RequireRole, RequireUser};
use crate::problem::{ApiResult, Problem};
use application::moderation as uc;
use application::removals::{self, RemovalFilter};
use application::App;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

// ---------- removals ----------

/// Content that was taken down. Nothing is deleted: a removal can be restored.
#[derive(Serialize, ToSchema)]
pub struct Removal {
    pub id: Uuid,
    /// `song`, `artist`, `album`, `lyric`, `comment`, `image`, `translation` or `alias`.
    pub kind: String,
    pub target_id: Uuid,
    /// Who made the content.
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
    /// The words that identify the content.
    pub label: Option<String>,
    /// What it belongs to: a song's name, a record's name.
    pub context: Option<String>,
    pub song_id: Option<Uuid>,
}

impl From<removals::Removal> for Removal {
    fn from(r: removals::Removal) -> Self {
        Self {
            id: r.id,
            kind: r.kind,
            target_id: r.target_id,
            subject_user: r.subject_user,
            subject_name: r.subject_name,
            removed_by: r.removed_by,
            removed_by_name: r.removed_by_name,
            reason: r.reason,
            batch_id: r.batch_id,
            removed_at: r.removed_at,
            restored_at: r.restored_at,
            restored_by_name: r.restored_by_name,
            label: r.label,
            context: r.context,
            song_id: r.song_id,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct RemovalPage {
    pub items: Vec<Removal>,
    pub next_cursor: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct RemovalCreate {
    /// `song`, `artist`, `album`, `lyric`, `comment`, `image`, `translation` or `alias`.
    pub kind: String,
    pub target_id: Uuid,
    pub reason: String,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RemovalQuery {
    /// `removed` (default), `restored` or `all`.
    pub state: Option<String>,
    pub kind: Option<String>,
    /// Content made by this account.
    pub user_id: Option<Uuid>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[utoipa::path(post, path = "/api/v1/moderation/removals", tag = "moderation", operation_id = "removals_create",
    request_body = RemovalCreate, security(("session" = [])), responses(
    (status = 201, body = Removal, description = "Taken down"),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json", description = "Refusals are audited"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`already_removed`, `comment_not_visible` or `invalid_state_transition`"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn create_removal(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiJson(b): ApiJson<RemovalCreate>,
) -> ApiResult<(StatusCode, Json<Removal>)> {
    let r = removals::remove(&app, &p, &meta, &b.kind, b.target_id, &b.reason).await?;
    Ok((StatusCode::CREATED, Json(r.into())))
}

#[utoipa::path(get, path = "/api/v1/moderation/removals", tag = "moderation", operation_id = "removals_list",
    params(RemovalQuery), security(("session" = [])), responses(
    (status = 200, body = RemovalPage, description = "Newest first"),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json", description = "Refusals are audited"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn list_removals(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiQuery(q): ApiQuery<RemovalQuery>,
) -> ApiResult<Json<RemovalPage>> {
    let filter = RemovalFilter {
        state: q.state,
        kind: q.kind,
        user_id: q.user_id,
    };
    let page = removals::list(&app, &p, &meta, filter, q.cursor.as_deref(), q.limit).await?;
    Ok(Json(RemovalPage {
        items: page.items.into_iter().map(Into::into).collect(),
        next_cursor: page.next_cursor,
    }))
}

#[utoipa::path(post, path = "/api/v1/moderation/removals/{id}/restore", tag = "moderation", operation_id = "removals_restore",
    params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 200, body = Removal, description = "Restored"),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json", description = "Refusals are audited"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`already_restored`, `song_hidden`, `replaced`, `merged` or `changed_since`")))]
pub async fn restore_removal(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<Removal>> {
    Ok(Json(removals::restore(&app, &p, &meta, id).await?.into()))
}

// ---------- queue counts ----------

/// Open items per queue.
#[derive(Serialize, ToSchema)]
pub struct ModerationSummary {
    pub lyrics: i64,
    pub corrections: i64,
    pub reports: i64,
    pub appeals: i64,
    pub images: i64,
    pub proposals: i64,
    pub translations: i64,
    pub aliases: i64,
    pub legal_notices: i64,
    /// Zero unless the caller is an administrator.
    pub legal_appeals: i64,
    /// Library chapter text waiting for review.
    pub library: i64,
    /// Links from songs to Library passages that no longer lead where they did.
    pub library_links: i64,
}

#[utoipa::path(get, path = "/api/v1/moderation/summary", tag = "moderation", operation_id = "moderation_summary",
    security(("session" = [])), responses(
    (status = 200, body = ModerationSummary),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn summary(
    State(app): State<App>,
    RequireRole(p, ..): RequireRole<Moderator>,
) -> ApiResult<Json<ModerationSummary>> {
    let s = uc::summary(&app, &p).await?;
    Ok(Json(ModerationSummary {
        lyrics: s.lyrics,
        corrections: s.corrections,
        reports: s.reports,
        appeals: s.appeals,
        images: s.images,
        proposals: s.proposals,
        translations: s.translations,
        aliases: s.aliases,
        legal_notices: s.legal_notices,
        legal_appeals: s.legal_appeals,
        library: s.library,
        library_links: s.library_links,
    }))
}

// ---------- duplicate songs ----------

#[derive(Deserialize, ToSchema)]
pub struct SongMergeCreate {
    /// The duplicate that goes away.
    pub from_id: Uuid,
    /// The song that stays.
    pub into_id: Uuid,
    pub expected_from_version: Option<i32>,
    pub expected_into_version: Option<i32>,
    pub note: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct SongMergeResult {
    pub from_id: Uuid,
    pub into_id: Uuid,
    /// Lyrics that moved to the surviving song.
    pub lyrics: i64,
}

#[utoipa::path(post, path = "/api/v1/moderation/song-merges", tag = "moderation", operation_id = "song_merge",
    request_body = SongMergeCreate, security(("session" = [])), responses(
    (status = 200, body = SongMergeResult, description = "Merged; it cannot be undone"),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`version_conflict` or `removed`"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn merge_songs(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Admin>,
    ApiJson(b): ApiJson<SongMergeCreate>,
) -> ApiResult<Json<SongMergeResult>> {
    let r = uc::merge_songs(
        &app,
        &p,
        &meta,
        uc::SongMerge {
            from_id: b.from_id,
            into_id: b.into_id,
            expected_from_version: b.expected_from_version,
            expected_into_version: b.expected_into_version,
            note: b.note,
        },
    )
    .await?;
    Ok(Json(SongMergeResult {
        from_id: r.from_id,
        into_id: r.into_id,
        lyrics: r.lyrics,
    }))
}

// ---------- ragas, deities and tags ----------

#[derive(Serialize, ToSchema)]
pub struct Term {
    pub id: Uuid,
    pub name: String,
    /// Needed to rename or merge it.
    pub version: i32,
    /// Songs using it.
    pub songs: i64,
}

impl From<uc::Term> for Term {
    fn from(t: uc::Term) -> Self {
        Self {
            id: t.id,
            name: t.name,
            version: t.version,
            songs: t.songs,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct TermList {
    pub items: Vec<Term>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TermQuery {
    /// Names containing this.
    pub q: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct TermRename {
    pub name: String,
    pub expected_version: Option<i32>,
}

#[utoipa::path(get, path = "/api/v1/moderation/terms/{kind}", tag = "moderation", operation_id = "terms_list",
    params(("kind" = String, Path, description = "`raga`, `deity` or `tag`"), TermQuery), security(("session" = [])), responses(
    (status = 200, body = TermList, description = "Up to 100, by name"),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn list_terms(
    State(app): State<App>,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(kind): ApiPath<String>,
    ApiQuery(q): ApiQuery<TermQuery>,
) -> ApiResult<Json<TermList>> {
    let items = uc::terms(&app, &p, &kind, q.q.as_deref()).await?;
    Ok(Json(TermList {
        items: items.into_iter().map(Into::into).collect(),
    }))
}

#[utoipa::path(patch, path = "/api/v1/moderation/terms/{kind}/{id}", tag = "moderation", operation_id = "terms_rename",
    params(("kind" = String, Path), ("id" = Uuid, Path)), request_body = TermRename, security(("session" = [])), responses(
    (status = 200, body = Term),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`version_conflict`, or `name_taken` with the record that has the name"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn rename_term(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath((kind, id)): ApiPath<(String, Uuid)>,
    ApiJson(b): ApiJson<TermRename>,
) -> ApiResult<Json<Term>> {
    Ok(Json(
        uc::rename_term(&app, &p, &meta, &kind, id, &b.name, b.expected_version)
            .await?
            .into(),
    ))
}
