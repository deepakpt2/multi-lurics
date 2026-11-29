//! The Library: long works read a chapter at a time.
//!
//! Anyone reads published chapters. Moderators make works, sections and editions, import and review.
//! Who may send chapter text, and whose text skips review, comes from the `library_policy` setting, so
//! opening the Library to members is a change of setting: their text then waits for a moderator.

use crate::catalogue::{record, snapshot};
use crate::{authz, community, App, AppError, RequestMeta};
use chrono::{DateTime, Utc};
use domain::library::{self as dl, Chapter, Policy, Verse};
use domain::slug::SlugPolicy;
use domain::{catalogue as dc, lyrics as dly, DomainError, Principal, Role, Violations};
use infrastructure::library as repo;
use infrastructure::library::{
    EditionData, EditionRow, NewSection, PendingRow, RevisionRow, SectionRow, WorkData, WorkRow,
};
use infrastructure::passages::{self, UsedInRow};
use infrastructure::{browse, catalogue as catalogue_repo, images as image_repo};
use infrastructure::{localization as loc, lyrics as lyrics_repo, seo, AppTx};
use sqlx::PgConnection;
use std::collections::{hash_map::Entry as MapEntry, HashMap, HashSet};
use uuid::Uuid;

const POLICY_KEY: &str = "library_policy";
/// Chapters per import request. The web app sends a big file in several requests.
pub const MAX_IMPORT: usize = 100;
/// Revisions decided in one request.
pub const MAX_DECISIONS: usize = 200;
/// Editions read side by side in one request.
pub const MAX_COLUMNS: usize = 6;
/// Editions of one work.
const MAX_EDITIONS: usize = 60;
/// Songs listed under a chapter.
const USED_IN_LIMIT: i64 = 200;
const REVIEW_LIMIT: i64 = 500;
const IMPORT_NOTE: &str = "Bulk import";

fn invalid(field: &'static str, code: &'static str) -> AppError {
    DomainError::invalid(field, code).into()
}

const NOT_FOUND_WORK: AppError = AppError::NotFound { entity: "work" };
const NOT_FOUND_SECTION: AppError = AppError::NotFound { entity: "section" };
const NOT_FOUND_EDITION: AppError = AppError::NotFound { entity: "edition" };

// ---------- who may do what ----------

#[derive(Debug, Clone, Copy, Default)]
pub struct Access {
    /// Works, sections, editions, import and review.
    pub can_manage: bool,
    /// Sending chapter text.
    pub can_submit: bool,
}

async fn policy(conn: &mut PgConnection) -> Result<Policy, AppError> {
    let value = lyrics_repo::get_setting(conn, POLICY_KEY)
        .await?
        .ok_or_else(|| anyhow::anyhow!("the library_policy setting is missing"))?;
    Ok(serde_json::from_value(value).map_err(anyhow::Error::from)?)
}

fn access_of(policy: &Policy, p: Option<&Principal>) -> Access {
    Access {
        can_manage: p.is_some_and(|p| p.has_role(Role::Moderator)),
        can_submit: p.is_some_and(|p| policy.may_submit(p)),
    }
}

pub async fn access(app: &App, p: Option<&Principal>) -> Result<Access, AppError> {
    let mut conn = app.pool.acquire().await?;
    Ok(access_of(&policy(&mut conn).await?, p))
}

// ---------- the tree ----------

/// A section with its address inside the work.
#[derive(Debug, Clone)]
pub struct Node {
    pub row: SectionRow,
    /// Slugs from the outermost section down, joined with `/`.
    pub path: String,
    /// Whether it, or anything under it, can be read by the public.
    pub readable: bool,
}

/// Sections in reading order (each followed by its parts).
pub(crate) fn tree(rows: Vec<SectionRow>) -> Vec<Node> {
    let mut children: HashMap<Option<Uuid>, Vec<SectionRow>> = HashMap::new();
    for r in rows {
        children.entry(r.parent_id).or_default().push(r);
    }
    fn walk(
        parent: Option<Uuid>,
        prefix: &str,
        children: &mut HashMap<Option<Uuid>, Vec<SectionRow>>,
        out: &mut Vec<Node>,
    ) -> bool {
        let mut any = false;
        for row in children.remove(&parent).unwrap_or_default() {
            let path = if prefix.is_empty() {
                row.slug.clone()
            } else {
                format!("{prefix}/{}", row.slug)
            };
            let at = out.len();
            let id = row.id;
            let own = row.published_at.is_some();
            out.push(Node {
                row,
                path: path.clone(),
                readable: own,
            });
            let below = walk(Some(id), &path, children, out);
            out[at].readable = own || below;
            any |= own || below;
        }
        any
    }
    let mut out = Vec::new();
    walk(None, "", &mut children, &mut out);
    out
}

/// What the caller sees of a work: someone who may send text sees empty sections too; everyone else only
/// what can be read.
async fn visible(conn: &mut PgConnection, access: Access, work: &WorkRow) -> Result<Vec<Node>, AppError> {
    let nodes = tree(repo::sections(conn, work.id).await?);
    Ok(if access.can_submit {
        nodes
    } else {
        nodes.into_iter().filter(|n| n.readable).collect()
    })
}

/// Someone who may send text sees every edition; everyone else those with something to read.
async fn visible_editions(conn: &mut PgConnection, access: Access, work_id: Uuid) -> Result<Vec<EditionRow>, AppError> {
    let mut rows = repo::editions(conn, work_id).await?;
    if !access.can_submit {
        rows.retain(|e| e.chapters > 0);
    }
    Ok(rows)
}

fn may_see(access: Access, w: &WorkRow) -> bool {
    access.can_manage || (!w.hidden && (access.can_submit || w.chapters > 0))
}

pub async fn works(app: &App, p: Option<&Principal>) -> Result<(Vec<WorkRow>, Access), AppError> {
    let mut conn = app.pool.acquire().await?;
    let access = access_of(&policy(&mut conn).await?, p);
    let mut rows = repo::works(&mut conn).await?;
    rows.retain(|w| may_see(access, w));
    Ok((rows, access))
}

pub struct WorkView {
    pub work: WorkRow,
    /// The texts the caller may see, the one read by default first.
    pub editions: Vec<EditionRow>,
    pub sections: Vec<Node>,
    pub access: Access,
}

async fn find_work(conn: &mut PgConnection, access: Access, slug: &str) -> Result<WorkRow, AppError> {
    repo::work_by_slug(conn, slug)
        .await?
        .filter(|w| may_see(access, w))
        .ok_or(NOT_FOUND_WORK)
}

pub async fn work(app: &App, p: Option<&Principal>, slug: &str) -> Result<WorkView, AppError> {
    let mut conn = app.pool.acquire().await?;
    let access = access_of(&policy(&mut conn).await?, p);
    let work = find_work(&mut conn, access, slug).await?;
    let sections = visible(&mut conn, access, &work).await?;
    let editions = visible_editions(&mut conn, access, work.id).await?;
    Ok(WorkView {
        work,
        editions,
        sections,
        access,
    })
}

pub struct Text {
    pub edition_id: Uuid,
    pub revision_id: Uuid,
    pub chapter: Chapter,
    pub published_at: Option<DateTime<Utc>>,
}

fn text_of(r: RevisionRow, published_at: Option<DateTime<Utc>>) -> Result<Text, AppError> {
    Ok(Text {
        edition_id: r.edition_id,
        revision_id: r.id,
        chapter: dl::parse(&r.body)
            .map_err(|e| anyhow::anyhow!("published revision {} does not parse: {e:?}", r.id))?,
        published_at,
    })
}

pub struct SectionView {
    pub work: WorkRow,
    /// The texts of the work the caller may see, the one read by default first.
    pub editions: Vec<EditionRow>,
    /// The sections above this one, outermost first, then this one.
    pub trail: Vec<Node>,
    /// Its parts, in reading order; empty for a chapter.
    pub children: Vec<Node>,
    /// The editions this chapter has published text in.
    pub published_editions: Vec<Uuid>,
    /// A chapter's published text in the editions asked for, in that order; those without one are left
    /// out. With none asked for, the first edition that has text.
    pub texts: Vec<Text>,
    /// The chapters before and after, across section boundaries.
    pub previous: Option<Vec<Node>>,
    pub next: Option<Vec<Node>>,
    /// Public songs that link to this chapter.
    pub used_in: Vec<UsedInRow>,
    pub access: Access,
}

/// A node with everything above it.
pub(crate) fn trail(nodes: &[Node], id: Uuid) -> Vec<Node> {
    let by_id: HashMap<Uuid, &Node> = nodes.iter().map(|n| (n.row.id, n)).collect();
    let mut out = Vec::new();
    let mut at = Some(id);
    while let Some(n) = at.and_then(|id| by_id.get(&id)) {
        out.push((*n).clone());
        at = n.row.parent_id;
    }
    out.reverse();
    out
}

pub async fn section(
    app: &App,
    p: Option<&Principal>,
    slug: &str,
    path: &str,
    wanted: &[Uuid],
) -> Result<SectionView, AppError> {
    if wanted.len() > MAX_COLUMNS {
        return Err(invalid("editions", "too_many"));
    }
    let mut conn = app.pool.acquire().await?;
    let access = access_of(&policy(&mut conn).await?, p);
    let work = find_work(&mut conn, access, slug).await?;
    let nodes = visible(&mut conn, access, &work).await?;
    let at = nodes.iter().position(|n| n.path == path).ok_or(NOT_FOUND_SECTION)?;
    let id = nodes[at].row.id;
    let editions = visible_editions(&mut conn, access, work.id).await?;
    let is_chapter = nodes[at].row.depth as usize == work.levels.len();
    let mut found: HashMap<Uuid, RevisionRow> = HashMap::new();
    if is_chapter {
        for r in repo::published_all(&mut conn, id).await? {
            found.insert(r.edition_id, r);
        }
    }
    let published_editions: Vec<Uuid> = editions
        .iter()
        .map(|e| e.id)
        .filter(|e| found.contains_key(e))
        .collect();
    // Ids of editions the work does not have are ignored, so an old shared address still opens.
    let mut asked: Vec<Uuid> = Vec::new();
    for w in wanted {
        if editions.iter().any(|e| e.id == *w) && !asked.contains(w) {
            asked.push(*w);
        }
    }
    if asked.is_empty() {
        asked.extend(published_editions.first());
    }
    let published_at = nodes[at].row.published_at;
    let texts = asked
        .iter()
        .filter_map(|e| found.remove(e))
        .map(|r| text_of(r, published_at))
        .collect::<Result<Vec<_>, _>>()?;
    // Reading moves between chapters that have something to read.
    let readable = |n: &&Node| n.row.published_at.is_some();
    let (previous, next) = if is_chapter {
        (
            nodes[..at].iter().rev().find(readable).map(|n| trail(&nodes, n.row.id)),
            nodes[at + 1..].iter().find(readable).map(|n| trail(&nodes, n.row.id)),
        )
    } else {
        (None, None)
    };
    let used_in = if published_editions.is_empty() {
        Vec::new()
    } else {
        passages::used_in(&mut conn, id, USED_IN_LIMIT).await?
    };
    Ok(SectionView {
        used_in,
        trail: trail(&nodes, id),
        children: nodes.iter().filter(|n| n.row.parent_id == Some(id)).cloned().collect(),
        work,
        editions,
        published_editions,
        texts,
        previous,
        next,
        access,
    })
}

pub struct SitemapPage {
    pub total: i64,
    pub page_size: i64,
    pub pages: i64,
    /// `work` or `work/section/…`, with when its text last changed.
    pub items: Vec<(String, DateTime<Utc>)>,
}

/// Addresses for the sitemap: every readable work and section, in a stable order, a page at a time.
pub async fn sitemap(app: &App, page: i64) -> Result<SitemapPage, AppError> {
    if page < 0 {
        return Err(invalid("page", "out_of_range"));
    }
    let mut conn = app.pool.acquire().await?;
    let size = seo::load_config(&mut conn).await?.sitemap_page_size;
    let mut all = Vec::new();
    for w in repo::works(&mut conn).await? {
        if w.hidden || w.chapters == 0 {
            continue;
        }
        let nodes = tree(repo::sections(&mut conn, w.id).await?);
        // A section changed when the newest chapter under it did.
        let mut changed: HashMap<Uuid, DateTime<Utc>> = HashMap::new();
        for n in nodes.iter().rev() {
            let at = n.row.published_at.or_else(|| changed.get(&n.row.id).copied());
            if let (Some(at), Some(parent)) = (at, n.row.parent_id) {
                let newest = changed.entry(parent).or_insert(at);
                *newest = (*newest).max(at);
            }
        }
        let at = |n: &Node| n.row.published_at.or_else(|| changed.get(&n.row.id).copied());
        let latest = nodes.iter().filter_map(at).max().unwrap_or(w.updated_at);
        all.push((w.slug.clone(), latest.max(w.updated_at)));
        for n in nodes.iter().filter(|n| n.readable) {
            all.push((format!("{}/{}", w.slug, n.path), at(n).unwrap_or(w.updated_at)));
        }
    }
    let total = all.len() as i64;
    let items = all
        .into_iter()
        .skip(page.saturating_mul(size) as usize)
        .take(size as usize)
        .collect();
    Ok(SitemapPage {
        total,
        page_size: size,
        pages: (total + size - 1) / size,
        items,
    })
}

// ---------- works ----------

#[derive(Debug, Clone, Default)]
pub struct WorkInput {
    pub title: Option<String>,
    pub original_title: Option<Option<String>>,
    pub description: Option<Option<String>>,
    pub religion: Option<Option<String>>,
    pub author: Option<Option<String>>,
    pub category: Option<Option<String>>,
    /// A deity's name; an existing one is used when the text means it.
    pub deity: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    /// `(language, name)`.
    pub names: Option<Vec<(String, String)>>,
    pub language: Option<String>,
    pub levels: Option<Vec<String>>,
    pub hidden: Option<bool>,
}

struct Checked {
    title: String,
    original_title: Option<String>,
    description: Option<String>,
    religion: Option<String>,
    author: Option<String>,
    category: Option<String>,
    /// `None`: keep what the work has.
    deity: Option<Option<String>>,
    tags: Option<Vec<String>>,
    names: Option<Vec<(Uuid, String)>>,
    language_id: Uuid,
    levels: Vec<String>,
}

impl Checked {
    fn data(&self, deity_id: Option<Uuid>) -> WorkData<'_> {
        WorkData {
            author: self.author.as_deref(),
            category: self.category.as_deref(),
            deity_id,
            title: &self.title,
            original_title: self.original_title.as_deref(),
            description: self.description.as_deref(),
            religion: self.religion.as_deref(),
            language_id: self.language_id,
            levels: &self.levels,
        }
    }
}

fn optional_title(v: &mut Violations, field: &'static str, raw: Option<&str>) -> Option<String> {
    match raw.map(str::trim) {
        None | Some("") => None,
        Some(s) => v.check(dc::title(field, s)),
    }
}

fn description(v: &mut Violations, raw: Option<&str>) -> Option<String> {
    let s = raw?.replace("\r\n", "\n").replace('\r', "\n");
    let s = s.trim();
    if s.chars().count() > 2000 {
        v.push("description", "too_long");
    } else if s.chars().any(|c| c.is_control() && c != '\n') {
        v.push("description", "invalid_characters");
    }
    (!s.is_empty()).then(|| s.to_owned())
}

/// An optional line of at most 200 characters.
fn short(v: &mut Violations, field: &'static str, raw: Option<&str>) -> Option<String> {
    let s = optional_title(v, field, raw)?;
    if s.chars().count() > 200 {
        v.push(field, "too_long");
    }
    Some(s)
}

/// Names in other languages: each language once. Rows left wholly blank are dropped.
async fn check_names(
    conn: &mut PgConnection,
    v: &mut Violations,
    raw: Vec<(String, String)>,
) -> Result<Vec<(Uuid, String)>, AppError> {
    let mut out: Vec<(Uuid, String)> = Vec::new();
    let rows: Vec<_> = raw
        .into_iter()
        .map(|(l, n)| (l.trim().to_owned(), n.trim().to_owned()))
        .filter(|(l, n)| !l.is_empty() || !n.is_empty())
        .collect();
    if rows.len() > dl::MAX_NAMES {
        v.push("names", "too_many");
        return Ok(out);
    }
    for (code, name) in rows {
        if code.is_empty() || name.is_empty() {
            v.push("names", "required");
            continue;
        }
        let Some(language) = loc::find_language(conn, &code).await? else {
            v.push("names", "unknown_language");
            continue;
        };
        if out.iter().any(|(id, _)| *id == language.id) {
            v.push("names", "taken");
            continue;
        }
        if let Some(name) = v.check(dc::title("names", &name)) {
            out.push((language.id, name));
        }
    }
    Ok(out)
}

/// Settles which deity and tags the work's text means (existing ones where they match, as for songs),
/// gives each a Browse address, and saves the tags and names that were sent. Returns the deity.
async fn settle_terms(
    tx: &mut PgConnection,
    p: &Principal,
    c: &Checked,
    current_deity: Option<Uuid>,
) -> Result<(Option<Uuid>, Option<Vec<Uuid>>), AppError> {
    let deity = match &c.deity {
        None => current_deity,
        Some(None) => None,
        Some(Some(name)) => Some(catalogue_repo::resolve_term(tx, "deity", name, p.user_id).await?.0),
    };
    let tags = match &c.tags {
        None => None,
        Some(names) => {
            let mut ids = Vec::new();
            for name in names {
                ids.push(catalogue_repo::resolve_term(tx, "tag", name, p.user_id).await?.0);
            }
            Some(ids)
        }
    };
    if let Some(id) = deity {
        browse::sync_slug(tx, "deity", id).await?;
    }
    for id in tags.iter().flatten() {
        browse::sync_slug(tx, "tag", *id).await?;
    }
    Ok((deity, tags))
}

async fn save_lists(
    tx: &mut PgConnection,
    work_id: Uuid,
    c: &Checked,
    tags: Option<Vec<Uuid>>,
) -> Result<(), AppError> {
    if let Some(tags) = tags {
        repo::set_work_tags(tx, work_id, &tags).await?;
    }
    if let Some(names) = &c.names {
        repo::set_work_names(tx, work_id, names).await?;
    }
    Ok(())
}

/// The work as it would be after the change.
async fn check_work(conn: &mut PgConnection, i: WorkInput, base: Option<&WorkRow>) -> Result<Checked, AppError> {
    let mut v = Violations::default();
    let title = v.check(dc::title(
        "title",
        &i.title
            .unwrap_or_else(|| base.map_or_else(String::new, |w| w.title.clone())),
    ));
    let original = i
        .original_title
        .unwrap_or_else(|| base.and_then(|w| w.original_title.clone()));
    let original_title = optional_title(&mut v, "original_title", original.as_deref());
    let text = i
        .description
        .unwrap_or_else(|| base.and_then(|w| w.description.clone()));
    let description = description(&mut v, text.as_deref());
    let religion = i.religion.unwrap_or_else(|| base.and_then(|w| w.religion.clone()));
    let religion = v.check(dc::religion("religion", religion.as_deref())).flatten();
    let author = i.author.unwrap_or_else(|| base.and_then(|w| w.author.clone()));
    let author = short(&mut v, "author", author.as_deref());
    let category = i.category.unwrap_or_else(|| base.and_then(|w| w.category.clone()));
    let category = category.map(|c| c.trim().to_owned()).filter(|c| !c.is_empty());
    if category.as_deref().is_some_and(|c| !dl::CATEGORIES.contains(&c)) {
        v.push("category", "invalid_value");
    }
    let deity = match i.deity {
        None => None,
        Some(raw) => v
            .check(dc::short_name("deity", raw.as_deref()))
            .map(Some)
            .unwrap_or(None),
    };
    let tags = match i.tags {
        None => None,
        Some(raw) => v.check(dc::tags("tags", &raw)),
    };
    let names = match i.names {
        None => None,
        Some(raw) => Some(check_names(conn, &mut v, raw).await?),
    };
    let code = i
        .language
        .unwrap_or_else(|| base.map_or_else(String::new, |w| w.language.clone()));
    let language = match code.trim() {
        "" => {
            v.push("language", "required");
            None
        }
        code => {
            let found = loc::find_language(conn, code).await?;
            if found.is_none() {
                v.push("language", "unknown_language");
            }
            found
        }
    };
    let levels: Vec<String> = i
        .levels
        .unwrap_or_else(|| base.map_or_else(Vec::new, |w| w.levels.clone()))
        .iter()
        .map(|l| l.trim().to_owned())
        .collect();
    if levels.is_empty() {
        v.push("levels", "required");
    } else if levels.len() > dl::MAX_LEVELS {
        v.push("levels", "too_many");
    } else if levels.iter().any(|l| l.is_empty()) {
        v.push("levels", "required");
    } else if levels
        .iter()
        .any(|l| l.chars().count() > 40 || l.chars().any(char::is_control))
    {
        v.push("levels", "invalid_value");
    }
    v.finish()?;
    match (title, language) {
        (Some(title), Some(language)) => Ok(Checked {
            title,
            original_title,
            description,
            religion,
            author,
            category,
            deity,
            tags,
            names,
            language_id: language.id,
            levels,
        }),
        _ => Err(anyhow::anyhow!("a checked work is incomplete").into()),
    }
}

/// `base`, or the first of `base-2`, `base-3`… that is free.
fn numbered(base: &str, n: u32) -> String {
    if n == 1 {
        base.to_owned()
    } else {
        format!("{base}-{n}")
    }
}

/// An address step made from an English title; `None` when the title has no Latin letters or digits.
fn slug_of(title: &str) -> Option<String> {
    let policy = SlugPolicy {
        max_length: 70,
        ..SlugPolicy::default()
    };
    // Marks the Latin folding leaves behind are not part of an address.
    let slug: String = policy
        .slugify(title)?
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let slug = slug.trim_matches('-').to_owned();
    (!slug.is_empty()).then_some(slug)
}

pub async fn create_work(app: &App, p: &Principal, meta: &RequestMeta, i: WorkInput) -> Result<WorkRow, AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let c = check_work(&mut tx, i, None).await?;
    let base = slug_of(&c.title).ok_or_else(|| invalid("title", "needs_latin"))?;
    let mut n = 1;
    let mut slug = numbered(&base, n);
    while repo::work_slug_taken(&mut tx, &slug).await? {
        n += 1;
        slug = numbered(&base, n);
    }
    let (deity, tags) = settle_terms(&mut tx, p, &c, None).await?;
    let id = repo::insert_work(&mut tx, &slug, &c.data(deity), p.user_id).await?;
    save_lists(&mut tx, id, &c, tags).await?;
    record(
        &mut tx,
        p,
        meta,
        "library.work_create",
        "library_work",
        id,
        None,
        snapshot(&serde_json::json!({ "slug": slug, "title": c.title })),
    )
    .await?;
    let row = repo::work(&mut tx, id).await?.ok_or(NOT_FOUND_WORK)?;
    tx.commit().await?;
    Ok(row)
}

fn work_snapshot(w: &WorkRow) -> Option<serde_json::Value> {
    snapshot(&serde_json::json!({
        "title": w.title, "original_title": w.original_title, "levels": w.levels, "hidden": w.hidden, "version": w.version,
        "author": w.author, "category": w.category,
        "deity": w.deity.as_ref().map(|d| &d.name),
        "tags": w.tags.iter().map(|t| &t.name).collect::<Vec<_>>(),
        "names": w.names.iter().map(|n| (&n.language, &n.name)).collect::<Vec<_>>(),
    }))
}

pub async fn update_work(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: i32,
    i: WorkInput,
) -> Result<WorkRow, AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    if !repo::lock_work(&mut tx, id).await? {
        return Err(NOT_FOUND_WORK);
    }
    let before = repo::work(&mut tx, id).await?.ok_or(NOT_FOUND_WORK)?;
    if before.version != expected_version {
        return Err(AppError::StaleVersion {
            current_version: before.version,
        });
    }
    let hidden = i.hidden.unwrap_or(before.hidden);
    let c = check_work(&mut tx, i, Some(&before)).await?;
    // Levels can be renamed at any time; their number is fixed once there are sections.
    if c.levels.len() != before.levels.len() && !repo::sections(&mut tx, id).await?.is_empty() {
        return Err(invalid("levels", "has_sections"));
    }
    let (deity, tags) = settle_terms(&mut tx, p, &c, before.deity.as_ref().map(|d| d.id)).await?;
    repo::update_work(&mut tx, id, &c.data(deity), hidden).await?;
    save_lists(&mut tx, id, &c, tags).await?;
    passages::refresh_songs(&mut tx, id).await?;
    let after = repo::work(&mut tx, id).await?.ok_or(NOT_FOUND_WORK)?;
    record(
        &mut tx,
        p,
        meta,
        "library.work_update",
        "library_work",
        id,
        work_snapshot(&before),
        work_snapshot(&after),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Removes a work made by mistake. One that ever had text can only be hidden.
pub async fn delete_work(app: &App, p: &Principal, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    if !repo::lock_work(&mut tx, id).await? {
        return Err(NOT_FOUND_WORK);
    }
    let before = repo::work(&mut tx, id).await?.ok_or(NOT_FOUND_WORK)?;
    if repo::work_has_text(&mut tx, id).await? {
        return Err(AppError::Taken {
            code: "has_text",
            existing_id: None,
        });
    }
    repo::delete_work(&mut tx, id).await?;
    let pictures = image_repo::discard(&mut tx, "library_work", id).await?;
    record(
        &mut tx,
        p,
        meta,
        "library.work_delete",
        "library_work",
        id,
        work_snapshot(&before),
        None,
    )
    .await?;
    tx.commit().await?;
    for picture in pictures {
        let _ = app.media.delete_prefix(&picture.to_string()).await;
    }
    Ok(())
}

/// Whether `p` may give this work a cover (the rule for sending its text), and whether it shows at once.
pub(crate) async fn cover_rights(conn: &mut PgConnection, p: &Principal, work_id: Uuid) -> Result<bool, AppError> {
    let policy = policy(conn).await?;
    if !policy.may_submit(p) {
        return Err(AppError::Forbidden);
    }
    repo::work(conn, work_id)
        .await?
        .filter(|w| may_see(access_of(&policy, Some(p)), w))
        .ok_or(NOT_FOUND_WORK)?;
    Ok(policy.auto_publishes(p))
}

// ---------- editions ----------

#[derive(Debug, Clone, Default)]
pub struct EditionInput {
    pub kind: String,
    pub language: String,
    /// The language's usual script when blank.
    pub script: String,
    pub name: String,
    pub source: String,
    pub licence: String,
    /// Who translated or prepared this text; blank means unsaid.
    pub translator: String,
    pub year: Option<i32>,
}

struct CheckedEdition {
    kind: String,
    language_id: Uuid,
    script_id: Uuid,
    name: String,
    source: String,
    licence: String,
    translator: Option<String>,
    year: Option<i16>,
}

impl CheckedEdition {
    fn data(&self) -> EditionData<'_> {
        EditionData {
            kind: &self.kind,
            language_id: self.language_id,
            script_id: self.script_id,
            name: &self.name,
            source: &self.source,
            licence: &self.licence,
            translator: self.translator.as_deref(),
            year: self.year,
        }
    }
}

async fn check_edition(conn: &mut PgConnection, i: &EditionInput) -> Result<CheckedEdition, AppError> {
    let mut v = Violations::default();
    let kind = i.kind.trim();
    if dly::ContributionType::parse(kind).is_none() {
        v.push("type", if kind.is_empty() { "required" } else { "invalid_choice" });
    }
    let language = match i.language.trim() {
        "" => {
            v.push("language", "required");
            None
        }
        code => {
            let found = loc::find_language(conn, code).await?;
            if found.is_none() {
                v.push("language", "unknown_language");
            }
            found
        }
    };
    let code = Some(i.script.trim())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| language.as_ref().and_then(|l| l.default_script.clone()));
    let script = match code {
        None => {
            v.push("script", "required");
            None
        }
        Some(code) => {
            let found = loc::find_script(conn, &code).await?;
            if found.is_none() {
                v.push("script", "unknown_script");
            }
            found
        }
    };
    let name = v.check(dc::title("name", &i.name));
    let source = v.check(dc::title("source", &i.source));
    if source.as_deref().is_some_and(|s| s.chars().count() > 500) {
        v.push("source", "too_long");
    }
    let licence = v.check(dc::title("licence", &i.licence));
    if name.as_deref().is_some_and(|s| s.chars().count() > 200) {
        v.push("name", "too_long");
    }
    if licence.as_deref().is_some_and(|s| s.chars().count() > 200) {
        v.push("licence", "too_long");
    }
    let translator = short(&mut v, "translator", Some(&i.translator));
    let year = v.check(dc::year("year", i.year)).flatten();
    v.finish()?;
    let (Some(language), Some(script), Some(name), Some(source), Some(licence)) =
        (language, script, name, source, licence)
    else {
        return Err(anyhow::anyhow!("a checked edition is incomplete").into());
    };
    Ok(CheckedEdition {
        kind: kind.to_owned(),
        language_id: language.id,
        script_id: script.id,
        name,
        source,
        licence,
        translator,
        year,
    })
}

async fn record_edition(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    action: &str,
    id: Uuid,
    before: Option<&EditionRow>,
    after: Option<&EditionRow>,
) -> Result<(), AppError> {
    let shown = |e: Option<&EditionRow>| {
        e.and_then(|e| {
            snapshot(&serde_json::json!({
                "type": e.kind, "language": e.language, "script": e.script,
                "name": e.name, "source": e.source, "licence": e.licence,
                "translator": e.translator, "year": e.year,
            }))
        })
    };
    record(
        conn,
        p,
        meta,
        action,
        "library_edition",
        id,
        shown(before),
        shown(after),
    )
    .await?;
    Ok(())
}

/// Adds a text to a work: its original, a translation or a transliteration. Open to whoever may send
/// chapter text; nothing shows to readers until text in it is published.
pub async fn create_edition(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    work_id: Uuid,
    i: EditionInput,
) -> Result<EditionRow, AppError> {
    let mut conn = app.pool.acquire().await?;
    let policy = policy(&mut conn).await?;
    if !policy.may_submit(p) {
        return Err(AppError::Forbidden);
    }
    drop(conn);
    community::throttle_member(app, p, "contribute").await?;
    let mut tx = AppTx::begin(&app.pool).await?;
    if !repo::lock_work(&mut tx, work_id).await? {
        return Err(NOT_FOUND_WORK);
    }
    repo::work(&mut tx, work_id)
        .await?
        .filter(|w| may_see(access_of(&policy, Some(p)), w))
        .ok_or(NOT_FOUND_WORK)?;
    let c = check_edition(&mut tx, &i).await?;
    if repo::editions(&mut tx, work_id).await?.len() >= MAX_EDITIONS {
        return Err(invalid("name", "too_many"));
    }
    if repo::edition_taken(&mut tx, work_id, &c.data(), None).await? {
        return Err(invalid("name", "taken"));
    }
    let id = repo::insert_edition(&mut tx, work_id, &c.data(), p.user_id).await?;
    let row = repo::edition(&mut tx, id).await?.ok_or(NOT_FOUND_EDITION)?;
    record_edition(&mut tx, p, meta, "library.edition_create", id, None, Some(&row)).await?;
    tx.commit().await?;
    Ok(row)
}

/// The edition, with its work locked.
async fn lock_edition(tx: &mut PgConnection, id: Uuid) -> Result<EditionRow, AppError> {
    let found = repo::edition(tx, id).await?.ok_or(NOT_FOUND_EDITION)?;
    repo::lock_work(tx, found.work_id).await?;
    repo::edition(tx, id).await?.ok_or(NOT_FOUND_EDITION)
}

/// Corrects which text an edition is, and where it came from. Moderators only.
pub async fn update_edition(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    id: Uuid,
    i: EditionInput,
) -> Result<EditionRow, AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let before = lock_edition(&mut tx, id).await?;
    let c = check_edition(&mut tx, &i).await?;
    if repo::edition_taken(&mut tx, before.work_id, &c.data(), Some(id)).await? {
        return Err(invalid("name", "taken"));
    }
    repo::update_edition(&mut tx, id, &c.data()).await?;
    let after = repo::edition(&mut tx, id).await?.ok_or(NOT_FOUND_EDITION)?;
    record_edition(
        &mut tx,
        p,
        meta,
        "library.edition_save",
        id,
        Some(&before),
        Some(&after),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Removes an edition made by mistake. One that ever had text stays.
pub async fn delete_edition(app: &App, p: &Principal, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let before = lock_edition(&mut tx, id).await?;
    if repo::edition_has_text(&mut tx, id).await? {
        return Err(AppError::Taken {
            code: "edition_in_use",
            existing_id: None,
        });
    }
    repo::delete_edition(&mut tx, id).await?;
    record_edition(&mut tx, p, meta, "library.edition_delete", id, Some(&before), None).await?;
    tx.commit().await?;
    Ok(())
}

// ---------- sections ----------

#[derive(Debug, Clone, Default)]
pub struct SectionInput {
    pub parent_id: Option<Uuid>,
    /// The next free number when left out.
    pub number: Option<i32>,
    pub title: Option<String>,
    pub original_title: Option<String>,
}

const MAX_NUMBER: i32 = 100_000;

/// Makes a section under `parent`. A named section above chapter level is addressed by its name; chapters,
/// and anything unnamed, by number.
#[allow(clippy::too_many_arguments)]
async fn add_section(
    tx: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    work: &WorkRow,
    parent: Option<&SectionRow>,
    number: i32,
    title: Option<&str>,
    original_title: Option<&str>,
) -> Result<Uuid, AppError> {
    let depth = parent.map_or(1, |s| s.depth + 1);
    let parent_id = parent.map(|s| s.id);
    let is_chapter = depth as usize == work.levels.len();
    let base = title
        .filter(|_| !is_chapter)
        .and_then(slug_of)
        .unwrap_or_else(|| number.to_string());
    let mut n = 1;
    let mut slug = numbered(&base, n);
    while repo::section_slug_taken(tx, work.id, parent_id, &slug).await? {
        n += 1;
        slug = numbered(&base, n);
    }
    let id = repo::insert_section(
        tx,
        &NewSection {
            work_id: work.id,
            parent_id,
            depth,
            number,
            slug: &slug,
            title,
            original_title,
        },
        p.user_id,
    )
    .await?;
    record(
        tx,
        p,
        meta,
        "library.section_create",
        "library_section",
        id,
        None,
        snapshot(&serde_json::json!({ "work": work.slug, "slug": slug, "number": number, "title": title })),
    )
    .await?;
    Ok(id)
}

pub async fn create_section(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    work_id: Uuid,
    i: SectionInput,
) -> Result<SectionRow, AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    if !repo::lock_work(&mut tx, work_id).await? {
        return Err(NOT_FOUND_WORK);
    }
    let work = repo::work(&mut tx, work_id).await?.ok_or(NOT_FOUND_WORK)?;
    let parent = match i.parent_id {
        None => None,
        Some(id) => Some(
            repo::section(&mut tx, id)
                .await?
                .filter(|s| s.work_id == work_id)
                .ok_or_else(|| invalid("parent_id", "invalid_value"))?,
        ),
    };
    if parent.as_ref().is_some_and(|s| s.depth as usize >= work.levels.len()) {
        return Err(invalid("parent_id", "is_chapter"));
    }
    let mut v = Violations::default();
    let title = optional_title(&mut v, "title", i.title.as_deref());
    let original = optional_title(&mut v, "original_title", i.original_title.as_deref());
    if i.number.is_some_and(|n| !(0..=MAX_NUMBER).contains(&n)) {
        v.push("number", "out_of_range");
    }
    v.finish()?;
    let parent_id = parent.as_ref().map(|s| s.id);
    let number = match i.number {
        Some(n) => {
            if repo::child_by_number(&mut tx, work_id, parent_id, n).await?.is_some() {
                return Err(invalid("number", "taken"));
            }
            n
        }
        None => repo::next_number(&mut tx, work_id, parent_id).await?,
    };
    let id = add_section(
        &mut tx,
        p,
        meta,
        &work,
        parent.as_ref(),
        number,
        title.as_deref(),
        original.as_deref(),
    )
    .await?;
    let row = repo::section(&mut tx, id).await?.ok_or(NOT_FOUND_SECTION)?;
    tx.commit().await?;
    Ok(row)
}

#[derive(Debug, Clone, Default)]
pub struct SectionPatch {
    pub number: Option<i32>,
    pub title: Option<Option<String>>,
    pub original_title: Option<Option<String>>,
}

/// The section, with its work locked.
async fn lock_section(tx: &mut PgConnection, id: Uuid) -> Result<(WorkRow, SectionRow), AppError> {
    let found = repo::section(tx, id).await?.ok_or(NOT_FOUND_SECTION)?;
    repo::lock_work(tx, found.work_id).await?;
    let section = repo::section(tx, id).await?.ok_or(NOT_FOUND_SECTION)?;
    let work = repo::work(tx, section.work_id).await?.ok_or(NOT_FOUND_WORK)?;
    Ok((work, section))
}

fn section_snapshot(s: &SectionRow) -> Option<serde_json::Value> {
    snapshot(&serde_json::json!({ "number": s.number, "title": s.title, "original_title": s.original_title }))
}

/// Renames or reorders a section. Its address stays.
pub async fn update_section(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    id: Uuid,
    i: SectionPatch,
) -> Result<SectionRow, AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let (_, before) = lock_section(&mut tx, id).await?;
    let mut v = Violations::default();
    let title = i.title.unwrap_or_else(|| before.title.clone());
    let title = optional_title(&mut v, "title", title.as_deref());
    let original = i.original_title.unwrap_or_else(|| before.original_title.clone());
    let original = optional_title(&mut v, "original_title", original.as_deref());
    let number = i.number.unwrap_or(before.number);
    if !(0..=MAX_NUMBER).contains(&number) {
        v.push("number", "out_of_range");
    }
    v.finish()?;
    if number != before.number
        && repo::child_by_number(&mut tx, before.work_id, before.parent_id, number)
            .await?
            .is_some()
    {
        return Err(invalid("number", "taken"));
    }
    repo::update_section(&mut tx, id, number, title.as_deref(), original.as_deref()).await?;
    passages::refresh_songs(&mut tx, before.work_id).await?;
    let after = repo::section(&mut tx, id).await?.ok_or(NOT_FOUND_SECTION)?;
    record(
        &mut tx,
        p,
        meta,
        "library.section_update",
        "library_section",
        id,
        section_snapshot(&before),
        section_snapshot(&after),
    )
    .await?;
    tx.commit().await?;
    Ok(after)
}

/// Removes an empty section. One with parts or with any text stays.
pub async fn delete_section(app: &App, p: &Principal, meta: &RequestMeta, id: Uuid) -> Result<(), AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let (_, before) = lock_section(&mut tx, id).await?;
    if repo::section_in_use(&mut tx, id).await? {
        return Err(AppError::Taken {
            code: "section_in_use",
            existing_id: None,
        });
    }
    repo::delete_section(&mut tx, id).await?;
    record(
        &mut tx,
        p,
        meta,
        "library.section_delete",
        "library_section",
        id,
        section_snapshot(&before),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// ---------- chapter text ----------

/// The edition asked for among a work's, or the first one.
fn chosen(editions: &[EditionRow], wanted: Option<Uuid>) -> Result<Option<EditionRow>, AppError> {
    match wanted {
        Some(id) => Ok(Some(
            editions.iter().find(|e| e.id == id).cloned().ok_or(NOT_FOUND_EDITION)?,
        )),
        None => Ok(editions.first().cloned()),
    }
}

/// A chapter the caller may send text for, with its work and the work's editions.
async fn writable(
    conn: &mut PgConnection,
    p: &Principal,
    section_id: Uuid,
) -> Result<(Policy, WorkRow, SectionRow, Vec<EditionRow>), AppError> {
    let policy = policy(conn).await?;
    if !policy.may_submit(p) {
        return Err(AppError::Forbidden);
    }
    let section = repo::section(conn, section_id).await?.ok_or(NOT_FOUND_SECTION)?;
    let work = repo::work(conn, section.work_id)
        .await?
        .filter(|w| may_see(access_of(&policy, Some(p)), w))
        .ok_or(NOT_FOUND_SECTION)?;
    if section.depth as usize != work.levels.len() {
        return Err(invalid("section", "not_a_chapter"));
    }
    let editions = repo::editions(conn, work.id).await?;
    Ok((policy, work, section, editions))
}

pub struct EditorView {
    pub work: WorkRow,
    pub editions: Vec<EditionRow>,
    /// The edition being written.
    pub edition: Option<EditionRow>,
    pub trail: Vec<Node>,
    pub published: Option<RevisionRow>,
    /// The caller's own text still waiting for review.
    pub mine_pending: Option<RevisionRow>,
    /// Newest first. Moderators see everyone's; others see their own and the published one.
    pub history: Vec<RevisionRow>,
    /// The chapter's published text in another edition (the original when there is one), to work from.
    pub reference: Option<Text>,
    pub access: Access,
}

pub async fn editor(app: &App, p: &Principal, section_id: Uuid, edition: Option<Uuid>) -> Result<EditorView, AppError> {
    let mut conn = app.pool.acquire().await?;
    let (policy, work, section, editions) = writable(&mut conn, p, section_id).await?;
    let edition = chosen(&editions, edition)?;
    let access = access_of(&policy, Some(p));
    let nodes = tree(repo::sections(&mut conn, work.id).await?);
    let (published, history) = match &edition {
        Some(e) => (
            repo::published(&mut conn, section.id, e.id).await?,
            repo::history(&mut conn, section.id, e.id, (!access.can_manage).then_some(p.user_id)).await?,
        ),
        None => (None, Vec::new()),
    };
    let mine_pending = history
        .iter()
        .find(|r| r.decision.is_none() && r.created_by == p.user_id)
        .cloned();
    let mut others = repo::published_all(&mut conn, section.id).await?;
    others.retain(|r| edition.as_ref().is_some_and(|e| e.id != r.edition_id));
    let place = |id: Uuid| editions.iter().position(|e| e.id == id);
    let reference = match others.into_iter().min_by_key(|r| place(r.edition_id)) {
        Some(r) => Some(text_of(r, None)?),
        None => None,
    };
    Ok(EditorView {
        trail: trail(&nodes, section.id),
        work,
        editions,
        edition,
        published,
        mine_pending,
        history,
        reference,
        access,
    })
}

#[derive(Debug, Clone, Default)]
pub struct Submission {
    /// Which text of the work this is; the first edition when `None`.
    pub edition_id: Option<Uuid>,
    pub body: String,
    /// The published revision this text was written against; `None` for a chapter with none.
    pub base_revision_id: Option<Uuid>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Submitted {
    pub revision_id: Uuid,
    pub published: bool,
}

/// The first and last number of each verse of a chapter's text.
fn verse_numbers(body: &str) -> Result<Vec<(i32, i32)>, AppError> {
    let chapter = dl::parse(body).map_err(DomainError::from)?;
    Ok(chapter.verses.iter().map(|v| (v.from as i32, v.to as i32)).collect())
}

/// Adds a revision to a locked text, publishing it when `publish` says so.
#[allow(clippy::too_many_arguments)]
async fn add_revision(
    tx: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    text: &repo::TextRow,
    body: &str,
    note: Option<&str>,
    publish: bool,
) -> Result<Submitted, AppError> {
    repo::supersede(tx, text.id, p.user_id).await?;
    let revision_id = repo::insert_revision(tx, text.id, text.published_revision_id, body, note, p.user_id).await?;
    if publish {
        repo::decide(tx, revision_id, "published", None, p.user_id).await?;
        repo::set_published(tx, text.id, Some(revision_id), &verse_numbers(body)?).await?;
    }
    record(
        tx,
        p,
        meta,
        if publish {
            "library.text_publish"
        } else {
            "library.text_submit"
        },
        "library_section",
        text.section_id,
        None,
        snapshot(&serde_json::json!({ "revision_id": revision_id })),
    )
    .await?;
    Ok(Submitted {
        revision_id,
        published: publish,
    })
}

pub async fn submit(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    section_id: Uuid,
    i: Submission,
) -> Result<Submitted, AppError> {
    let mut conn = app.pool.acquire().await?;
    writable(&mut conn, p, section_id).await?;
    drop(conn);
    let body = dly::body(&i.body)?;
    dl::parse(&body).map_err(DomainError::from)?;
    let note = dly::note("note", i.note.as_deref(), dly::MAX_NOTE_CHARS)?;
    community::throttle_member(app, p, "contribute").await?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let (policy, _, section, editions) = writable(&mut tx, p, section_id).await?;
    let edition = chosen(&editions, i.edition_id)?.ok_or_else(|| invalid("edition", "required"))?;
    let text = repo::lock_text(&mut tx, section.id, edition.id).await?;
    if text.published_revision_id != i.base_revision_id {
        return Err(AppError::Conflict {
            code: "stale_revision",
            current_revision_id: text.published_revision_id,
        });
    }
    if let Some(r) = repo::published(&mut tx, section.id, edition.id).await? {
        if r.body == body {
            return Err(invalid("body", "unchanged"));
        }
    }
    let done = add_revision(
        &mut tx,
        p,
        meta,
        &text,
        &body,
        note.as_deref(),
        policy.auto_publishes(p),
    )
    .await?;
    tx.commit().await?;
    Ok(done)
}

/// Takes a chapter's text off the public pages, in one edition or (with `None`) in all of them. The
/// history stays, and any revision can be sent again.
pub async fn unpublish(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    section_id: Uuid,
    edition: Option<Uuid>,
) -> Result<(), AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut tx = AppTx::begin(&app.pool).await?;
    let (_, section) = lock_section(&mut tx, section_id).await?;
    let mut shown = repo::published_all(&mut tx, section.id).await?;
    shown.retain(|r| edition.is_none_or(|e| e == r.edition_id));
    if shown.is_empty() {
        return Err(AppError::Conflict {
            code: "no_published_text",
            current_revision_id: None,
        });
    }
    // A fixed order, so two such requests cannot deadlock.
    shown.sort_by_key(|r| r.edition_id);
    for r in shown {
        let text = repo::lock_text(&mut tx, section.id, r.edition_id).await?;
        let Some(was) = text.published_revision_id else {
            continue;
        };
        repo::set_published(&mut tx, text.id, None, &[]).await?;
        record(
            &mut tx,
            p,
            meta,
            "library.text_unpublish",
            "library_section",
            section.id,
            snapshot(&serde_json::json!({ "revision_id": was })),
            None,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

// ---------- review ----------

pub struct Waiting {
    pub row: PendingRow,
    pub work: WorkRow,
    pub edition: EditionRow,
    pub trail: Vec<Node>,
}

/// Text waiting for review, in reading order, with the total (the list is capped).
pub async fn queue(app: &App, p: &Principal, work: Option<Uuid>) -> Result<(Vec<Waiting>, i64), AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut conn = app.pool.acquire().await?;
    let (rows, total) = repo::pending(&mut conn, work, REVIEW_LIMIT).await?;
    let mut works: HashMap<Uuid, (WorkRow, Vec<Node>, Vec<EditionRow>)> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if let MapEntry::Vacant(slot) = works.entry(row.work_id) {
            let w = repo::work(&mut conn, row.work_id).await?.ok_or(NOT_FOUND_WORK)?;
            let nodes = tree(repo::sections(&mut conn, w.id).await?);
            let editions = repo::editions(&mut conn, w.id).await?;
            slot.insert((w, nodes, editions));
        }
        let (work, nodes, editions) = &works[&row.work_id];
        let edition = editions
            .iter()
            .find(|e| e.id == row.edition_id)
            .cloned()
            .ok_or(NOT_FOUND_EDITION)?;
        out.push(Waiting {
            trail: trail(nodes, row.section_id),
            work: work.clone(),
            edition,
            row,
        });
    }
    Ok((out, total))
}

pub struct RevisionView {
    pub revision: RevisionRow,
    /// What is published now.
    pub current: Option<RevisionRow>,
    /// From the published text to this one.
    pub changes: Vec<dly::Hunk>,
}

/// One revision beside what is published: for moderators, and for its author.
pub async fn revision(app: &App, p: &Principal, id: Uuid) -> Result<RevisionView, AppError> {
    const NOT_FOUND: AppError = AppError::NotFound { entity: "revision" };
    let mut conn = app.pool.acquire().await?;
    let revision = repo::revision(&mut conn, id)
        .await?
        .filter(|r| p.has_role(Role::Moderator) || r.created_by == p.user_id)
        .ok_or(NOT_FOUND)?;
    let current = match revision.published_revision_id {
        Some(id) => repo::revision(&mut conn, id).await?,
        None => None,
    };
    let changes = dly::diff(current.as_ref().map_or("", |r| &r.body), &revision.body);
    Ok(RevisionView {
        revision,
        current,
        changes,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Publish,
    Reject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The published text changed after this one was written.
    Stale,
    /// Already decided.
    NotPending,
    NotFound,
}

async fn decide_one(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    id: Uuid,
    action: Action,
    note: Option<&str>,
) -> Result<Outcome, AppError> {
    let mut tx = AppTx::begin(&app.pool).await?;
    let Some(text) = repo::lock_text_of_revision(&mut tx, id).await? else {
        return Ok(Outcome::NotFound);
    };
    let Some(r) = repo::revision(&mut tx, id).await? else {
        return Ok(Outcome::NotFound);
    };
    if r.decision.is_some() {
        return Ok(Outcome::NotPending);
    }
    match action {
        Action::Publish => {
            if r.base_revision_id != text.published_revision_id {
                return Ok(Outcome::Stale);
            }
            repo::decide(&mut tx, id, "published", note, p.user_id).await?;
            repo::set_published(&mut tx, text.id, Some(id), &verse_numbers(&r.body)?).await?;
        }
        Action::Reject => repo::decide(&mut tx, id, "rejected", note, p.user_id).await?,
    }
    record(
        &mut tx,
        p,
        meta,
        match action {
            Action::Publish => "library.text_publish",
            Action::Reject => "library.text_reject",
        },
        "library_section",
        text.section_id,
        None,
        snapshot(&serde_json::json!({ "revision_id": id })),
    )
    .await?;
    tx.commit().await?;
    Ok(Outcome::Done)
}

/// Publishes or refuses several revisions. Each stands alone: one that cannot be decided does not stop
/// the others.
pub async fn decide(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    ids: &[Uuid],
    action: Action,
    note: Option<&str>,
) -> Result<Vec<(Uuid, Outcome)>, AppError> {
    authz::require_role(p, Role::Moderator)?;
    if ids.is_empty() {
        return Err(invalid("revision_ids", "required"));
    }
    if ids.len() > MAX_DECISIONS {
        return Err(invalid("revision_ids", "too_many"));
    }
    let note = dly::note("note", note, 1000)?;
    let mut out = Vec::with_capacity(ids.len());
    for &id in ids {
        out.push((id, decide_one(app, p, meta, id, action, note.as_deref()).await?));
    }
    Ok(out)
}

// ---------- import ----------

/// One section of an imported file: a chapter with verses, or just the name of a section.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    /// Section numbers from the outermost level down.
    pub path: Vec<i32>,
    pub title: Option<String>,
    pub original_title: Option<String>,
    /// Lines before the first verse.
    pub preamble: Option<String>,
    /// Verse number (`12` or `3-4`) and text.
    pub verses: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Dry run: a chapter with no text yet would get this one.
    WouldCreate,
    /// Dry run: the chapter has other text, which this would replace.
    WouldUpdate,
    Published,
    /// Saved, waiting for review.
    Pending,
    /// The section was named; there are no verses in the entry.
    Named,
    /// This exact text is already published or waiting.
    Unchanged,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub code: &'static str,
    /// The verse as the file numbers it, when the problem is with one.
    pub verse: Option<String>,
}

fn problem(code: &'static str) -> Problem {
    Problem { code, verse: None }
}

#[derive(Debug, Clone)]
pub struct EntryResult {
    pub path: Vec<i32>,
    pub status: Status,
    pub verses: usize,
    pub problems: Vec<Problem>,
}

struct Prepared {
    title: Option<String>,
    original_title: Option<String>,
    /// `None` for an entry that only names a section.
    body: Option<String>,
}

fn prepare(e: &Entry, levels: usize) -> Result<Prepared, Vec<Problem>> {
    let mut problems = Vec::new();
    if e.path.is_empty() || e.path.len() > levels || e.path.iter().any(|n| !(0..=MAX_NUMBER).contains(n)) {
        problems.push(problem("bad_chapter_number"));
    }
    let mut v = Violations::default();
    let title = optional_title(&mut v, "title", e.title.as_deref());
    let original_title = optional_title(&mut v, "original_title", e.original_title.as_deref());
    if v.finish().is_err() {
        problems.push(problem("bad_title"));
    }
    let preamble = e.preamble.as_deref().filter(|p| !p.trim().is_empty());
    let mut body = None;
    if !e.verses.is_empty() || preamble.is_some() {
        if e.path.len() < levels {
            problems.push(problem("not_a_chapter"));
        }
        let clean = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
        let mut chapter = Chapter {
            preamble: preamble.map(clean),
            verses: Vec::with_capacity(e.verses.len()),
        };
        for (number, text) in &e.verses {
            match dl::verse_number(number) {
                Some((from, to)) => chapter.verses.push(Verse {
                    from,
                    to,
                    text: clean(text),
                }),
                None => problems.push(Problem {
                    code: "bad_verse_number",
                    verse: Some(number.clone()),
                }),
            }
        }
        if problems.is_empty() {
            match dl::compose(&chapter) {
                Ok(text) => match dly::body(&text) {
                    Ok(text) => body = Some(text),
                    Err(DomainError::Invalid(v)) => problems.extend(v.iter().map(|f| problem(f.code))),
                },
                Err(err) => problems.push(Problem {
                    code: err.code(),
                    verse: err.verse().map(|n| n.to_string()),
                }),
            }
        }
    } else if title.is_none() && original_title.is_none() {
        problems.push(problem("empty_entry"));
    }
    if problems.is_empty() {
        Ok(Prepared {
            title,
            original_title,
            body,
        })
    } else {
        Err(problems)
    }
}

/// The section at `path`, if all of it exists.
async fn at_path(conn: &mut PgConnection, work_id: Uuid, path: &[i32]) -> Result<Option<SectionRow>, AppError> {
    let mut at: Option<SectionRow> = None;
    for &n in path {
        match repo::child_by_number(conn, work_id, at.as_ref().map(|s| s.id), n).await? {
            Some(s) => at = Some(s),
            None => return Ok(None),
        }
    }
    Ok(at)
}

/// Writes one entry in its own transaction: makes what is missing of its path, names it, and adds its text.
#[allow(clippy::too_many_arguments)]
async fn write_entry(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    work_id: Uuid,
    edition_id: Uuid,
    path: &[i32],
    prepared: Prepared,
    publish: bool,
) -> Result<Status, AppError> {
    let mut tx = AppTx::begin(&app.pool).await?;
    if !repo::lock_work(&mut tx, work_id).await? {
        return Err(NOT_FOUND_WORK);
    }
    let work = repo::work(&mut tx, work_id).await?.ok_or(NOT_FOUND_WORK)?;
    let mut at: Option<SectionRow> = None;
    for (i, &n) in path.iter().enumerate() {
        let own = i + 1 == path.len();
        let found = repo::child_by_number(&mut tx, work_id, at.as_ref().map(|s| s.id), n).await?;
        let section = match found {
            Some(s) => {
                // Names given by the file replace what is there; blanks change nothing.
                let title = prepared.title.as_deref().filter(|_| own).or(s.title.as_deref());
                let original = prepared
                    .original_title
                    .as_deref()
                    .filter(|_| own)
                    .or(s.original_title.as_deref());
                if title != s.title.as_deref() || original != s.original_title.as_deref() {
                    repo::update_section(&mut tx, s.id, s.number, title, original).await?;
                    passages::refresh_songs(&mut tx, s.work_id).await?;
                    let after = repo::section(&mut tx, s.id).await?.ok_or(NOT_FOUND_SECTION)?;
                    record(
                        &mut tx,
                        p,
                        meta,
                        "library.section_update",
                        "library_section",
                        s.id,
                        section_snapshot(&s),
                        section_snapshot(&after),
                    )
                    .await?;
                    after
                } else {
                    s
                }
            }
            None => {
                let id = add_section(
                    &mut tx,
                    p,
                    meta,
                    &work,
                    at.as_ref(),
                    n,
                    prepared.title.as_deref().filter(|_| own),
                    prepared.original_title.as_deref().filter(|_| own),
                )
                .await?;
                repo::section(&mut tx, id).await?.ok_or(NOT_FOUND_SECTION)?
            }
        };
        at = Some(section);
    }
    let section = at.ok_or(NOT_FOUND_SECTION)?;
    let status = match prepared.body {
        None => Status::Named,
        Some(body) => {
            // Gone if a moderator removed the edition while the file was being imported.
            repo::edition(&mut tx, edition_id).await?.ok_or(NOT_FOUND_EDITION)?;
            let text = repo::lock_text(&mut tx, section.id, edition_id).await?;
            if repo::text_known(&mut tx, text.id, &body).await? {
                Status::Unchanged
            } else if add_revision(&mut tx, p, meta, &text, &body, Some(IMPORT_NOTE), publish)
                .await?
                .published
            {
                Status::Published
            } else {
                Status::Pending
            }
        }
    };
    tx.commit().await?;
    Ok(status)
}

/// What writing the entry would do.
async fn preview_entry(
    conn: &mut PgConnection,
    work_id: Uuid,
    edition_id: Uuid,
    path: &[i32],
    prepared: &Prepared,
) -> Result<Status, AppError> {
    let Some(body) = &prepared.body else {
        return Ok(Status::Named);
    };
    let Some(section) = at_path(conn, work_id, path).await? else {
        return Ok(Status::WouldCreate);
    };
    let published = repo::published(conn, section.id, edition_id).await?;
    let waiting = repo::history(conn, section.id, edition_id, None)
        .await?
        .into_iter()
        .any(|r| r.decision.is_none() && &r.body == body);
    Ok(match published {
        _ if waiting => Status::Unchanged,
        Some(r) if &r.body == body => Status::Unchanged,
        Some(_) => Status::WouldUpdate,
        None => Status::WouldCreate,
    })
}

/// Imports (or, with `dry_run`, only checks) sections and chapters. One that fails does not stop the
/// others. With `publish`, chapters are published at once if the policy lets the caller; otherwise they
/// wait for review. Running a file again changes nothing. Moderators only.
#[allow(clippy::too_many_arguments)]
pub async fn import(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    work_id: Uuid,
    edition: Option<Uuid>,
    entries: Vec<Entry>,
    dry_run: bool,
    publish: bool,
) -> Result<Vec<EntryResult>, AppError> {
    authz::require_role(p, Role::Moderator)?;
    if entries.is_empty() {
        return Err(invalid("chapters", "required"));
    }
    if entries.len() > MAX_IMPORT {
        return Err(invalid("chapters", "too_many"));
    }
    let mut conn = app.pool.acquire().await?;
    let publish = publish && policy(&mut conn).await?.auto_publishes(p);
    let work = repo::work(&mut conn, work_id).await?.ok_or(NOT_FOUND_WORK)?;
    let editions = repo::editions(&mut conn, work_id).await?;
    let edition = chosen(&editions, edition)?.ok_or_else(|| invalid("edition", "required"))?;
    drop(conn);
    let mut seen: HashSet<Vec<i32>> = HashSet::new();
    let mut results = Vec::with_capacity(entries.len());
    for e in entries {
        let mut result = EntryResult {
            path: e.path.clone(),
            status: Status::Failed,
            verses: e.verses.len(),
            problems: Vec::new(),
        };
        match prepare(&e, work.levels.len()) {
            Err(problems) => result.problems = problems,
            Ok(_) if !seen.insert(e.path.clone()) => result.problems = vec![problem("duplicate_chapter")],
            Ok(prepared) => {
                let outcome = if dry_run {
                    let mut conn = app.pool.acquire().await?;
                    preview_entry(&mut conn, work_id, edition.id, &e.path, &prepared).await
                } else {
                    write_entry(app, p, meta, work_id, edition.id, &e.path, prepared, publish).await
                };
                match outcome {
                    Ok(status) => result.status = status,
                    Err(err @ (AppError::Unavailable | AppError::Internal(_))) => {
                        tracing::error!(error = %err, "library import entry failed");
                        result.problems = vec![problem("internal")];
                    }
                    Err(err) => return Err(err),
                }
            }
        }
        results.push(result);
    }
    Ok(results)
}
