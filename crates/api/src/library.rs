//! The Library: reading works a chapter at a time, and managing them.

use crate::extract::{ApiJson, ApiPath, ApiQuery, MaybeUser, Meta, Moderator, RequireRole, RequireUser};
use crate::lyrics::{hunk, DiffHunk};
use crate::problem::{ApiResult, Problem};
use application::library::{self as uc, Node};
use application::App;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use infrastructure::library::{EditionRow, RevisionRow, SectionRow, TermRow, WorkRow};
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

/// A field that may be left out (unchanged), `null` (cleared) or set.
fn set<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

// ---------- what is shown ----------

/// What the caller may do in the Library.
#[derive(Serialize, ToSchema)]
pub struct LibraryAccess {
    /// Works, sections, editions, import and review.
    pub can_manage: bool,
    /// Sending chapter text.
    pub can_submit: bool,
}

fn access_dto(a: uc::Access) -> LibraryAccess {
    LibraryAccess {
        can_manage: a.can_manage,
        can_submit: a.can_submit,
    }
}

/// A deity or tag, from the same lists songs use.
#[derive(Serialize, ToSchema)]
pub struct LibraryTerm {
    pub name: String,
    /// Its Browse page is `/{locale}/browse/{deity|tag}/{slug}`.
    pub slug: Option<String>,
}

fn term_dto(t: TermRow) -> LibraryTerm {
    LibraryTerm {
        name: t.name,
        slug: t.slug,
    }
}

/// A work's name in one language.
#[derive(Serialize, Deserialize, ToSchema)]
pub struct LibraryName {
    pub language: String,
    pub name: String,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryWork {
    pub id: Uuid,
    /// The work's page is `/{locale}/library/{slug}`.
    pub slug: String,
    /// The name in English.
    pub title: String,
    pub original_title: Option<String>,
    pub description: Option<String>,
    pub religion: Option<String>,
    /// Who it is by, or is traditionally said to be by.
    pub author: Option<String>,
    /// `scripture`, `epic`, `purana`, `hymns`, `poetry`, `commentary` or `other`.
    pub category: Option<String>,
    pub deity: Option<LibraryTerm>,
    pub tags: Vec<LibraryTerm>,
    /// Its names in other languages.
    pub names: Vec<LibraryName>,
    /// The cover picture, served from `/api/v1/media/{cover}/{width}` in its own proportions.
    pub cover: Option<Uuid>,
    /// The language the work was composed in.
    pub language: String,
    /// What each level is called, outermost first; the last is the chapter.
    pub levels: Vec<String>,
    /// Hidden from everyone but moderators.
    pub hidden: bool,
    pub version: i32,
    /// Chapters the public can read.
    pub chapters: i64,
}

fn work_dto(w: WorkRow) -> LibraryWork {
    LibraryWork {
        id: w.id,
        slug: w.slug,
        title: w.title,
        original_title: w.original_title,
        description: w.description,
        religion: w.religion,
        author: w.author,
        category: w.category,
        deity: w.deity.map(|d| term_dto(d.0)),
        tags: w.tags.0.into_iter().map(term_dto).collect(),
        names: w
            .names
            .0
            .into_iter()
            .map(|n| LibraryName {
                language: n.language,
                name: n.name,
            })
            .collect(),
        cover: w.cover,
        language: w.language,
        levels: w.levels,
        hidden: w.hidden,
        version: w.version,
        chapters: w.chapters,
    }
}

/// Which text of the work this is, and where it came from.
#[derive(Serialize, ToSchema)]
pub struct LibraryEdition {
    pub id: Uuid,
    /// `original`, `translation` or `transliteration`.
    #[serde(rename = "type")]
    pub kind: String,
    pub language: String,
    pub script: String,
    pub dir: String,
    pub name: String,
    pub source: String,
    pub licence: String,
    /// Who translated or prepared this text.
    pub translator: Option<String>,
    /// When it was published.
    pub year: Option<i16>,
    /// Chapters the public can read in this text.
    pub chapters: i64,
}

fn edition_dto(e: EditionRow) -> LibraryEdition {
    LibraryEdition {
        id: e.id,
        kind: e.kind,
        language: e.language,
        script: e.script,
        dir: if e.rtl { "rtl" } else { "ltr" }.into(),
        name: e.name,
        source: e.source,
        licence: e.licence,
        translator: e.translator,
        year: e.year,
        chapters: e.chapters,
    }
}

#[derive(Serialize, ToSchema)]
pub struct LibrarySection {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    /// 1 for the outermost level; the number of levels for a chapter.
    pub depth: i16,
    pub number: i32,
    /// Its page is `/{locale}/library/{work}/{path}`.
    pub path: String,
    pub title: Option<String>,
    pub original_title: Option<String>,
    /// A chapter whose text the public can read.
    pub published: bool,
    pub published_at: Option<DateTime<Utc>>,
    /// Revisions waiting for review; zero unless the caller is a moderator.
    pub pending: i64,
}

fn section_dto(n: Node, a: uc::Access) -> LibrarySection {
    let mut s = row_dto(n.row, a);
    s.path = n.path;
    s
}

fn row_dto(r: SectionRow, a: uc::Access) -> LibrarySection {
    LibrarySection {
        id: r.id,
        parent_id: r.parent_id,
        depth: r.depth,
        number: r.number,
        path: r.slug,
        title: r.title,
        original_title: r.original_title,
        published: r.published_at.is_some(),
        published_at: r.published_at,
        pending: if a.can_manage { r.pending } else { 0 },
    }
}

fn sections_dto(nodes: Vec<Node>, a: uc::Access) -> Vec<LibrarySection> {
    nodes.into_iter().map(|n| section_dto(n, a)).collect()
}

// ---------- links from songs ----------

/// A song's link to a passage, as it is sent.
#[derive(Deserialize, ToSchema)]
pub struct PassageLink {
    /// The chapter.
    pub section_id: Uuid,
    /// Leave out both verse numbers for the whole chapter.
    pub verse_from: Option<i32>,
    /// The same as `verse_from` when left out.
    pub verse_to: Option<i32>,
    /// `uses`, `based_on` or `retells`.
    #[serde(default)]
    pub relation: String,
}

impl From<PassageLink> for application::passages::PassageInput {
    fn from(p: PassageLink) -> Self {
        Self {
            section_id: p.section_id,
            verse_from: p.verse_from,
            verse_to: p.verse_to,
            relation: p.relation,
        }
    }
}

/// A song's link to a passage, with where it leads.
#[derive(Serialize, ToSchema)]
pub struct LibraryPassage {
    pub section_id: Uuid,
    pub verse_from: Option<i32>,
    pub verse_to: Option<i32>,
    /// `uses`, `based_on` or `retells`.
    pub relation: String,
    /// `ok`; `verses_missing` when a linked verse number is gone (the link then leads to the chapter);
    /// `unavailable` when the chapter cannot be read (only the song's editors are told of it).
    pub status: String,
    pub work: LibraryWork,
    /// The chapter and the sections above it, outermost first.
    pub trail: Vec<LibrarySection>,
}

impl From<application::passages::Passage> for LibraryPassage {
    fn from(p: application::passages::Passage) -> Self {
        let nobody = uc::Access {
            can_manage: false,
            can_submit: false,
        };
        Self {
            section_id: p.row.section_id,
            verse_from: p.row.verse_from,
            verse_to: p.row.verse_to,
            relation: p.row.relation,
            status: p.row.status,
            work: work_dto(p.work),
            trail: sections_dto(p.trail, nobody),
        }
    }
}

/// A song that links to a chapter.
#[derive(Serialize, ToSchema)]
pub struct LibraryUsedIn {
    pub song_id: Uuid,
    /// The song's page is `/{locale}/song/{slug}`.
    pub slug: String,
    pub title: String,
    pub original_title: Option<String>,
    pub verse_from: Option<i32>,
    pub verse_to: Option<i32>,
    pub relation: String,
}

/// A link that no longer leads where it did.
#[derive(Serialize, ToSchema)]
pub struct LibraryBrokenLink {
    pub song_id: Uuid,
    pub slug: String,
    pub title: String,
    pub passage: LibraryPassage,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryBrokenLinks {
    /// By song name; the first 200.
    pub items: Vec<LibraryBrokenLink>,
    pub total: i64,
}

#[utoipa::path(get, path = "/api/v1/library/links", operation_id = "library_broken_links", tag = "library",
    security(("session" = [])), responses(
    (status = 200, body = LibraryBrokenLinks, description = "Song links whose chapter or verses can no longer be read."),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn broken_links(
    State(app): State<App>,
    RequireRole(p, _): RequireRole<Moderator>,
) -> ApiResult<Json<LibraryBrokenLinks>> {
    let (items, total) = application::passages::attention(&app, &p).await?;
    Ok(Json(LibraryBrokenLinks {
        items: items
            .into_iter()
            .map(|a| LibraryBrokenLink {
                song_id: a.song.song_id,
                slug: a.song.slug,
                title: a.song.title,
                passage: a.passage.into(),
            })
            .collect(),
        total,
    }))
}

#[derive(Serialize, ToSchema)]
pub struct LibraryWorks {
    pub items: Vec<LibraryWork>,
    pub access: LibraryAccess,
}

#[utoipa::path(get, path = "/api/v1/library", operation_id = "library_works", tag = "library", responses(
    (status = 200, body = LibraryWorks, description = "Works with something to read, by title. Those who may send text also see empty works; moderators also hidden ones.")))]
pub async fn works(State(app): State<App>, MaybeUser(p): MaybeUser) -> ApiResult<Json<LibraryWorks>> {
    let (rows, access) = uc::works(&app, p.as_ref()).await?;
    Ok(Json(LibraryWorks {
        items: rows.into_iter().map(work_dto).collect(),
        access: access_dto(access),
    }))
}

#[utoipa::path(get, path = "/api/v1/library/access", operation_id = "library_access", tag = "library", responses(
    (status = 200, body = LibraryAccess)))]
pub async fn access(State(app): State<App>, MaybeUser(p): MaybeUser) -> ApiResult<Json<LibraryAccess>> {
    Ok(Json(access_dto(uc::access(&app, p.as_ref()).await?)))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SitemapQuery {
    /// Zero-based page of `page_size` entries.
    pub page: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct LibrarySitemapItem {
    /// The page is `/{locale}/library/{path}`.
    pub path: String,
    pub lastmod: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct LibrarySitemap {
    pub total: i64,
    pub page_size: i64,
    pub pages: i64,
    pub items: Vec<LibrarySitemapItem>,
}

#[utoipa::path(get, path = "/api/v1/library/sitemap", operation_id = "library_sitemap", tag = "library", params(SitemapQuery), responses(
    (status = 200, body = LibrarySitemap, description = "Every public work and section page, in a stable order."),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn sitemap(State(app): State<App>, ApiQuery(q): ApiQuery<SitemapQuery>) -> ApiResult<Json<LibrarySitemap>> {
    let r = uc::sitemap(&app, q.page.unwrap_or(0)).await?;
    Ok(Json(LibrarySitemap {
        total: r.total,
        page_size: r.page_size,
        pages: r.pages,
        items: r
            .items
            .into_iter()
            .map(|(path, lastmod)| LibrarySitemapItem { path, lastmod })
            .collect(),
    }))
}

#[derive(Serialize, ToSchema)]
pub struct LibraryWorkView {
    pub work: LibraryWork,
    /// Originals first; the first is the one read by default. Those who may not send text see only
    /// editions with something to read.
    pub editions: Vec<LibraryEdition>,
    /// In reading order, each section followed by its parts.
    pub sections: Vec<LibrarySection>,
    pub access: LibraryAccess,
}

#[utoipa::path(get, path = "/api/v1/library/works/{key}", operation_id = "library_work", tag = "library",
    params(("key" = String, Path, description = "The work's slug.")), responses(
    (status = 200, body = LibraryWorkView),
    (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn work(
    State(app): State<App>,
    MaybeUser(p): MaybeUser,
    ApiPath(slug): ApiPath<String>,
) -> ApiResult<Json<LibraryWorkView>> {
    let v = uc::work(&app, p.as_ref(), &slug).await?;
    Ok(Json(LibraryWorkView {
        work: work_dto(v.work),
        editions: v.editions.into_iter().map(edition_dto).collect(),
        sections: sections_dto(v.sections, v.access),
        access: access_dto(v.access),
    }))
}

#[derive(Serialize, ToSchema)]
pub struct LibraryVerse {
    pub from: u32,
    /// The same as `from`, except for verses printed together.
    pub to: u32,
    pub text: String,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryText {
    pub edition_id: Uuid,
    pub revision_id: Uuid,
    /// Lines before the first verse.
    pub preamble: Option<String>,
    pub verses: Vec<LibraryVerse>,
    pub published_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema)]
pub struct LibrarySectionView {
    pub work: LibraryWork,
    /// Originals first. Those who may not send text see only editions with something to read.
    pub editions: Vec<LibraryEdition>,
    /// The sections above this one, outermost first, then this one.
    pub trail: Vec<LibrarySection>,
    /// Its parts; empty for a chapter.
    pub children: Vec<LibrarySection>,
    /// The editions this chapter has published text in.
    pub published_editions: Vec<Uuid>,
    /// A chapter's published text in the editions asked for, in that order; those without one are left
    /// out. With none asked for, the first edition that has text.
    pub texts: Vec<LibraryText>,
    /// The chapter before, as its trail.
    pub previous: Option<Vec<LibrarySection>>,
    /// The chapter after, as its trail.
    pub next: Option<Vec<LibrarySection>>,
    /// Songs that link to this chapter, by verse; the first 200.
    pub used_in: Vec<LibraryUsedIn>,
    pub access: LibraryAccess,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SectionQuery {
    /// Slugs from the outermost section down, joined with `/`.
    pub path: String,
    /// Edition ids to read side by side, joined with `,`; at most 6.
    pub editions: Option<String>,
}

fn text_dto(t: uc::Text) -> LibraryText {
    LibraryText {
        edition_id: t.edition_id,
        revision_id: t.revision_id,
        preamble: t.chapter.preamble,
        verses: t
            .chapter
            .verses
            .into_iter()
            .map(|v| LibraryVerse {
                from: v.from,
                to: v.to,
                text: v.text,
            })
            .collect(),
        published_at: t.published_at,
    }
}

#[utoipa::path(get, path = "/api/v1/library/works/{key}/section", operation_id = "library_section", tag = "library",
    params(("key" = String, Path, description = "The work's slug."), SectionQuery), responses(
    (status = 200, body = LibrarySectionView),
    (status = 404, body = Problem, content_type = "application/problem+json")))]
pub async fn section(
    State(app): State<App>,
    MaybeUser(p): MaybeUser,
    ApiPath(slug): ApiPath<String>,
    ApiQuery(q): ApiQuery<SectionQuery>,
) -> ApiResult<Json<LibrarySectionView>> {
    // Anything that is not an id is ignored, as an unknown one is.
    let wanted: Vec<Uuid> = q
        .editions
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .collect();
    let v = uc::section(&app, p.as_ref(), &slug, &q.path, &wanted).await?;
    let a = v.access;
    Ok(Json(LibrarySectionView {
        work: work_dto(v.work),
        editions: v.editions.into_iter().map(edition_dto).collect(),
        trail: sections_dto(v.trail, a),
        children: sections_dto(v.children, a),
        published_editions: v.published_editions,
        texts: v.texts.into_iter().map(text_dto).collect(),
        previous: v.previous.map(|n| sections_dto(n, a)),
        next: v.next.map(|n| sections_dto(n, a)),
        used_in: v
            .used_in
            .into_iter()
            .map(|u| LibraryUsedIn {
                song_id: u.song_id,
                slug: u.slug,
                title: u.title,
                original_title: u.original_title,
                verse_from: u.verse_from,
                verse_to: u.verse_to,
                relation: u.relation,
            })
            .collect(),
        access: access_dto(a),
    }))
}

// ---------- works, editions, sections ----------

fn name_pairs(names: Vec<LibraryName>) -> Vec<(String, String)> {
    names.into_iter().map(|n| (n.language, n.name)).collect()
}

#[derive(Deserialize, ToSchema, Default)]
pub struct LibraryWorkCreate {
    /// The name in English; it makes the page address.
    #[serde(default)]
    pub title: String,
    pub original_title: Option<String>,
    pub description: Option<String>,
    pub religion: Option<String>,
    pub author: Option<String>,
    /// `scripture`, `epic`, `purana`, `hymns`, `poetry`, `commentary` or `other`.
    pub category: Option<String>,
    /// A deity's name; an existing one is used when the text means it.
    pub deity: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// The work's names in other languages, each language once.
    #[serde(default)]
    pub names: Vec<LibraryName>,
    /// The language the work was composed in: `sa`, `san`…
    #[serde(default)]
    pub language: String,
    /// What each level is called, outermost first, e.g. `["Chapter"]` or `["Kanda", "Sarga"]`.
    #[serde(default)]
    pub levels: Vec<String>,
}

#[utoipa::path(post, path = "/api/v1/library/works", operation_id = "library_create_work", tag = "library",
    request_body = LibraryWorkCreate, security(("session" = [])), responses(
    (status = 201, body = LibraryWork),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn create_work(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiJson(b): ApiJson<LibraryWorkCreate>,
) -> ApiResult<(StatusCode, Json<LibraryWork>)> {
    let input = uc::WorkInput {
        title: Some(b.title),
        original_title: Some(b.original_title),
        description: Some(b.description),
        religion: Some(b.religion),
        author: Some(b.author),
        category: Some(b.category),
        deity: Some(b.deity),
        tags: Some(b.tags),
        names: Some(name_pairs(b.names)),
        language: Some(b.language),
        levels: Some(b.levels),
        hidden: None,
    };
    let row = uc::create_work(&app, &p, &meta, input).await?;
    Ok((StatusCode::CREATED, Json(work_dto(row))))
}

/// Fields left out are unchanged; `null` clears an optional one.
#[derive(Deserialize, ToSchema)]
pub struct LibraryWorkUpdate {
    pub expected_version: i32,
    pub title: Option<String>,
    #[serde(default, deserialize_with = "set")]
    pub original_title: Option<Option<String>>,
    #[serde(default, deserialize_with = "set")]
    pub description: Option<Option<String>>,
    #[serde(default, deserialize_with = "set")]
    pub religion: Option<Option<String>>,
    #[serde(default, deserialize_with = "set")]
    pub author: Option<Option<String>>,
    #[serde(default, deserialize_with = "set")]
    pub category: Option<Option<String>>,
    #[serde(default, deserialize_with = "set")]
    pub deity: Option<Option<String>>,
    /// All of the work's tags.
    pub tags: Option<Vec<String>>,
    /// All of its names in other languages.
    pub names: Option<Vec<LibraryName>>,
    pub language: Option<String>,
    pub levels: Option<Vec<String>>,
    /// Hide the work from everyone but moderators, or show it again.
    pub hidden: Option<bool>,
}

#[utoipa::path(patch, path = "/api/v1/library/works/{key}", operation_id = "library_update_work", tag = "library",
    params(("key" = Uuid, Path, description = "The work's id.")), request_body = LibraryWorkUpdate,
    security(("session" = [])), responses(
    (status = 200, body = LibraryWork),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`version_conflict`"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn update_work(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<LibraryWorkUpdate>,
) -> ApiResult<Json<LibraryWork>> {
    let input = uc::WorkInput {
        title: b.title,
        original_title: b.original_title,
        description: b.description,
        religion: b.religion,
        author: b.author,
        category: b.category,
        deity: b.deity,
        tags: b.tags,
        names: b.names.map(name_pairs),
        language: b.language,
        levels: b.levels,
        hidden: b.hidden,
    };
    let row = uc::update_work(&app, &p, &meta, id, b.expected_version, input).await?;
    Ok(Json(work_dto(row)))
}

#[utoipa::path(delete, path = "/api/v1/library/works/{key}", operation_id = "library_delete_work", tag = "library",
    params(("key" = Uuid, Path, description = "The work's id.")), security(("session" = [])), responses(
    (status = 204),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`has_text`: hide it instead.")))]
pub async fn delete_work(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<StatusCode> {
    uc::delete_work(&app, &p, &meta, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(default)]
pub struct LibraryEditionSave {
    /// `original`, `translation` or `transliteration`.
    #[serde(rename = "type")]
    pub kind: String,
    pub language: String,
    /// The language's usual script when blank.
    pub script: String,
    pub name: String,
    /// Where the text was taken from. Required and shown with the text.
    pub source: String,
    /// The terms it may be used on. Required and shown with the text.
    pub licence: String,
    /// Who translated or prepared this text; blank when unsaid.
    pub translator: String,
    /// When it was published, 1000 to 2100.
    pub year: Option<i32>,
}

fn edition_input(b: LibraryEditionSave) -> uc::EditionInput {
    uc::EditionInput {
        kind: b.kind,
        language: b.language,
        script: b.script,
        name: b.name,
        source: b.source,
        licence: b.licence,
        translator: b.translator,
        year: b.year,
    }
}

#[utoipa::path(post, path = "/api/v1/library/works/{key}/editions", operation_id = "library_create_edition", tag = "library",
    params(("key" = Uuid, Path, description = "The work's id.")), request_body = LibraryEditionSave,
    security(("session" = [])), responses(
    (status = 201, body = LibraryEdition, description = "Open to whoever may send chapter text."),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json", description = "`name` `taken`: the work has this edition already."),
    (status = 429, body = Problem, content_type = "application/problem+json")))]
pub async fn create_edition(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<LibraryEditionSave>,
) -> ApiResult<(StatusCode, Json<LibraryEdition>)> {
    let row = uc::create_edition(&app, &p, &meta, id, edition_input(b)).await?;
    Ok((StatusCode::CREATED, Json(edition_dto(row))))
}

#[utoipa::path(patch, path = "/api/v1/library/editions/{id}", operation_id = "library_update_edition", tag = "library",
    params(("id" = Uuid, Path)), request_body = LibraryEditionSave, security(("session" = [])), responses(
    (status = 200, body = LibraryEdition, description = "Every field is sent."),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn update_edition(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<LibraryEditionSave>,
) -> ApiResult<Json<LibraryEdition>> {
    let row = uc::update_edition(&app, &p, &meta, id, edition_input(b)).await?;
    Ok(Json(edition_dto(row)))
}

#[utoipa::path(delete, path = "/api/v1/library/editions/{id}", operation_id = "library_delete_edition", tag = "library",
    params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 204),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`edition_in_use`: it has had text.")))]
pub async fn delete_edition(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<StatusCode> {
    uc::delete_edition(&app, &p, &meta, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct LibrarySectionCreate {
    /// The section this one is part of; none for the outermost level.
    pub parent_id: Option<Uuid>,
    /// The next free number when left out.
    pub number: Option<i32>,
    pub title: Option<String>,
    pub original_title: Option<String>,
}

#[utoipa::path(post, path = "/api/v1/library/works/{key}/sections", operation_id = "library_create_section", tag = "library",
    params(("key" = Uuid, Path, description = "The work's id.")), request_body = LibrarySectionCreate,
    security(("session" = [])), responses(
    (status = 201, body = LibrarySection, description = "`path` holds the new section's own step only."),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn create_section(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<LibrarySectionCreate>,
) -> ApiResult<(StatusCode, Json<LibrarySection>)> {
    let input = uc::SectionInput {
        parent_id: b.parent_id,
        number: b.number,
        title: b.title,
        original_title: b.original_title,
    };
    let row = uc::create_section(&app, &p, &meta, id, input).await?;
    let all = uc::Access {
        can_manage: true,
        can_submit: true,
    };
    Ok((StatusCode::CREATED, Json(row_dto(row, all))))
}

/// Fields left out are unchanged; `null` clears a title. The address stays.
#[derive(Deserialize, ToSchema)]
pub struct LibrarySectionUpdate {
    pub number: Option<i32>,
    #[serde(default, deserialize_with = "set")]
    pub title: Option<Option<String>>,
    #[serde(default, deserialize_with = "set")]
    pub original_title: Option<Option<String>>,
}

#[utoipa::path(patch, path = "/api/v1/library/sections/{id}", operation_id = "library_update_section", tag = "library",
    params(("id" = Uuid, Path)), request_body = LibrarySectionUpdate, security(("session" = [])), responses(
    (status = 200, body = LibrarySection, description = "`path` holds the section's own step only."),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn update_section(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<LibrarySectionUpdate>,
) -> ApiResult<Json<LibrarySection>> {
    let patch = uc::SectionPatch {
        number: b.number,
        title: b.title,
        original_title: b.original_title,
    };
    let row = uc::update_section(&app, &p, &meta, id, patch).await?;
    let all = uc::Access {
        can_manage: true,
        can_submit: true,
    };
    Ok(Json(row_dto(row, all)))
}

#[utoipa::path(delete, path = "/api/v1/library/sections/{id}", operation_id = "library_delete_section", tag = "library",
    params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 204),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`section_in_use`")))]
pub async fn delete_section(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<StatusCode> {
    uc::delete_section(&app, &p, &meta, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- chapter text ----------

#[derive(Serialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum LibraryRevisionStatus {
    /// Waiting for review.
    Pending,
    Published,
    Rejected,
    /// Its author sent a newer one before it was reviewed.
    Superseded,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryRevision {
    pub id: Uuid,
    /// The published revision it was written against.
    pub base_revision_id: Option<Uuid>,
    /// The text; left out of history entries.
    pub body: Option<String>,
    pub note: Option<String>,
    pub created_by_name: String,
    pub created_at: DateTime<Utc>,
    pub status: LibraryRevisionStatus,
    pub decision_note: Option<String>,
    /// This is what the public reads now.
    pub is_current: bool,
}

fn revision_dto(r: RevisionRow, with_body: bool) -> LibraryRevision {
    LibraryRevision {
        is_current: r.published_revision_id == Some(r.id),
        status: match r.decision.as_deref() {
            None => LibraryRevisionStatus::Pending,
            Some("published") => LibraryRevisionStatus::Published,
            Some("rejected") => LibraryRevisionStatus::Rejected,
            Some(_) => LibraryRevisionStatus::Superseded,
        },
        id: r.id,
        base_revision_id: r.base_revision_id,
        body: with_body.then_some(r.body),
        note: r.note,
        created_by_name: r.created_by_name,
        created_at: r.created_at,
        decision_note: r.decision_note,
    }
}

/// What is needed to write a chapter's text.
#[derive(Serialize, ToSchema)]
pub struct LibraryEditor {
    pub work: LibraryWork,
    pub editions: Vec<LibraryEdition>,
    /// The edition being written.
    pub edition: Option<LibraryEdition>,
    pub trail: Vec<LibrarySection>,
    pub published: Option<LibraryRevision>,
    /// The caller's own text still waiting for review.
    pub mine_pending: Option<LibraryRevision>,
    /// Newest first, without text. Moderators see everyone's; others their own and the published one.
    pub history: Vec<LibraryRevision>,
    /// The chapter's published text in another edition (the original when there is one), to work from.
    pub reference: Option<LibraryText>,
    pub access: LibraryAccess,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EditionQuery {
    /// An edition of the work.
    pub edition: Option<Uuid>,
}

#[utoipa::path(get, path = "/api/v1/library/sections/{id}/text", operation_id = "library_editor", tag = "library",
    params(("id" = Uuid, Path), EditionQuery), security(("session" = [])), responses(
    (status = 200, body = LibraryEditor, description = "Without `edition`, the work's first."),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json", description = "The caller may not send text."),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json", description = "Not a chapter.")))]
pub async fn editor(
    State(app): State<App>,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<EditionQuery>,
) -> ApiResult<Json<LibraryEditor>> {
    let v = uc::editor(&app, &p, id, q.edition).await?;
    let a = v.access;
    Ok(Json(LibraryEditor {
        work: work_dto(v.work),
        editions: v.editions.into_iter().map(edition_dto).collect(),
        edition: v.edition.map(edition_dto),
        reference: v.reference.map(text_dto),
        trail: sections_dto(v.trail, a),
        published: v.published.map(|r| revision_dto(r, true)),
        mine_pending: v.mine_pending.map(|r| revision_dto(r, true)),
        history: v.history.into_iter().map(|r| revision_dto(r, false)).collect(),
        access: access_dto(a),
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct LibraryTextSubmit {
    /// Which text of the work this is; the first edition when left out.
    pub edition_id: Option<Uuid>,
    /// The whole chapter. A line starting `[12]` or `[3-4]` begins a verse.
    #[serde(default)]
    pub body: String,
    /// The published revision this was written against; `null` for a chapter with none.
    pub base_revision_id: Option<Uuid>,
    pub note: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryTextSubmitted {
    pub revision_id: Uuid,
    /// `false`: it waits for review.
    pub published: bool,
}

#[utoipa::path(post, path = "/api/v1/library/sections/{id}/text", operation_id = "library_submit_text", tag = "library",
    params(("id" = Uuid, Path)), request_body = LibraryTextSubmit, security(("session" = [])), responses(
    (status = 201, body = LibraryTextSubmitted),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`stale_revision`"),
    (status = 422, body = Problem, content_type = "application/problem+json", description = "For `body`: `no_verses`, `verse_order`, `empty_verse`, `verse_out_of_range`, `unchanged`…"),
    (status = 429, body = Problem, content_type = "application/problem+json")))]
pub async fn submit(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<LibraryTextSubmit>,
) -> ApiResult<(StatusCode, Json<LibraryTextSubmitted>)> {
    let input = uc::Submission {
        edition_id: b.edition_id,
        body: b.body,
        base_revision_id: b.base_revision_id,
        note: b.note,
    };
    let done = uc::submit(&app, &p, &meta, id, input).await?;
    Ok((
        StatusCode::CREATED,
        Json(LibraryTextSubmitted {
            revision_id: done.revision_id,
            published: done.published,
        }),
    ))
}

#[utoipa::path(post, path = "/api/v1/library/sections/{id}/unpublish", operation_id = "library_unpublish", tag = "library",
    params(("id" = Uuid, Path), EditionQuery), security(("session" = [])), responses(
    (status = 204, description = "The chapter's text is no longer public, in that edition or in all of them; history stays."),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 409, body = Problem, content_type = "application/problem+json", description = "`no_published_text`")))]
pub async fn unpublish(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(q): ApiQuery<EditionQuery>,
) -> ApiResult<StatusCode> {
    uc::unpublish(&app, &p, &meta, id, q.edition).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- review ----------

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct QueueQuery {
    /// Only this work.
    pub work: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryWaiting {
    pub revision_id: Uuid,
    pub work: LibraryWork,
    /// Which text of the work it is.
    pub edition: LibraryEdition,
    /// The chapter and the sections above it.
    pub trail: Vec<LibrarySection>,
    pub note: Option<String>,
    pub created_by_name: String,
    pub created_at: DateTime<Utc>,
    /// The chapter already has published text.
    pub replaces: bool,
    /// The published text changed after this was written: it can only be rejected.
    pub stale: bool,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryQueue {
    /// By work, then reading order; at most 500.
    pub items: Vec<LibraryWaiting>,
    pub total: i64,
}

#[utoipa::path(get, path = "/api/v1/library/review", operation_id = "library_queue", tag = "library",
    params(QueueQuery), security(("session" = [])), responses(
    (status = 200, body = LibraryQueue),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json")))]
pub async fn queue(
    State(app): State<App>,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiQuery(q): ApiQuery<QueueQuery>,
) -> ApiResult<Json<LibraryQueue>> {
    let (rows, total) = uc::queue(&app, &p, q.work).await?;
    let all = uc::Access {
        can_manage: true,
        can_submit: true,
    };
    let items = rows
        .into_iter()
        .map(|w| LibraryWaiting {
            revision_id: w.row.revision_id,
            work: work_dto(w.work),
            edition: edition_dto(w.edition),
            trail: sections_dto(w.trail, all),
            note: w.row.note,
            created_by_name: w.row.created_by_name,
            created_at: w.row.created_at,
            replaces: w.row.replaces,
            stale: w.row.stale,
        })
        .collect();
    Ok(Json(LibraryQueue { items, total }))
}

#[derive(Serialize, ToSchema)]
pub struct LibraryRevisionView {
    pub revision: LibraryRevision,
    /// What is published now.
    pub current: Option<LibraryRevision>,
    /// From the published text to this one, line by line.
    pub changes: Vec<DiffHunk>,
}

#[utoipa::path(get, path = "/api/v1/library/revisions/{id}", operation_id = "library_revision", tag = "library",
    params(("id" = Uuid, Path)), security(("session" = [])), responses(
    (status = 200, body = LibraryRevisionView),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 404, body = Problem, content_type = "application/problem+json", description = "Also for someone else's revision, unless a moderator asks.")))]
pub async fn revision(
    State(app): State<App>,
    RequireUser(p): RequireUser,
    ApiPath(id): ApiPath<Uuid>,
) -> ApiResult<Json<LibraryRevisionView>> {
    let v = uc::revision(&app, &p, id).await?;
    Ok(Json(LibraryRevisionView {
        revision: revision_dto(v.revision, true),
        current: v.current.map(|r| revision_dto(r, true)),
        changes: v.changes.into_iter().map(hunk).collect(),
    }))
}

#[derive(Deserialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum LibraryAction {
    Publish,
    Reject,
}

#[derive(Deserialize, ToSchema)]
pub struct LibraryDecide {
    /// At most 200.
    pub revision_ids: Vec<Uuid>,
    pub action: LibraryAction,
    pub note: Option<String>,
}

#[derive(Serialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum LibraryOutcome {
    Done,
    /// The published text changed after this was written.
    Stale,
    /// Already decided.
    NotPending,
    NotFound,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryDecision {
    pub revision_id: Uuid,
    pub outcome: LibraryOutcome,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryDecided {
    pub results: Vec<LibraryDecision>,
}

#[utoipa::path(post, path = "/api/v1/library/review", operation_id = "library_decide", tag = "library",
    request_body = LibraryDecide, security(("session" = [])), responses(
    (status = 200, body = LibraryDecided, description = "One outcome per revision; one that fails does not stop the others."),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json")))]
pub async fn decide(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiJson(b): ApiJson<LibraryDecide>,
) -> ApiResult<Json<LibraryDecided>> {
    let action = match b.action {
        LibraryAction::Publish => uc::Action::Publish,
        LibraryAction::Reject => uc::Action::Reject,
    };
    let results = uc::decide(&app, &p, &meta, &b.revision_ids, action, b.note.as_deref()).await?;
    Ok(Json(LibraryDecided {
        results: results
            .into_iter()
            .map(|(revision_id, o)| LibraryDecision {
                revision_id,
                outcome: match o {
                    uc::Outcome::Done => LibraryOutcome::Done,
                    uc::Outcome::Stale => LibraryOutcome::Stale,
                    uc::Outcome::NotPending => LibraryOutcome::NotPending,
                    uc::Outcome::NotFound => LibraryOutcome::NotFound,
                },
            })
            .collect(),
    }))
}

// ---------- import ----------

#[derive(Deserialize, ToSchema)]
pub struct LibraryImportVerse {
    /// `12`, or `3-4` for verses printed together.
    pub number: String,
    pub text: String,
}

#[derive(Deserialize, ToSchema)]
pub struct LibraryImportEntry {
    /// Section numbers from the outermost level down.
    pub path: Vec<i32>,
    pub title: Option<String>,
    pub original_title: Option<String>,
    /// Lines before the first verse.
    pub preamble: Option<String>,
    /// Empty to only name a section.
    #[serde(default)]
    pub verses: Vec<LibraryImportVerse>,
}

#[derive(Deserialize, ToSchema)]
pub struct LibraryImport {
    /// The text the file is in; the work's first edition when left out.
    pub edition_id: Option<Uuid>,
    /// At most 100 per request, outer sections before their parts.
    pub chapters: Vec<LibraryImportEntry>,
    /// Check everything and report, but write nothing.
    #[serde(default)]
    pub dry_run: bool,
    /// Publish at once (where the policy lets the caller) instead of leaving the text for review.
    #[serde(default)]
    pub publish: bool,
}

#[derive(Serialize, ToSchema, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum LibraryImportStatus {
    /// Dry run: a chapter with no text would get this one.
    WouldCreate,
    /// Dry run: this would replace other text.
    WouldUpdate,
    Published,
    /// Saved, waiting for review.
    Pending,
    /// The section was named.
    Named,
    /// This exact text is already there.
    Unchanged,
    Failed,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryImportProblem {
    /// A stable code the web app turns into a message.
    pub code: String,
    /// The verse as the file numbers it.
    pub verse: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryImportResult {
    pub path: Vec<i32>,
    pub status: LibraryImportStatus,
    pub verses: usize,
    pub problems: Vec<LibraryImportProblem>,
}

#[derive(Serialize, ToSchema)]
pub struct LibraryImported {
    pub dry_run: bool,
    pub results: Vec<LibraryImportResult>,
}

#[utoipa::path(post, path = "/api/v1/library/works/{key}/import", operation_id = "library_import", tag = "library",
    params(("key" = Uuid, Path, description = "The work's id.")), request_body = LibraryImport,
    security(("session" = [])), responses(
    (status = 200, body = LibraryImported, description = "One result per entry, in order. A failed one does not stop the others."),
    (status = 401, body = Problem, content_type = "application/problem+json"),
    (status = 403, body = Problem, content_type = "application/problem+json", description = "Moderators and admins only."),
    (status = 404, body = Problem, content_type = "application/problem+json"),
    (status = 422, body = Problem, content_type = "application/problem+json", description = "Including `edition`: `required`.")))]
pub async fn import(
    State(app): State<App>,
    Meta(meta): Meta,
    RequireRole(p, ..): RequireRole<Moderator>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(b): ApiJson<LibraryImport>,
) -> ApiResult<Json<LibraryImported>> {
    let entries = b
        .chapters
        .into_iter()
        .map(|e| uc::Entry {
            path: e.path,
            title: e.title,
            original_title: e.original_title,
            preamble: e.preamble,
            verses: e.verses.into_iter().map(|v| (v.number, v.text)).collect(),
        })
        .collect();
    let results = uc::import(&app, &p, &meta, id, b.edition_id, entries, b.dry_run, b.publish).await?;
    Ok(Json(LibraryImported {
        dry_run: b.dry_run,
        results: results
            .into_iter()
            .map(|r| LibraryImportResult {
                path: r.path,
                status: match r.status {
                    uc::Status::WouldCreate => LibraryImportStatus::WouldCreate,
                    uc::Status::WouldUpdate => LibraryImportStatus::WouldUpdate,
                    uc::Status::Published => LibraryImportStatus::Published,
                    uc::Status::Pending => LibraryImportStatus::Pending,
                    uc::Status::Named => LibraryImportStatus::Named,
                    uc::Status::Unchanged => LibraryImportStatus::Unchanged,
                    uc::Status::Failed => LibraryImportStatus::Failed,
                },
                verses: r.verses,
                problems: r
                    .problems
                    .into_iter()
                    .map(|p| LibraryImportProblem {
                        code: p.code.into(),
                        verse: p.verse,
                    })
                    .collect(),
            })
            .collect(),
    }))
}
