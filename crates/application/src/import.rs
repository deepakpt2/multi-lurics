//! Bulk import of songs: one row per song, validated first (a dry run changes nothing) and then
//! written through the same use case as the song form, so every rule and audit entry is the same.
//!
//! A row makes one song with its people and album (found by name, otherwise created) and its original
//! lyrics, published straight away because only moderators import, all in one transaction. A song that is
//! already there (same title on the same album; without an album, same title and year) is skipped, so
//! running a file twice is safe.

use crate::songs::{self, LyricInput, NameRef, SongInput};
use crate::{authz, App, AppError, RequestMeta};
use domain::{Principal, Role};
use std::collections::HashSet;
use uuid::Uuid;

/// Rows per request. The web app sends a big file in several requests.
pub const MAX_ROWS: usize = 100;

#[derive(Debug, Clone, Default)]
pub struct Row {
    /// The name in English.
    pub title: String,
    /// The name in the song's own language; needed unless that is English.
    pub original_title: String,
    /// Language of the song and its lyrics: `ml`, `mal`, or its English name.
    pub language: String,
    /// Script of the lyrics; the language's usual script when blank.
    pub script: String,
    pub lyrics: String,
    pub album: String,
    /// `soundtrack` (default for a film song), `album` (default otherwise), `single`, `ep`, `compilation`.
    pub album_kind: String,
    pub year: Option<i32>,
    pub singers: Vec<String>,
    pub composers: Vec<String>,
    pub lyricists: Vec<String>,
    pub category: String,
    pub religion: String,
    pub deity: String,
    pub raga: String,
    pub devotional_form: String,
    pub source_work: String,
    pub occasions: Vec<String>,
    pub tags: Vec<String>,
    pub youtube: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Dry run: this row would be imported.
    WouldCreate,
    Created,
    /// Already in the catalogue; nothing was written.
    Skipped,
    Failed,
}

#[derive(Debug, Clone)]
pub struct RowResult {
    /// 1-based position in the request.
    pub row: usize,
    pub title: String,
    pub status: Status,
    /// For a skipped row, why; for a failed one, the first problem in words a person can act on.
    pub reason: Option<String>,
    pub problems: Vec<(String, String)>,
    pub song_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub dry_run: bool,
    pub results: Vec<RowResult>,
}

fn blank(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

fn names(list: &[String]) -> Vec<NameRef> {
    list.iter()
        .filter(|n| !n.trim().is_empty())
        .map(|n| NameRef {
            name: n.trim().to_owned(),
            ..Default::default()
        })
        .collect()
}

fn input(r: &Row) -> (SongInput, Vec<LyricInput>) {
    let song = SongInput {
        title: Some(r.title.clone()),
        original_title: Some(blank(&r.original_title)),
        category: Some(r.category.clone()),
        language: Some(r.language.clone()),
        year: Some(r.year),
        singers: Some(names(&r.singers)),
        composers: Some(names(&r.composers)),
        lyricists: Some(names(&r.lyricists)),
        album: Some(blank(&r.album).map(|name| NameRef {
            name,
            ..Default::default()
        })),
        album_kind: blank(&r.album_kind),
        raga: Some(blank(&r.raga)),
        religion: Some(blank(&r.religion)),
        deity: Some(blank(&r.deity)),
        devotional_form: Some(blank(&r.devotional_form)),
        source_work: Some(blank(&r.source_work)),
        occasions: Some(r.occasions.clone()),
        tags: Some(r.tags.clone()),
        youtube: Some(blank(&r.youtube)),
        passages: None,
    };
    let lyrics = blank(&r.lyrics)
        .map(|_| LyricInput {
            kind: "original".into(),
            script: r.script.clone(),
            body: r.lyrics.clone(),
            note: Some("Bulk import".into()),
            ..Default::default()
        })
        .into_iter()
        .collect();
    (song, lyrics)
}

/// Everything wrong with a row that can be known without writing: the song's fields, the lyrics, the
/// language. Returns (field, code) pairs.
async fn check(app: &App, r: &Row) -> Result<Vec<(String, String)>, AppError> {
    let (song, lyrics) = input(r);
    match songs::check_new(app, &song, &lyrics).await {
        Ok(()) => Ok(Vec::new()),
        Err(AppError::Validation(v)) => Ok(v.into_iter().map(|f| (f.field.to_owned(), f.code.to_owned())).collect()),
        Err(e) => Err(e),
    }
}

async fn duplicate(app: &App, r: &Row, seen: &HashSet<(String, String)>) -> Result<bool, AppError> {
    let title = r.title.trim().to_lowercase();
    let album = r.album.trim().to_lowercase();
    if seen.contains(&(title.clone(), album.clone())) {
        return Ok(true);
    }
    let exists: bool = if album.is_empty() {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM songs WHERE lower(title) = $1 AND year IS NOT DISTINCT FROM $2::smallint)",
        )
        .bind(&title)
        .bind(r.year.map(|y| y as i16))
        .fetch_one(&app.pool)
        .await?
    } else {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM songs s JOIN albums a ON a.id = s.album_id
             WHERE lower(s.title) = $1 AND lower(a.title) = $2)",
        )
        .bind(&title)
        .bind(&album)
        .fetch_one(&app.pool)
        .await?
    };
    Ok(exists)
}

fn problems_of(e: &AppError) -> Vec<(String, String)> {
    match e {
        AppError::Validation(v) => v.iter().map(|f| (f.field.to_owned(), f.code.to_owned())).collect(),
        AppError::Forbidden => vec![("row".into(), "forbidden".into())],
        AppError::AmbiguousName { field, .. } => vec![((*field).to_owned(), "ambiguous".into())],
        _ => vec![("row".into(), "internal".into())],
    }
}

/// Imports (or, with `dry_run`, only checks) the rows. A row that fails does not stop the others.
/// Moderators and admins only.
pub async fn songs(
    app: &App,
    p: &Principal,
    meta: &RequestMeta,
    rows: Vec<Row>,
    dry_run: bool,
) -> Result<Report, AppError> {
    authz::require_role(p, Role::Moderator)?;
    if rows.is_empty() {
        return Err(domain::DomainError::invalid("rows", "required").into());
    }
    if rows.len() > MAX_ROWS {
        return Err(domain::DomainError::invalid("rows", "too_many").into());
    }
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut results = Vec::with_capacity(rows.len());
    for (i, r) in rows.iter().enumerate() {
        let mut res = RowResult {
            row: i + 1,
            title: r.title.trim().to_owned(),
            status: Status::Failed,
            reason: None,
            problems: Vec::new(),
            song_id: None,
        };
        let problems = check(app, r).await?;
        if !problems.is_empty() {
            res.problems = problems;
        } else if duplicate(app, r, &seen).await? {
            res.status = Status::Skipped;
            res.reason = Some("already_exists".into());
        } else if dry_run {
            res.status = Status::WouldCreate;
            seen.insert((r.title.trim().to_lowercase(), r.album.trim().to_lowercase()));
        } else {
            let (song, lyrics) = input(r);
            match songs::save_new(app, p, meta, song, &lyrics, true).await {
                Ok(saved) => {
                    res.status = Status::Created;
                    res.song_id = Some(saved.id);
                    seen.insert((r.title.trim().to_lowercase(), r.album.trim().to_lowercase()));
                }
                Err(e @ AppError::Internal(_)) => {
                    tracing::error!(error = %e, row = i + 1, "bulk import row failed");
                    res.problems = problems_of(&e);
                }
                Err(e) => res.problems = problems_of(&e),
            }
        }
        results.push(res);
    }
    Ok(Report { dry_run, results })
}
