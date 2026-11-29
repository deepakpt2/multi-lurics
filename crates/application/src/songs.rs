//! Songs: one form, one record, one transaction.
//!
//! Saving a song writes its details, its singers, music directors and lyricists, its album and its lyrics
//! together: either all of it is stored or none of it. The same input creates and edits a song. Anyone
//! signed in may add a song, add lyrics, and fill in what is blank; changing what is there is for the
//! song's creator and moderators. Lyrics always go through the ordinary review rules.

use crate::catalogue::{self as cat, check_version, fillable, not_found, record, settle, snapshot, Ref};
use crate::localization::{self as loc, Listed, LocalizationInput, Names};
use crate::lyrics::{self, ContributionInput, RevisionInput};
use crate::pagination::{self, Cursor};
use crate::passages::{self, Passage, PassageInput};
use crate::{authz, App, AppError, RequestMeta};
use domain::catalogue::{self as dc, AlbumKind, CreditRole};
use domain::localization::EntityType;
use domain::lyrics::ContributionType;
use domain::{Principal, Role, Violations};
use infrastructure::catalogue::{self as repo, *};
use infrastructure::lyrics::{self as lyr_repo, ContributionRow};
use infrastructure::passages::{self as passage_repo, PassageData};
use infrastructure::AppTx;
use sqlx::PgConnection;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Singers, music directors or lyricists on one song.
const MAX_PER_ROLE: usize = 50;
/// Lyric texts saved with one request.
const MAX_LYRIC_BLOCKS: usize = 30;
const ENGLISH: &str = "eng";

// ---------- inputs ----------

/// A person or album: one chosen from suggestions (`id`) or typed (`name`).
#[derive(Debug, Clone, Default)]
pub struct NameRef {
    pub id: Option<Uuid>,
    pub name: String,
    /// The typed name is a different person or album from any that has it already.
    pub create_new: bool,
}

impl NameRef {
    fn is_blank(&self) -> bool {
        self.id.is_none() && self.name.trim().is_empty()
    }
}

/// For an edit: `None` = leave unchanged. Nullable fields use `Option<Option<_>>` (`Some(None)` clears).
#[derive(Debug, Clone, Default)]
pub struct SongInput {
    /// The name in English.
    pub title: Option<String>,
    /// The name in the song's own language.
    pub original_title: Option<Option<String>>,
    /// `film`, `non_film` or `devotional`.
    pub category: Option<String>,
    /// The language the song is sung in: `ml`, `mal` or the English name.
    pub language: Option<String>,
    pub year: Option<Option<i32>>,
    /// Each list replaces that role's list when present.
    pub singers: Option<Vec<NameRef>>,
    pub composers: Option<Vec<NameRef>>,
    pub lyricists: Option<Vec<NameRef>>,
    pub album: Option<Option<NameRef>>,
    /// Used only when the album is created; by default a film's album is a soundtrack.
    pub album_kind: Option<String>,
    pub raga: Option<Option<String>>,
    /// Devotional songs only (religion is required for them).
    pub religion: Option<Option<String>>,
    pub deity: Option<Option<String>>,
    pub devotional_form: Option<Option<String>>,
    pub source_work: Option<Option<String>>,
    pub occasions: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    /// A YouTube link or video id; only the id is kept.
    pub youtube: Option<Option<String>>,
    /// Links to passages of the Library; the list replaces the song's links when present.
    pub passages: Option<Vec<PassageInput>>,
}

/// One set of lyrics. With a `contribution_id` it is a new revision of that lyric, otherwise a new lyric.
#[derive(Debug, Clone, Default)]
pub struct LyricInput {
    pub contribution_id: Option<Uuid>,
    /// The revision that was edited, so a newer one is never overwritten.
    pub expected_parent_revision_id: Option<Uuid>,
    /// `original`, `translation` or `transliteration` (new lyrics).
    pub kind: String,
    /// New lyrics: blank means the song's language.
    pub language: String,
    /// The language's usual script when blank.
    pub script: String,
    pub body: String,
    /// The song's name in this lyric's language, when that is neither English nor the song's own.
    pub title: String,
    pub note: Option<String>,
}

// ---------- views ----------

pub struct SongDetail {
    pub song: SongRow,
    pub credits: Vec<CreditRow>,
    /// Whether the viewer may change what is already filled in.
    pub can_edit: bool,
    pub names: Names,
    /// Links to the Library. Someone who may not edit sees only those that can be read.
    pub passages: Vec<Passage>,
    /// Whether the viewer may give the song its links: it has none, or they may change them.
    pub passages_open: bool,
}

#[derive(Debug, Clone)]
pub struct Saved {
    pub id: Uuid,
    /// The song's page address.
    pub slug: String,
    /// `published` or `pending` (waiting for review), one per lyric that was written, in order.
    pub statuses: Vec<String>,
    /// Languages whose song name was already recorded differently, so the earlier one was kept.
    pub kept_titles: Vec<String>,
}

/// One lyric of a song as the signed-in viewer sees it on the edit page.
pub struct SongLyric {
    pub row: ContributionRow,
    /// The newest text for the author and moderators, otherwise the public one.
    pub body: String,
    /// Present when the viewer may revise this lyric: the revision an edit must be based on.
    pub revision_id: Option<Uuid>,
}

// ---------- languages ----------

#[derive(Debug, Clone, sqlx::FromRow)]
struct Language {
    id: Uuid,
    code: String,
    iso639_3: String,
    script: Option<String>,
}

async fn language(conn: &mut PgConnection, raw: &str) -> Result<Option<Language>, AppError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    Ok(sqlx::query_as(
        "SELECT l.id, coalesce(l.iso639_1, l.iso639_3) AS code, l.iso639_3, s.iso15924 AS script
         FROM languages l LEFT JOIN scripts s ON s.id = l.default_script_id
         WHERE lower(l.iso639_1) = lower($1) OR lower(l.iso639_3) = lower($1) OR lower(l.name_en) = lower($1)
         ORDER BY (lower(l.iso639_1) = lower($1)) DESC NULLS LAST LIMIT 1",
    )
    .bind(raw)
    .fetch_optional(conn)
    .await?)
}

// ---------- validation ----------

fn blank_to_none(raw: Option<&str>, max: usize, field: &'static str) -> Result<Option<String>, domain::DomainError> {
    match raw.map(str::trim) {
        None | Some("") => Ok(None),
        Some(s) if s.chars().count() > max => Err(domain::DomainError::invalid(field, "too_long")),
        Some(s) => dc::title(field, s).map(Some),
    }
}

/// The song as it would be after the change. `language` and `album_id` are settled by the caller.
fn song_data(
    v: &mut Violations,
    i: &SongInput,
    base: Option<SongData>,
    language: Option<&Language>,
) -> Option<SongData> {
    let b = base.unwrap_or(SongData {
        title: String::new(),
        original_title: None,
        category: String::new(),
        language_id: Uuid::nil(),
        album_id: None,
        year: None,
        raga: None,
        religion: None,
        deity: None,
        tags: Vec::new(),
        devotional_form: None,
        source_work: None,
        occasions: Vec::new(),
        youtube_id: None,
    });
    let title = v.check(dc::english_title("title", i.title.as_deref().unwrap_or(&b.title)));
    let original_title = v.check(blank_to_none(
        i.original_title.clone().unwrap_or(b.original_title).as_deref(),
        300,
        "original_title",
    ));
    if let (Some(l), Some(None)) = (language, &original_title) {
        if l.iso639_3 != ENGLISH {
            v.push("original_title", "required");
        }
    }
    let year = v.check(dc::year("year", i.year.unwrap_or(b.year.map(i32::from))));
    let category = v.check(dc::category("category", i.category.as_deref().unwrap_or(&b.category)));
    let raga = v.check(dc::short_name("raga", i.raga.clone().unwrap_or(b.raga).as_deref()));
    let tags = v.check(dc::tags("tags", i.tags.as_deref().unwrap_or(&b.tags)));
    let youtube_id = v.check(dc::youtube(
        "youtube",
        i.youtube.clone().unwrap_or(b.youtube_id).as_deref(),
    ));
    // Religion, deity, form, source and occasions belong to devotional songs. Leaving "devotional" clears
    // them; sending them for another type is an error rather than silently dropped.
    let devotional = category.as_deref() == Some("devotional");
    let sent = |o: &Option<Option<String>>| {
        o.as_ref()
            .is_some_and(|x| x.as_deref().is_some_and(|s| !s.trim().is_empty()))
    };
    let (religion, deity, devotional_form, source_work, occasions) = if devotional {
        let religion = v.check(dc::religion(
            "religion",
            i.religion.clone().unwrap_or(b.religion).as_deref(),
        ));
        if religion == Some(None) {
            v.push("religion", "required");
        }
        (
            religion,
            v.check(dc::short_name("deity", i.deity.clone().unwrap_or(b.deity).as_deref())),
            v.check(dc::devotional_form(
                "devotional_form",
                i.devotional_form.clone().unwrap_or(b.devotional_form).as_deref(),
            )),
            v.check(dc::source_work(
                "source_work",
                i.source_work.clone().unwrap_or(b.source_work).as_deref(),
            )),
            v.check(dc::occasions(
                "occasions",
                i.occasions.as_deref().unwrap_or(&b.occasions),
            )),
        )
    } else {
        if category.is_some() {
            if sent(&i.religion) || sent(&i.deity) {
                v.push("religion", "devotional_only");
            }
            if sent(&i.devotional_form)
                || sent(&i.source_work)
                || i.occasions
                    .as_ref()
                    .is_some_and(|x| x.iter().any(|s| !s.trim().is_empty()))
            {
                v.push("devotional_form", "devotional_only");
            }
        }
        (Some(None), Some(None), Some(None), Some(None), Some(Vec::new()))
    };
    Some(SongData {
        title: title?,
        original_title: original_title?,
        category: category?,
        language_id: language.map_or(b.language_id, |l| l.id),
        album_id: b.album_id,
        year: year?,
        raga: raga?,
        religion: religion?,
        deity: deity?,
        tags: tags?,
        devotional_form: devotional_form?,
        source_work: source_work?,
        occasions: occasions?,
        youtube_id: youtube_id?,
    })
}

fn check_names(v: &mut Violations, field: &'static str, refs: Option<&[NameRef]>) {
    let Some(refs) = refs else { return };
    if refs.len() > MAX_PER_ROLE {
        v.push(field, "too_many");
    }
    for r in refs.iter().filter(|r| r.id.is_none() && !r.name.trim().is_empty()) {
        if r.name.trim().chars().count() > 300 {
            v.push(field, "too_long");
        } else if r.name.chars().any(char::is_control) {
            v.push(field, "invalid_characters");
        }
    }
}

/// The song's language, and every problem with the input that can be known without writing.
async fn validate(
    conn: &mut PgConnection,
    v: &mut Violations,
    i: &SongInput,
    base: Option<&SongRow>,
) -> Result<(Option<SongData>, Option<Language>), AppError> {
    let raw = i
        .language
        .clone()
        .or_else(|| base.map(|b| b.language.clone()))
        .unwrap_or_default();
    let found = language(conn, &raw).await?;
    if found.is_none() {
        v.push(
            "language",
            if raw.trim().is_empty() {
                "required"
            } else {
                "unknown_language"
            },
        );
    }
    let data = song_data(v, i, base.map(SongRow::data), found.as_ref());
    check_names(v, "singers", i.singers.as_deref());
    check_names(v, "composers", i.composers.as_deref());
    check_names(v, "lyricists", i.lyricists.as_deref());
    if let Some(Some(a)) = &i.album {
        check_names(v, "album", Some(std::slice::from_ref(a)));
    }
    if let Some(k) = i.album_kind.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        if AlbumKind::parse(k).is_none() {
            v.push("album_kind", "invalid_value");
        }
    }
    Ok((data, found))
}

/// Checks new lyrics without writing them. Every problem is reported against `lyrics`.
async fn check_blocks(
    conn: &mut PgConnection,
    v: &mut Violations,
    blocks: &[LyricInput],
    song_language: Option<&Language>,
) -> Result<(), AppError> {
    if blocks.len() > MAX_LYRIC_BLOCKS {
        v.push("lyrics", "too_many");
        return Ok(());
    }
    for b in blocks {
        if let Err(domain::DomainError::Invalid(x)) = domain::lyrics::body(&b.body) {
            for f in x {
                v.push("lyrics", f.code);
            }
        }
        if b.contribution_id.is_some() {
            continue;
        }
        if ContributionType::parse(b.kind.trim()).is_none() {
            v.push("lyrics", "invalid_choice");
        }
        let raw = b.language.trim();
        let found = if raw.is_empty() {
            song_language.cloned()
        } else {
            language(conn, raw).await?
        };
        match found {
            None => v.push("lyrics", "unknown_language"),
            Some(l) if b.script.trim().is_empty() && l.script.is_none() => v.push("lyrics", "script_required"),
            Some(_) => {}
        }
        if b.title.trim().chars().count() > 300 {
            v.push("lyrics", "too_long");
        }
    }
    Ok(())
}

// ---------- turning names into records ----------

/// People typed more than once in one request are one person.
pub(crate) type Cache = HashMap<String, Uuid>;

async fn artist(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    field: &'static str,
    r: &NameRef,
    cache: &mut Cache,
) -> Result<Uuid, AppError> {
    if let Some(id) = r.id {
        if repo::artist_exists(conn, id).await? {
            return Ok(id);
        }
        return Err(domain::DomainError::invalid(field, "unknown_artist").into());
    }
    let name = r.name.trim();
    let key = name.to_lowercase();
    if let Some(id) = cache.get(&key) {
        return Ok(*id);
    }
    let found = if r.create_new {
        Vec::new()
    } else {
        repo::artists_named(conn, name).await?
    };
    let id = match found.as_slice() {
        [one] => *one,
        [] => {
            if repo::hidden_named(conn, "artist", name).await?
                && (!r.create_new || repo::artists_named(conn, name).await?.is_empty())
            {
                return Err(domain::DomainError::invalid(field, "removed_name").into());
            }
            let data = ArtistData {
                name: name.to_owned(),
                kind: "person".into(),
                disambiguation: None,
            };
            let row = repo::insert_artist(conn, &data, p.user_id).await?;
            record(conn, p, meta, "artist.created", "artist", row.id, None, snapshot(&row)).await?;
            row.id
        }
        _ => {
            return Err(AppError::AmbiguousName {
                field,
                name: name.to_owned(),
                candidates: found,
            })
        }
    };
    cache.insert(key, id);
    Ok(id)
}

async fn artists(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    field: &'static str,
    refs: &[NameRef],
    cache: &mut Cache,
) -> Result<Vec<Uuid>, AppError> {
    let mut out = Vec::new();
    for r in refs.iter().filter(|r| !r.is_blank()) {
        let id = artist(conn, p, meta, field, r, cache).await?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

async fn album(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    r: &NameRef,
    d: &SongData,
    kind: Option<&str>,
) -> Result<Uuid, AppError> {
    if let Some(id) = r.id {
        if repo::album_exists(conn, id).await? {
            return Ok(id);
        }
        return Err(domain::DomainError::invalid("album", "unknown_album").into());
    }
    let title = r.name.trim();
    let found = if r.create_new {
        Vec::new()
    } else {
        repo::albums_named(conn, title, d.language_id, d.year).await?
    };
    match found.as_slice() {
        [one] => Ok(*one),
        [] => {
            if repo::hidden_named(conn, "album", title).await?
                && (!r.create_new || repo::albums_named(conn, title, d.language_id, d.year).await?.is_empty())
            {
                return Err(domain::DomainError::invalid("album", "removed_name").into());
            }
            let usual = if d.category == "film" { "soundtrack" } else { "album" };
            let kind = kind.map(str::trim).filter(|k| !k.is_empty()).unwrap_or(usual);
            cat::create_album_in_tx(
                conn,
                p,
                meta,
                cat::AlbumInput {
                    title: Some(title.to_owned()),
                    kind: Some(kind.to_owned()),
                    release_year: Some(d.year.map(i32::from)),
                },
            )
            .await
        }
        _ => Err(AppError::AmbiguousName {
            field: "album",
            name: title.to_owned(),
            candidates: found,
        }),
    }
}

/// The credit list after the change, grouped singers, music directors, lyricists. A role the input does
/// not mention keeps its people.
async fn credits(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    i: &SongInput,
    current: &[CreditData],
) -> Result<Vec<CreditData>, AppError> {
    let mut cache = Cache::new();
    let mut out = Vec::new();
    for (role, field, refs) in [
        (CreditRole::Singer, "singers", &i.singers),
        (CreditRole::Composer, "composers", &i.composers),
        (CreditRole::Lyricist, "lyricists", &i.lyricists),
    ] {
        match refs {
            Some(refs) => out.extend(artists(conn, p, meta, field, refs, &mut cache).await?.into_iter().map(
                |artist_id| CreditData {
                    artist_id,
                    role: role.as_str().to_owned(),
                },
            )),
            None => out.extend(current.iter().filter(|c| c.role == role.as_str()).cloned()),
        }
    }
    Ok(out)
}

/// Settles which entities a song's raga, deity and tags are: an existing one when the text means it (any
/// spelling, script, localization or alias), otherwise a new one. The data then carries the canonical names.
async fn canonical_spellings(tx: &mut AppTx, mut d: SongData, by: Uuid) -> Result<(SongData, repo::Terms), AppError> {
    let mut t = repo::Terms::default();
    if let Some(text) = d.raga.take() {
        let (id, name) = repo::resolve_term(tx, "raga", &text, by).await?;
        (t.raga_id, d.raga) = (Some(id), Some(name));
    }
    if let Some(text) = d.deity.take() {
        let (id, name) = repo::resolve_term(tx, "deity", &text, by).await?;
        (t.deity_id, d.deity) = (Some(id), Some(name));
    }
    let mut names = Vec::new();
    for text in std::mem::take(&mut d.tags) {
        let (id, name) = repo::resolve_term(tx, "tag", &text, by).await?;
        // "bhajan" and "ഭജൻ" in one song are one tag.
        if !t.tag_ids.contains(&id) {
            t.tag_ids.push(id);
            names.push(name);
        }
    }
    d.tags = names;
    Ok((d, t))
}

// ---------- lyrics ----------

/// Records the song's name in a lyric's language, so readers of that language see it. A name already held
/// for that language and script is kept, and reported.
async fn add_title(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    language: &Language,
    script: &str,
    title: &str,
    saved: &mut Saved,
) -> Result<(), AppError> {
    let song = saved.id;
    let held: Vec<String> = sqlx::query_scalar(
        "SELECT x.name FROM entity_localizations x JOIN scripts s ON s.id = x.script_id
         WHERE x.entity_type = 'song' AND x.entity_id = $1 AND x.language_id = $2 AND s.iso15924 = $3
           AND x.merged_from_id IS NULL",
    )
    .bind(song)
    .bind(language.id)
    .bind(script)
    .fetch_all(&mut *conn)
    .await?;
    if !held.is_empty() {
        if held.iter().all(|h| h != title) {
            saved.kept_titles.push(language.code.clone());
        }
        return Ok(());
    }
    loc::create_in_tx(
        conn,
        p,
        meta,
        EntityType::Song,
        song,
        LocalizationInput {
            language: language.code.clone(),
            script: Some(script.to_owned()),
            name: title.to_owned(),
            description: None,
            is_preferred: None,
            provenance: "community".into(),
            source: None,
        },
    )
    .await?;
    Ok(())
}

/// Writes the lyric blocks of a song: new lyrics, and new revisions of those whose text changed.
async fn write_lyrics(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    song: Uuid,
    song_language: Uuid,
    blocks: &[LyricInput],
    saved: &mut Saved,
) -> Result<(), AppError> {
    // Revisions first, in a fixed order, so two saves of the same lyrics cannot deadlock.
    let mut revisions: Vec<&LyricInput> = blocks.iter().filter(|b| b.contribution_id.is_some()).collect();
    revisions.sort_by_key(|b| b.contribution_id);
    for b in revisions {
        let id = b.contribution_id.expect("filtered");
        let row = lyr_repo::get_contribution(conn, id, true)
            .await?
            .filter(|r| r.song_id == song)
            .ok_or(not_found("contribution"))?;
        let head = match row.current_revision_id {
            Some(h) => lyr_repo::get_revision(conn, h).await?,
            None => None,
        };
        // The same text again is not a change.
        let unchanged = head.is_some_and(|h| h.body == domain::lyrics::body(&b.body).unwrap_or_default());
        if unchanged {
            continue;
        }
        lyrics::revise_in_tx(
            conn,
            p,
            meta,
            id,
            &RevisionInput {
                expected_parent_revision_id: b.expected_parent_revision_id,
                body: Some(b.body.clone()),
                restore_from_revision_id: None,
                note: b.note.clone(),
            },
        )
        .await?;
        let status = lyr_repo::get_contribution(conn, id, false)
            .await?
            .ok_or(not_found("contribution"))?
            .status;
        saved.statuses.push(status);
    }
    for b in blocks.iter().filter(|b| b.contribution_id.is_none()) {
        let raw = if b.language.trim().is_empty() {
            sqlx::query_scalar("SELECT iso639_3 FROM languages WHERE id = $1")
                .bind(song_language)
                .fetch_one(&mut *conn)
                .await?
        } else {
            b.language.clone()
        };
        let l = language(conn, &raw)
            .await?
            .ok_or_else(|| AppError::from(domain::DomainError::invalid("lyrics", "unknown_language")))?;
        let script = match b.script.trim() {
            "" => l
                .script
                .clone()
                .ok_or_else(|| AppError::from(domain::DomainError::invalid("lyrics", "script_required")))?,
            s => s.to_owned(),
        };
        let id = lyrics::create_in_tx(
            conn,
            p,
            meta,
            song,
            &ContributionInput {
                kind: b.kind.trim().to_owned(),
                language: l.code.clone(),
                script: script.clone(),
                body: b.body.clone(),
                note: b.note.clone(),
                source_contribution_id: None,
            },
        )
        .await?;
        let title = b.title.trim();
        // The song's own name and the English one are on the song itself.
        if !title.is_empty() && l.id != song_language && l.iso639_3 != ENGLISH {
            add_title(conn, p, meta, &l, &script, title, saved).await?;
        }
        let status = lyr_repo::get_contribution(conn, id, false)
            .await?
            .ok_or(not_found("contribution"))?
            .status;
        saved.statuses.push(status);
    }
    Ok(())
}

async fn save_passages(
    conn: &mut PgConnection,
    p: &Principal,
    meta: &RequestMeta,
    song: Uuid,
    before: &[PassageData],
    after: &[PassageData],
) -> Result<(), AppError> {
    passage_repo::replace(conn, song, after, p.user_id).await?;
    let listed = |l: &[PassageData]| {
        snapshot(
            &l.iter()
                .map(|x| (x.section_id, x.verse_from, x.verse_to, x.relation.clone()))
                .collect::<Vec<_>>(),
        )
    };
    record(
        conn,
        p,
        meta,
        "song.passages_changed",
        "song",
        song,
        listed(before),
        listed(after),
    )
    .await?;
    Ok(())
}

/// Brings the song's page address up to date with its English name, in the same transaction as the
/// change, so the link handed back works at once.
async fn address(conn: &mut PgConnection, id: Uuid) -> Result<String, AppError> {
    infrastructure::seo::sync(conn, "song", id).await?;
    Ok(infrastructure::seo::song_address(conn, id).await?)
}

// ---------- create ----------

/// Checks a whole new song without writing anything (the bulk import's dry run).
pub(crate) async fn check_new(app: &App, i: &SongInput, blocks: &[LyricInput]) -> Result<(), AppError> {
    let mut conn = app.pool.acquire().await?;
    let mut v = Violations::default();
    let (_, language) = validate(&mut conn, &mut v, i, None).await?;
    check_blocks(&mut conn, &mut v, blocks, language.as_ref()).await?;
    passages::check(&mut conn, &mut v, i.passages.as_deref().unwrap_or_default(), &[]).await?;
    Ok(v.finish()?)
}

/// Saves a new song with whatever lyrics it comes with. `allow_duplicate` makes it even when the album
/// already has a song of this name. This is the shared core of [`create`] and the bulk import: the caller
/// applies rate limits and decides whether lyrics are required.
pub async fn save_new(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    i: SongInput,
    blocks: &[LyricInput],
    allow_duplicate: bool,
) -> Result<Saved, AppError> {
    settle(
        async {
            let mut tx = AppTx::begin(&app.pool).await?;
            let mut v = Violations::default();
            let (data, language) = validate(&mut tx, &mut v, &i, None).await?;
            check_blocks(&mut tx, &mut v, blocks, language.as_ref()).await?;
            if blocks.iter().any(|b| b.contribution_id.is_some()) {
                v.push("lyrics", "not_allowed");
            }
            let links = passages::check(&mut tx, &mut v, i.passages.as_deref().unwrap_or_default(), &[]).await?;
            v.finish()?;
            let mut d = data.expect("valid when no violations");
            repo::lock_names(&mut tx).await?;
            if let Some(Some(a)) = i.album.as_ref().map(|a| a.as_ref().filter(|a| !a.is_blank())) {
                let id = album(&mut tx, p, meta, a, &d, i.album_kind.as_deref()).await?;
                d.album_id = Some(id);
                // A song of this name already on the album: ask, do not guess.
                if !allow_duplicate {
                    let found = repo::songs_titled(&mut tx, &d.title, Some(id)).await?;
                    if !found.is_empty() {
                        return Err(AppError::Ambiguous {
                            code: "possible_duplicate",
                            candidates: found,
                        });
                    }
                }
            }
            let credits = credits(&mut tx, p, meta, &i, &[]).await?;
            let (d, terms) = canonical_spellings(&mut tx, d, p.user_id).await?;
            let row = repo::insert_song(&mut tx, &d, &terms, p.user_id).await?;
            record(&mut tx, p, meta, "song.created", "song", row.id, None, snapshot(&row)).await?;
            if !credits.is_empty() {
                repo::replace_credits(&mut tx, row.id, &credits).await?;
                record(
                    &mut tx,
                    p,
                    meta,
                    "credits.changed",
                    "song",
                    row.id,
                    None,
                    snapshot(&credits),
                )
                .await?;
            }
            if !links.is_empty() {
                save_passages(&mut tx, p, meta, row.id, &[], &links).await?;
            }
            let mut saved = Saved {
                id: row.id,
                slug: String::new(),
                statuses: Vec::new(),
                kept_titles: Vec::new(),
            };
            write_lyrics(&mut tx, p, meta, row.id, row.language_id, blocks, &mut saved).await?;
            saved.slug = address(&mut tx, row.id).await?;
            tx.commit().await?;
            Ok(saved)
        }
        .await,
    )
}

/// The "new song" form: open to every signed-in member, and it needs at least one set of lyrics.
pub async fn create(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    i: SongInput,
    mut blocks: Vec<LyricInput>,
    allow_duplicate: bool,
) -> Result<Saved, AppError> {
    crate::community::throttle_member(app, p, "contribute").await?;
    blocks.retain(|b| !b.body.trim().is_empty());
    if blocks.is_empty() {
        return Err(domain::DomainError::invalid("lyrics", "required").into());
    }
    save_new(app, p, meta, i, &blocks, allow_duplicate).await
}

// ---------- edit ----------

/// Nothing that already has a value changes.
fn fills(cur: &SongData, new: &SongData) -> bool {
    new.title == cur.title
        && new.category == cur.category
        && new.language_id == cur.language_id
        && fillable(&cur.original_title, &new.original_title)
        && fillable(&cur.album_id, &new.album_id)
        && fillable(&cur.year, &new.year)
        && fillable(&cur.raga, &new.raga)
        && fillable(&cur.religion, &new.religion)
        && fillable(&cur.deity, &new.deity)
        && (cur.tags.is_empty() || cur.tags == new.tags)
        && fillable(&cur.devotional_form, &new.devotional_form)
        && fillable(&cur.source_work, &new.source_work)
        && (cur.occasions.is_empty() || cur.occasions == new.occasions)
        && fillable(&cur.youtube_id, &new.youtube_id)
}

/// A role that already has people keeps exactly them.
fn fills_credits(cur: &[CreditData], new: &[CreditData]) -> bool {
    CreditRole::ALL.iter().all(|r| {
        let of = |list: &[CreditData]| {
            list.iter()
                .filter(|c| c.role == r.as_str())
                .map(|c| c.artist_id)
                .collect::<Vec<_>>()
        };
        let before = of(cur);
        before.is_empty() || before == of(new)
    })
}

fn same_credits(a: &[CreditData], b: &[CreditData]) -> bool {
    let set = |list: &[CreditData]| {
        list.iter()
            .map(|c| (c.artist_id, c.role.clone()))
            .collect::<HashSet<_>>()
    };
    // Order within a role matters; the grouping of roles does not.
    set(a) == set(b)
        && CreditRole::ALL.iter().all(|r| {
            a.iter()
                .filter(|c| c.role == r.as_str())
                .eq(b.iter().filter(|c| c.role == r.as_str()))
        })
}

/// The edit page: the same fields, plus new lyrics and new revisions, saved together.
pub async fn update(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    id: Uuid,
    expected_version: Option<i32>,
    i: SongInput,
    mut blocks: Vec<LyricInput>,
) -> Result<Saved, AppError> {
    // A new lyric left empty is not one; an existing lyric cannot be emptied.
    blocks.retain(|b| b.contribution_id.is_some() || !b.body.trim().is_empty());
    if !blocks.is_empty() {
        crate::community::throttle_member(app, p, "contribute").await?;
    }
    settle(
        async {
            let mut tx = AppTx::begin(&app.pool).await?;
            let cur = repo::get_song(&mut tx, id, true).await?.ok_or(not_found("song"))?;
            cat::refuse_hidden(&mut tx, "song", id).await?;
            let editor = authz::is_editor(p, cur.created_by);
            check_version(expected_version, cur.version)?;
            let mut v = Violations::default();
            let (data, language) = validate(&mut tx, &mut v, &i, Some(&cur)).await?;
            check_blocks(&mut tx, &mut v, &blocks, language.as_ref()).await?;
            let linked = passages::data_of(&passage_repo::of_song(&mut tx, id).await?);
            let links = match &i.passages {
                Some(given) => Some(passages::check(&mut tx, &mut v, given, &linked).await?),
                None => None,
            };
            v.finish()?;
            let links = links.filter(|l| *l != linked);
            let mut d = data.expect("valid when no violations");
            repo::lock_names(&mut tx).await?;
            match &i.album {
                None => {}
                Some(a) => {
                    d.album_id = match a.as_ref().filter(|a| !a.is_blank()) {
                        Some(a) => Some(album(&mut tx, p, meta, a, &d, i.album_kind.as_deref()).await?),
                        None => None,
                    };
                }
            }
            let before: Vec<CreditData> = repo::list_credits(&mut tx, id)
                .await?
                .into_iter()
                .map(|c| CreditData {
                    artist_id: c.artist_id,
                    role: c.role,
                })
                .collect();
            let after = credits(&mut tx, p, meta, &i, &before).await?;
            let (d, terms) = canonical_spellings(&mut tx, d, p.user_id).await?;
            // Anyone signed in may add what is missing; changing what is there is for the creator and
            // moderators. A refusal rolls back everything, including records made for typed names.
            let relinked = links.is_some() && !linked.is_empty();
            if !editor && (!fills(&cur.data(), &d) || !fills_credits(&before, &after) || relinked) {
                return Err(AppError::Forbidden);
            }
            let details_changed = d != cur.data();
            let credits_changed = !same_credits(&before, &after);
            if details_changed || credits_changed || links.is_some() {
                let row = repo::update_song(&mut tx, id, &d, &terms).await?;
                if details_changed {
                    record(
                        &mut tx,
                        p,
                        meta,
                        "song.updated",
                        "song",
                        id,
                        snapshot(&cur),
                        snapshot(&row),
                    )
                    .await?;
                }
                if credits_changed {
                    repo::replace_credits(&mut tx, id, &after).await?;
                    record(
                        &mut tx,
                        p,
                        meta,
                        "credits.changed",
                        "song",
                        id,
                        snapshot(&before),
                        snapshot(&after),
                    )
                    .await?;
                }
            }
            if let Some(links) = &links {
                save_passages(&mut tx, p, meta, id, &linked, links).await?;
            }
            let mut saved = Saved {
                id,
                slug: String::new(),
                statuses: Vec::new(),
                kept_titles: Vec::new(),
            };
            write_lyrics(&mut tx, p, meta, id, d.language_id, &blocks, &mut saved).await?;
            saved.slug = address(&mut tx, id).await?;
            tx.commit().await?;
            Ok(saved)
        }
        .await,
    )
}

/// Adds one lyric (a translation, a transliteration, or another original) to a song that exists.
pub async fn add_lyrics(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    id: Uuid,
    block: LyricInput,
) -> Result<Saved, AppError> {
    crate::community::throttle_member(app, p, "contribute").await?;
    settle(
        async {
            let mut tx = AppTx::begin(&app.pool).await?;
            let cur = repo::get_song(&mut tx, id, false).await?.ok_or(not_found("song"))?;
            let block = LyricInput {
                contribution_id: None,
                ..block
            };
            let own = language(&mut tx, &cur.language).await?;
            let mut v = Violations::default();
            check_blocks(&mut tx, &mut v, std::slice::from_ref(&block), own.as_ref()).await?;
            v.finish()?;
            let mut saved = Saved {
                id,
                slug: String::new(),
                statuses: Vec::new(),
                kept_titles: Vec::new(),
            };
            write_lyrics(
                &mut tx,
                p,
                meta,
                id,
                cur.language_id,
                std::slice::from_ref(&block),
                &mut saved,
            )
            .await?;
            saved.slug = address(&mut tx, id).await?;
            tx.commit().await?;
            Ok(saved)
        }
        .await,
    )
}

// ---------- reads ----------

/// The song meant by an id or by a page address, current or earlier. Whether the caller may see it is
/// for [`get`] to say.
pub async fn id_of(app: &App, key: &str) -> Result<Uuid, AppError> {
    if let Ok(id) = Uuid::parse_str(key) {
        return Ok(id);
    }
    if key.is_empty() || key.chars().count() > 200 || key.contains('\0') {
        return Err(not_found("song"));
    }
    let mut conn = app.pool.acquire().await?;
    let wanted = domain::slug::normalize_incoming(key);
    let found = infrastructure::seo::find_slug_any(&mut conn, "song", &wanted).await?;
    Ok(found.ok_or(not_found("song"))?.entity_id)
}

pub async fn get(app: &App, viewer: Option<&Principal>, id: Uuid, lang: Option<&str>) -> Result<SongDetail, AppError> {
    let mut conn = app.pool.acquire().await?;
    let seen = cat::viewer(viewer);
    let (hidden, merged_into) = repo::song_state(&mut conn, id).await?.ok_or(not_found("song"))?;
    // A merged duplicate answers as the song that kept its lyrics.
    let id = merged_into.unwrap_or(id);
    if merged_into.is_none() && hidden && !seen.moderator {
        return Err(not_found("song"));
    }
    // A song nobody has published lyrics for is for signed-in members, who can fill it in.
    if seen.user.is_none() && !repo::is_listed(&mut conn, "song", id).await? {
        return Err(not_found("song"));
    }
    let song = repo::get_song(&mut conn, id, false).await?.ok_or(not_found("song"))?;
    let credits = repo::list_credits(&mut conn, id).await?;
    let mut refs: Vec<Ref> = vec![(EntityType::Song, id, song.title.clone())];
    for c in &credits {
        refs.push((EntityType::Artist, c.artist_id, c.artist_name.clone()));
        refs.push((EntityType::CreditRole, c.role_id, c.role_label.clone()));
    }
    if let (Some(album), Some(title)) = (song.album_id, &song.album_title) {
        refs.push((EntityType::Album, album, title.clone()));
    }
    let names = cat::resolve_names(&mut conn, lang, &refs).await?;
    let can_edit = viewer.is_some_and(|p| authz::is_editor(p, song.created_by));
    let mut links = passages::of_song(&mut conn, id).await?;
    let passages_open = viewer.is_some() && (can_edit || links.is_empty());
    if !can_edit {
        links.retain(|l| l.row.status != "unavailable");
    }
    Ok(SongDetail {
        passages: links,
        passages_open,
        song,
        credits,
        can_edit,
        names,
    })
}

pub async fn list(
    app: &App,
    viewer: Option<&Principal>,
    mut f: SongFilter,
    cursor: Option<&str>,
    limit: Option<i64>,
    lang: Option<&str>,
) -> Result<Listed<SongRow>, AppError> {
    let limit = pagination::limit(limit)?;
    let after = cat::after(cursor)?;
    let mut v = Violations::default();
    f.category = v
        .check(f.category.as_deref().map(|c| dc::category("category", c)).transpose())
        .flatten();
    v.finish()?;
    let mut conn = app.pool.acquire().await?;
    f.viewer = cat::viewer(viewer);
    let rows = repo::list_songs(&mut conn, &f, after, limit + 1).await?;
    let page = cat::page(rows, limit, |r| Cursor {
        ts: r.created_at,
        id: r.id,
    });
    let refs: Vec<Ref> = page
        .items
        .iter()
        .map(|r| (EntityType::Song, r.id, r.title.clone()))
        .collect();
    let names = cat::resolve_names(&mut conn, lang, &refs).await?;
    Ok(Listed { page, names })
}

/// The lyrics of a song for its edit page: what the viewer may read, and which of them they may revise.
pub async fn lyrics_for_viewer(app: &App, p: &Principal, id: Uuid) -> Result<Vec<SongLyric>, AppError> {
    let mut conn = app.pool.acquire().await?;
    let moderator = p.has_role(Role::Moderator);
    let (hidden, _) = repo::song_state(&mut conn, id).await?.ok_or(not_found("song"))?;
    if hidden && !moderator {
        return Err(not_found("song"));
    }
    let rows = lyr_repo::list_for_viewer(&mut conn, id, p.user_id, moderator).await?;
    let mut out = Vec::with_capacity(rows.len());
    for mut row in rows {
        let may_revise = moderator || row.created_by == p.user_id;
        let shown = if may_revise {
            row.current_revision_id
        } else {
            row.published_revision_id
        };
        let Some(shown) = shown else { continue };
        let Some(revision) = lyr_repo::get_revision(&mut conn, shown).await? else {
            continue;
        };
        if !may_revise {
            // Another member sees only what is public.
            row.status = "published".into();
            row.review_note = None;
            row.current_revision_id = None;
        }
        out.push(SongLyric {
            row,
            body: revision.body,
            revision_id: may_revise.then_some(shown),
        });
    }
    Ok(out)
}
