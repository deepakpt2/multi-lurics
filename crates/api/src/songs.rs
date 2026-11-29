//! Songs: one record with all its details, saved whole. Reads are public; writes need a session.
//! Handlers only translate HTTP ⇄ use cases; every rule (authorization included) is in `application`.

use crate::catalogue::{credits_out, present, AlbumKind, Credit};
use crate::extract::{ApiJson, ApiPath, ApiQuery, MaybeUser, Meta, RequireUser};
use crate::library::{LibraryPassage, PassageLink};
use crate::localization::{Display, LangQuery};
use crate::lyrics::{status_of, summary, ContributionStatus, ContributionSummary};
use crate::problem::{ApiResult, Problem};
use crate::routes::PageQuery;
use application::songs as uc;
use application::App;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::Json;
use chrono::{DateTime, Utc};
use domain::localization::EntityType;
use infrastructure::catalogue as rows;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

// ---------- schema-only enums (inputs stay strings so bad values become field errors) ----------

#[derive(Serialize, ToSchema)]
#[allow(dead_code)]
#[serde(rename_all = "snake_case")]
pub enum SongCategory {
    Film,
    NonFilm,
    Devotional,
}

// ---------- inputs ----------

/// A person or album that may already exist: the `id` of one chosen from suggestions, or just a `name`.
/// A name that matches exactly one record means that record. A name that matches several is refused with
/// `409 ambiguous_name` (`candidates` lists them): send the chosen `id`, or `create_new`.
#[derive(Deserialize, ToSchema, Default, Clone)]
pub struct NameRef {
    pub id: Option<Uuid>,
    #[serde(default)]
    pub name: String,
    /// The typed name is a different person or album from any that has it already.
    #[serde(default)]
    pub create_new: bool,
}

impl From<NameRef> for uc::NameRef {
    fn from(r: NameRef) -> Self {
        Self {
            id: r.id,
            name: r.name,
            create_new: r.create_new,
        }
    }
}

fn refs(v: Vec<NameRef>) -> Vec<uc::NameRef> {
    v.into_iter().map(Into::into).collect()
}

/// One set of lyrics. Without a `contribution_id` it is a new lyric; with one, a new revision of that
/// lyric (only its `body`, `note` and `expected_parent_revision_id` count).
#[derive(Deserialize, ToSchema, Default)]
#[serde(default)]
pub struct LyricBlock {
    pub contribution_id: Option<Uuid>,
    /// The revision that was edited. Stale → `409 version_conflict`.
    pub expected_parent_revision_id: Option<Uuid>,
    /// `original`, `translation` or `transliteration`. A translation or transliteration needs no original.
    #[serde(rename = "type")]
    pub kind: String,
    /// `ml`, `mal` or the English name. The song's language when blank.
    pub language: String,
    /// ISO 15924 code; the language's usual script when blank.
    pub script: String,
    pub body: String,
    /// The song's name in this lyric's language, when that is neither English nor the song's own. Stored
    /// as a name of the song in that language.
    pub title: String,
    pub note: Option<String>,
}

impl From<LyricBlock> for uc::LyricInput {
    fn from(l: LyricBlock) -> Self {
        Self {
            contribution_id: l.contribution_id,
            expected_parent_revision_id: l.expected_parent_revision_id,
            kind: l.kind,
            language: l.language,
            script: l.script,
            body: l.body,
            title: l.title,
            note: l.note,
        }
    }
}

/// A new song, saved whole or not at all.
#[derive(Deserialize, ToSchema)]
pub struct SongCreate {
    /// Required: `film`, `non_film` or `devotional`.
    #[serde(default)]
    #[schema(value_type = SongCategory)]
    pub category: String,
    /// Required: the language the song is sung in (`ml`, `mal` or the English name).
    #[serde(default)]
    pub language: String,
    /// Required: the song's name in English. It makes the page address.
    #[serde(default)]
    pub title: String,
    /// The song's name in its own language. Required unless that language is English.
    pub original_title: Option<String>,
    #[serde(default)]
    pub singers: Vec<NameRef>,
    /// Music directors.
    #[serde(default)]
    pub composers: Vec<NameRef>,
    #[serde(default)]
    pub lyricists: Vec<NameRef>,
    /// The album; for a film song, the film.
    pub album: Option<NameRef>,
    /// Used only when the album is created; by default a film's album is a soundtrack.
    #[schema(value_type = Option<AlbumKind>)]
    pub album_kind: Option<String>,
    pub year: Option<i32>,
    /// Required for a devotional song, and refused for the other types (as are the next four).
    pub religion: Option<String>,
    pub deity: Option<String>,
    pub devotional_form: Option<String>,
    pub source_work: Option<String>,
    #[serde(default)]
    pub occasions: Vec<String>,
    pub raga: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// A YouTube link in any form, or a video id.
    pub youtube: Option<String>,
    /// Links to passages of the Library, at most 20.
    #[serde(default)]
    pub passages: Vec<PassageLink>,
    /// At least one block with text.
    #[serde(default)]
    pub lyrics: Vec<LyricBlock>,
    /// Save even if a song of this name is already on the album (otherwise `409 possible_duplicate`).
    #[serde(default)]
    pub allow_duplicate: bool,
}

impl SongCreate {
    /// The use case's input: the song, its lyric blocks, and whether a duplicate is intended.
    pub fn into_parts(self) -> (uc::SongInput, Vec<uc::LyricInput>, bool) {
        let input = uc::SongInput {
            title: Some(self.title),
            original_title: Some(self.original_title),
            category: Some(self.category),
            language: Some(self.language),
            year: Some(self.year),
            singers: Some(refs(self.singers)),
            composers: Some(refs(self.composers)),
            lyricists: Some(refs(self.lyricists)),
            album: Some(self.album.map(Into::into)),
            album_kind: self.album_kind,
            raga: Some(self.raga),
            religion: Some(self.religion),
            deity: Some(self.deity),
            devotional_form: Some(self.devotional_form),
            source_work: Some(self.source_work),
            occasions: Some(self.occasions),
            tags: Some(self.tags),
            youtube: Some(self.youtube),
            passages: Some(self.passages.into_iter().map(Into::into).collect()),
        };
        let blocks = self.lyrics.into_iter().map(Into::into).collect();
        (input, blocks, self.allow_duplicate)
    }
}

/// Changes to a song. Absent fields are left unchanged; `null` clears an optional field; a list, when
/// present, replaces the old one. The creator and moderators may change anything; other members may only
/// fill what is blank (`403` otherwise). Lyrics follow the review rules.
#[derive(Deserialize, ToSchema, Default)]
pub struct SongPatch {
    /// The `version` the client last read. Stale → `409 version_conflict`.
    pub expected_version: Option<i32>,
    #[schema(value_type = Option<SongCategory>)]
    pub category: Option<String>,
    pub language: Option<String>,
    pub title: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub original_title: Option<Option<String>>,
    pub singers: Option<Vec<NameRef>>,
    pub composers: Option<Vec<NameRef>>,
    pub lyricists: Option<Vec<NameRef>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<NameRef>)]
    pub album: Option<Option<NameRef>>,
    #[schema(value_type = Option<AlbumKind>)]
    pub album_kind: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<i32>)]
    pub year: Option<Option<i32>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub religion: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub deity: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub devotional_form: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub source_work: Option<Option<String>>,
    pub occasions: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub raga: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub youtube: Option<Option<String>>,
    /// Links to passages of the Library; the list replaces the old one.
    pub passages: Option<Vec<PassageLink>>,
    /// New lyrics and new revisions, saved together with the details.
    #[serde(default)]
    pub lyrics: Vec<LyricBlock>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SongListFilter {
    /// Songs crediting this artist.
    pub artist_id: Option<Uuid>,
    pub album_id: Option<Uuid>,
    /// The song's language: `ml` or `mal`.
    pub language: Option<String>,
    /// Case-insensitive title prefix.
    pub prefix: Option<String>,
    #[param(value_type = Option<SongCategory>)]
    pub category: Option<String>,
    pub raga: Option<String>,
    pub deity: Option<String>,
    pub tag: Option<String>,
}

// ---------- outputs ----------

#[derive(Serialize, ToSchema)]
pub struct SongAlbum {
    pub id: Uuid,
    pub title: String,
    pub display: Display,
}

#[derive(Serialize, ToSchema)]
pub struct Song {
    pub id: Uuid,
    /// The words of its page address, from the English name: `/{locale}/song/{slug}`.
    pub slug: String,
    /// Name resolved for the requested `lang` (see `fallback`).
    pub display: Display,
    /// The name in English.
    pub title: String,
    /// The name in the song's own language.
    pub original_title: Option<String>,
    #[schema(value_type = SongCategory)]
    pub category: String,
    /// The language the song is sung in, as a tag (`ml`).
    pub language: String,
    pub album_id: Option<Uuid>,
    pub album_title: Option<String>,
    pub year: Option<i16>,
    pub raga: Option<String>,
    pub religion: Option<String>,
    pub deity: Option<String>,
    pub devotional_form: Option<String>,
    pub source_work: Option<String>,
    pub occasions: Vec<String>,
    pub tags: Vec<String>,
    /// The YouTube video id.
    pub youtube_id: Option<String>,
    pub version: i32,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Song {
    fn of(r: rows::SongRow, n: &application::localization::Names) -> Self {
        Self {
            display: n.get(EntityType::Song, r.id, &r.title).into(),
            id: r.id,
            slug: r.slug,
            title: r.title,
            original_title: r.original_title,
            category: r.category,
            language: r.language,
            album_id: r.album_id,
            album_title: r.album_title,
            year: r.year,
            raga: r.raga,
            religion: r.religion,
            deity: r.deity,
            devotional_form: r.devotional_form,
            source_work: r.source_work,
            occasions: r.occasions,
            tags: r.tags,
            youtube_id: r.youtube_id,
            version: r.version,
            created_by: r.created_by,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct SongDetail {
    #[serde(flatten)]
    pub song: Song,
    pub album: Option<SongAlbum>,
    /// Singers, music directors (`composer`) and lyricists.
    pub credits: Vec<Credit>,
    /// Whether the caller may change what is already filled in (creator or moderator). Anyone signed in
    /// may fill what is blank.
    pub can_edit: bool,
    /// Links to the Library. Someone who may not edit sees only those that can be read.
    pub passages: Vec<LibraryPassage>,
    /// Whether the caller may give the song its links: it has none, or the caller may change them.
    pub passages_open: bool,
}

impl From<uc::SongDetail> for SongDetail {
    fn from(d: uc::SongDetail) -> Self {
        let n = d.names;
        let album = match (d.song.album_id, &d.song.album_title) {
            (Some(id), Some(title)) => Some(SongAlbum {
                id,
                title: title.clone(),
                display: n.get(EntityType::Album, id, title).into(),
            }),
            _ => None,
        };
        Self {
            credits: credits_out(d.credits, &n),
            song: Song::of(d.song, &n),
            album,
            can_edit: d.can_edit,
            passages: d.passages.into_iter().map(Into::into).collect(),
            passages_open: d.passages_open,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct SongPage {
    pub items: Vec<Song>,
    pub next_cursor: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct SongSaved {
    pub id: Uuid,
    /// The song's page address.
    pub slug: String,
    /// `published` or `pending` (waiting for review), one per lyric that was written, in order.
    pub statuses: Vec<String>,
    /// Languages whose song name was already recorded differently, so the earlier one was kept.
    pub kept_titles: Vec<String>,
}

impl From<uc::Saved> for SongSaved {
    fn from(s: uc::Saved) -> Self {
        Self {
            id: s.id,
            slug: s.slug,
            statuses: s.statuses,
            kept_titles: s.kept_titles,
        }
    }
}

/// One lyric of a song as the caller may see it.
#[derive(Serialize, ToSchema)]
pub struct SongLyric {
    pub contribution: ContributionSummary,
    /// The newest text for its author and moderators, otherwise the public one.
    pub body: String,
    /// Present when the caller may revise this lyric: send it as `expected_parent_revision_id`.
    pub revision_id: Option<Uuid>,
    /// Why the newest revision was rejected, for those who may revise it.
    pub review_note: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct SongLyrics {
    pub items: Vec<SongLyric>,
}

// ---------- handlers ----------

type SavedResponse = (StatusCode, [(header::HeaderName, String); 1], Json<SongSaved>);

fn saved(s: uc::Saved) -> SavedResponse {
    (
        StatusCode::CREATED,
        [(header::LOCATION, format!("/api/v1/songs/{}", s.id))],
        Json(s.into()),
    )
}

#[utoipa::path(post, path = "/api/v1/songs", operation_id = "create_song", tag = "songs", request_body = SongCreate,
    security(("session" = [])), responses(
    (status = 201, body = SongSaved),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`possible_duplicate`: a song of this name is already on the album. `ambiguous_name`: a typed name means more than one record. `candidates` lists them."),
    (status = 422, body = Problem, content_type = "application/problem+json"),
    (status = 429, body = Problem, content_type = "application/problem+json")))]
pub async fn create_song(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiJson(b): ApiJson<SongCreate>,
) -> ApiResult<SavedResponse> {
    let (input, blocks, allow_duplicate) = b.into_parts();
    Ok(saved(
        uc::create(&app, &p, &meta, input, blocks, allow_duplicate).await?,
    ))
}

#[utoipa::path(patch, path = "/api/v1/songs/{id}", operation_id = "update_song", tag = "songs", request_body = SongPatch,
    params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 200, body = SongSaved),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json"),
    (status = 429, body = Problem, content_type = "application/problem+json")))]
pub async fn update_song(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<SongPatch>,
) -> ApiResult<Json<SongSaved>> {
    let input = uc::SongInput {
        title: b.title,
        original_title: b.original_title,
        category: b.category,
        language: b.language,
        year: b.year,
        singers: b.singers.map(refs),
        composers: b.composers.map(refs),
        lyricists: b.lyricists.map(refs),
        album: b.album.map(|a| a.map(Into::into)),
        album_kind: b.album_kind,
        raga: b.raga,
        religion: b.religion,
        deity: b.deity,
        devotional_form: b.devotional_form,
        source_work: b.source_work,
        occasions: b.occasions,
        tags: b.tags,
        youtube: b.youtube,
        passages: b.passages.map(|l| l.into_iter().map(Into::into).collect()),
    };
    let blocks = b.lyrics.into_iter().map(Into::into).collect();
    let s = uc::update(&app, &p, &meta, id, b.expected_version, input, blocks).await?;
    Ok(Json(s.into()))
}

#[utoipa::path(get, path = "/api/v1/songs/{id}", operation_id = "get_song", tag = "songs",
    params(("id" = String, Path, description = "The song's id, or its page address"), LangQuery), responses(
    (status = 200, body = SongDetail),
    (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn get_song(
    State(app): State<App>,
    MaybeUser(viewer): MaybeUser,
    ApiPath(key): ApiPath<String>,
    ApiQuery(l): ApiQuery<LangQuery>,
) -> ApiResult<Json<SongDetail>> {
    let id = uc::id_of(&app, &key).await?;
    Ok(Json(
        uc::get(&app, viewer.as_ref(), id, l.lang.as_deref()).await?.into(),
    ))
}

#[utoipa::path(get, path = "/api/v1/songs", operation_id = "list_songs", tag = "songs",
    params(PageQuery, SongListFilter, LangQuery), responses(
    (status = 200, body = SongPage),
    (status = 400, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn list_songs(
    State(app): State<App>,
    MaybeUser(viewer): MaybeUser,
    ApiQuery(q): ApiQuery<PageQuery>,
    ApiQuery(f): ApiQuery<SongListFilter>,
    ApiQuery(lq): ApiQuery<LangQuery>,
) -> ApiResult<Json<SongPage>> {
    let filter = rows::SongFilter {
        viewer: Default::default(),
        artist_id: f.artist_id,
        album_id: f.album_id,
        language: f.language,
        title_prefix: f.prefix,
        category: f.category,
        raga: f.raga,
        deity: f.deity,
        tag: f.tag,
    };
    let l = uc::list(
        &app,
        viewer.as_ref(),
        filter,
        q.cursor.as_deref(),
        q.limit,
        lq.lang.as_deref(),
    )
    .await?;
    Ok(Json(SongPage {
        items: l.page.items.into_iter().map(|r| Song::of(r, &l.names)).collect(),
        next_cursor: l.page.next_cursor,
    }))
}

#[utoipa::path(get, path = "/api/v1/songs/{id}/lyrics", operation_id = "song_lyrics", tag = "songs",
    params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 200, body = SongLyrics, description = "The lyrics the caller may read, for the edit page"),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn song_lyrics(
    State(app): State<App>,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<SongLyrics>> {
    let items = uc::lyrics_for_viewer(&app, &p, id)
        .await?
        .into_iter()
        .map(|l| {
            let may_revise = l.revision_id.is_some();
            let review_note = l.row.review_note.clone();
            // Others were given the public view by the use case.
            let public = !may_revise && matches!(status_of(&l.row.status), ContributionStatus::Published);
            SongLyric {
                contribution: summary(l.row, public),
                body: l.body,
                revision_id: l.revision_id,
                review_note,
            }
        })
        .collect();
    Ok(Json(SongLyrics { items }))
}

#[utoipa::path(post, path = "/api/v1/songs/{id}/lyrics", operation_id = "add_song_lyrics", tag = "songs",
    request_body = LyricBlock, params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 201, body = SongSaved),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json"),
    (status = 429, body = Problem, content_type = "application/problem+json")))]
pub async fn add_song_lyrics(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<LyricBlock>,
) -> ApiResult<SavedResponse> {
    Ok(saved(uc::add_lyrics(&app, &p, &meta, id, b.into()).await?))
}
