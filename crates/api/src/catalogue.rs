//! Artist and album endpoints (songs are in [`crate::songs`]). Reads are public; writes need a session. Handlers only translate
//! HTTP ⇄ use cases; every rule (authorization included) is enforced in `application`.

use crate::extract::{ApiJson, ApiPath, ApiQuery, MaybeUser, Meta, RequireUser};
use crate::localization::{Display, LangQuery, RoleCategory};
use crate::problem::{ApiResult, Problem};
use crate::routes::PageQuery;
use application::catalogue as uc;
use application::localization::Names;
use application::App;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::Json;
use chrono::{DateTime, Utc};
use domain::localization::EntityType;
use infrastructure::catalogue as rows;
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// Distinguishes an absent field (`None`, leave unchanged) from an explicit `null` (`Some(None)`, clear).
pub(crate) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

// ---------- schema-only enums (inputs stay strings so bad values become field errors) ----------

#[derive(Serialize, ToSchema)]
#[allow(dead_code)]
#[serde(rename_all = "snake_case")]
pub enum ArtistKind {
    Person,
    Group,
    Other,
}

#[derive(Serialize, ToSchema)]
#[allow(dead_code)]
#[serde(rename_all = "snake_case")]
pub enum AlbumKind {
    Album,
    Single,
    Ep,
    Compilation,
    Soundtrack,
    Other,
}

#[derive(Serialize, ToSchema)]
#[allow(dead_code)]
#[serde(rename_all = "snake_case")]
pub enum CreditRole {
    Singer,
    /// Shown as "music director".
    Composer,
    Lyricist,
}

// ---------- shared DTOs ----------

/// One artist in one role. Artist names are shown verbatim, never translated.
#[derive(Serialize, ToSchema)]
pub struct Credit {
    pub artist_id: Uuid,
    /// Base (original) name; use `artist_display` for the localized one.
    pub artist_name: String,
    pub artist_display: Display,
    #[schema(value_type = CreditRole)]
    pub role: String,
    /// Id of the credit role entity, which can be localized like any other.
    pub role_id: Uuid,
    /// Original songwriters, translators and adapters are distinct categories; group by this.
    pub role_category: RoleCategory,
    pub role_display: Display,
}

pub(crate) fn credits_out(v: Vec<rows::CreditRow>, n: &Names) -> Vec<Credit> {
    v.into_iter()
        .map(|c| Credit {
            artist_display: n.get(EntityType::Artist, c.artist_id, &c.artist_name).into(),
            role_display: n.get(EntityType::CreditRole, c.role_id, &c.role_label).into(),
            role_category: RoleCategory::from_code(&c.role_category),
            role_id: c.role_id,
            artist_id: c.artist_id,
            artist_name: c.artist_name,
            role: c.role,
        })
        .collect()
}

pub(crate) fn created<T>(path: &str, id: Uuid, body: T) -> (StatusCode, [(header::HeaderName, String); 1], Json<T>) {
    (
        StatusCode::CREATED,
        [(header::LOCATION, format!("/api/v1/{path}/{id}"))],
        Json(body),
    )
}

pub(crate) type Created<T> = (StatusCode, [(header::HeaderName, String); 1], Json<T>);

// ---------- artists ----------

#[derive(Deserialize, ToSchema)]
pub struct ArtistCreate {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    #[schema(value_type = ArtistKind)]
    pub kind: String,
    pub disambiguation: Option<String>,
}

/// Absent fields are left unchanged; `null` clears an optional field.
#[derive(Deserialize, ToSchema)]
pub struct ArtistPatch {
    /// The `version` the client last read. Stale → `409 version_conflict`.
    pub expected_version: Option<i32>,
    pub name: Option<String>,
    #[schema(value_type = Option<ArtistKind>)]
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub disambiguation: Option<Option<String>>,
}

#[derive(Serialize, ToSchema)]
pub struct Artist {
    pub id: Uuid,
    /// Name resolved for the requested `lang` (see `fallback`).
    pub display: Display,
    /// As written, in any script. Never translated.
    pub name: String,
    #[schema(value_type = ArtistKind)]
    pub kind: String,
    pub disambiguation: Option<String>,
    pub version: i32,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Artist {
    fn of(r: rows::ArtistRow, n: &Names) -> Self {
        let display = n.get(EntityType::Artist, r.id, &r.name).into();
        Self {
            display,
            id: r.id,
            name: r.name,
            kind: r.kind,
            disambiguation: r.disambiguation,
            version: r.version,
            created_by: r.created_by,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

/// One song the artist is credited on, in one role.
#[derive(Serialize, ToSchema)]
pub struct ArtistCredit {
    pub song_id: Uuid,
    /// The song's page address.
    pub song_slug: String,
    pub title: String,
    pub title_display: Display,
    pub role_id: Uuid,
    pub role_category: RoleCategory,
    pub role_display: Display,
    #[schema(value_type = CreditRole)]
    pub role: String,
}

#[derive(Serialize, ToSchema)]
pub struct ArtistDetail {
    #[serde(flatten)]
    pub artist: Artist,
    /// Most recent 100 credits.
    pub credits: Vec<ArtistCredit>,
}

impl From<uc::ArtistDetail> for ArtistDetail {
    fn from(d: uc::ArtistDetail) -> Self {
        let n = d.names;
        Self {
            artist: Artist::of(d.artist, &n),
            credits: d
                .credits
                .into_iter()
                .map(|c| ArtistCredit {
                    title_display: n.get(EntityType::Song, c.song_id, &c.title).into(),
                    role_display: n.get(EntityType::CreditRole, c.role_id, &c.role_label).into(),
                    role_category: RoleCategory::from_code(&c.role_category),
                    role_id: c.role_id,
                    song_id: c.song_id,
                    song_slug: c.song_slug,
                    title: c.title,
                    role: c.role,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct ArtistPage {
    pub items: Vec<Artist>,
    pub next_cursor: Option<String>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ArtistFilter {
    #[param(value_type = Option<ArtistKind>)]
    pub kind: Option<String>,
    /// Case-insensitive name prefix.
    pub prefix: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/artists", tag = "catalogue", request_body = ArtistCreate,
    security(("session" = [])), responses(
    (status = 201, body = ArtistDetail),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn create_artist(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiJson(b): ApiJson<ArtistCreate>,
) -> ApiResult<Created<ArtistDetail>> {
    let d = uc::create_artist(
        &app,
        &p,
        &meta,
        uc::ArtistInput {
            name: Some(b.name),
            kind: Some(b.kind),
            disambiguation: Some(b.disambiguation),
        },
    )
    .await?;
    Ok(created("artists", d.artist.id, d.into()))
}

#[utoipa::path(patch, path = "/api/v1/artists/{id}", tag = "catalogue", request_body = ArtistPatch,
    params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 200, body = ArtistDetail),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn update_artist(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<ArtistPatch>,
) -> ApiResult<Json<ArtistDetail>> {
    let d = uc::update_artist(
        &app,
        &p,
        &meta,
        id,
        b.expected_version,
        uc::ArtistInput {
            name: b.name,
            kind: b.kind,
            disambiguation: b.disambiguation,
        },
    )
    .await?;
    Ok(Json(d.into()))
}

#[utoipa::path(get, path = "/api/v1/artists/{id}", tag = "catalogue", params(("id" = Uuid, Path), LangQuery), responses(
    (status = 200, body = ArtistDetail),
    (status = 301, description = "Merged into another record; follow `Location`"),
    (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn get_artist(
    State(app): State<App>,
    MaybeUser(viewer): MaybeUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(l): ApiQuery<LangQuery>,
) -> ApiResult<axum::response::Response> {
    let found = uc::get_artist(&app, viewer.as_ref(), id, l.lang.as_deref())
        .await
        .map(ArtistDetail::from);
    crate::entities::or_redirect(&app, "artist", "artists", id, l.lang.as_deref(), found).await
}

#[utoipa::path(get, path = "/api/v1/artists", tag = "catalogue", params(PageQuery, ArtistFilter, LangQuery), responses(
    (status = 200, body = ArtistPage),
    (status = 400, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn list_artists(
    State(app): State<App>,
    MaybeUser(viewer): MaybeUser,
    ApiQuery(q): ApiQuery<PageQuery>,
    ApiQuery(f): ApiQuery<ArtistFilter>,
    ApiQuery(lq): ApiQuery<LangQuery>,
) -> ApiResult<Json<ArtistPage>> {
    let filter = rows::ArtistFilter {
        viewer: Default::default(),
        kind: f.kind,
        name_prefix: f.prefix,
    };
    let l = uc::list_artists(
        &app,
        viewer.as_ref(),
        filter,
        q.cursor.as_deref(),
        q.limit,
        lq.lang.as_deref(),
    )
    .await?;
    Ok(Json(ArtistPage {
        items: l.page.items.into_iter().map(|r| Artist::of(r, &l.names)).collect(),
        next_cursor: l.page.next_cursor,
    }))
}

// ---------- albums ----------

#[derive(Deserialize, ToSchema)]
pub struct AlbumCreate {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    #[schema(value_type = AlbumKind)]
    pub kind: String,
    pub release_year: Option<i32>,
}

/// Absent fields are left unchanged; `null` clears an optional field.
#[derive(Deserialize, ToSchema)]
pub struct AlbumPatch {
    pub expected_version: Option<i32>,
    pub title: Option<String>,
    #[schema(value_type = Option<AlbumKind>)]
    pub kind: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<i32>)]
    pub release_year: Option<Option<i32>>,
}

#[derive(Serialize, ToSchema)]
pub struct Album {
    pub id: Uuid,
    /// Name resolved for the requested `lang` (see `fallback`).
    pub display: Display,
    pub title: String,
    #[schema(value_type = AlbumKind)]
    pub kind: String,
    pub release_year: Option<i16>,
    pub version: i32,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Album {
    fn of(r: rows::AlbumRow, n: &Names) -> Self {
        let display = n.get(EntityType::Album, r.id, &r.title).into();
        Self {
            display,
            id: r.id,
            title: r.title,
            kind: r.kind,
            release_year: r.release_year,
            version: r.version,
            created_by: r.created_by,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct AlbumSong {
    pub id: Uuid,
    /// The song's page address.
    pub slug: String,
    pub title: String,
    pub display: Display,
}

#[derive(Serialize, ToSchema)]
pub struct AlbumDetail {
    #[serde(flatten)]
    pub album: Album,
    /// The songs on the album, in the order they were added.
    pub songs: Vec<AlbumSong>,
}

impl From<uc::AlbumDetail> for AlbumDetail {
    fn from(d: uc::AlbumDetail) -> Self {
        let n = d.names;
        Self {
            album: Album::of(d.album, &n),
            songs: d
                .songs
                .into_iter()
                .map(|s| AlbumSong {
                    display: n.get(EntityType::Song, s.id, &s.title).into(),
                    id: s.id,
                    slug: s.slug,
                    title: s.title,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct AlbumPage {
    pub items: Vec<Album>,
    pub next_cursor: Option<String>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AlbumFilter {
    /// Albums with a song this artist is credited on.
    pub artist_id: Option<Uuid>,
    #[param(value_type = Option<AlbumKind>)]
    pub kind: Option<String>,
    /// Case-insensitive title prefix.
    pub prefix: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/albums", tag = "catalogue", request_body = AlbumCreate,
    security(("session" = [])), responses(
    (status = 201, body = AlbumDetail),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn create_album(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiJson(b): ApiJson<AlbumCreate>,
) -> ApiResult<Created<AlbumDetail>> {
    let d = uc::create_album(
        &app,
        &p,
        &meta,
        uc::AlbumInput {
            title: Some(b.title),
            kind: Some(b.kind),
            release_year: Some(b.release_year),
        },
    )
    .await?;
    Ok(created("albums", d.album.id, d.into()))
}

#[utoipa::path(patch, path = "/api/v1/albums/{id}", tag = "catalogue", request_body = AlbumPatch,
    params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 200, body = AlbumDetail),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn update_album(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<AlbumPatch>,
) -> ApiResult<Json<AlbumDetail>> {
    let d = uc::update_album(
        &app,
        &p,
        &meta,
        id,
        b.expected_version,
        uc::AlbumInput {
            title: b.title,
            kind: b.kind,
            release_year: b.release_year,
        },
    )
    .await?;
    Ok(Json(d.into()))
}

#[utoipa::path(get, path = "/api/v1/albums/{id}", tag = "catalogue", params(("id" = Uuid, Path), LangQuery), responses(
    (status = 200, body = AlbumDetail),
    (status = 301, description = "Merged into another record; follow `Location`"),
    (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn get_album(
    State(app): State<App>,
    MaybeUser(viewer): MaybeUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(l): ApiQuery<LangQuery>,
) -> ApiResult<axum::response::Response> {
    let found = uc::get_album(&app, viewer.as_ref(), id, l.lang.as_deref())
        .await
        .map(AlbumDetail::from);
    crate::entities::or_redirect(&app, "album", "albums", id, l.lang.as_deref(), found).await
}

#[utoipa::path(get, path = "/api/v1/albums", tag = "catalogue", params(PageQuery, AlbumFilter, LangQuery), responses(
    (status = 200, body = AlbumPage),
    (status = 400, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn list_albums(
    State(app): State<App>,
    MaybeUser(viewer): MaybeUser,
    ApiQuery(q): ApiQuery<PageQuery>,
    ApiQuery(f): ApiQuery<AlbumFilter>,
    ApiQuery(lq): ApiQuery<LangQuery>,
) -> ApiResult<Json<AlbumPage>> {
    let filter = rows::AlbumFilter {
        viewer: Default::default(),
        artist_id: f.artist_id,
        kind: f.kind,
        title_prefix: f.prefix,
    };
    let l = uc::list_albums(
        &app,
        viewer.as_ref(),
        filter,
        q.cursor.as_deref(),
        q.limit,
        lq.lang.as_deref(),
    )
    .await?;
    Ok(Json(AlbumPage {
        items: l.page.items.into_iter().map(|r| Album::of(r, &l.names)).collect(),
        next_cursor: l.page.next_cursor,
    }))
}
