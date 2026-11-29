//! Links from songs to Library passages. They are part of the song's details, so they follow the song's
//! own rule: anyone signed in may add them to a song that has none; changing them is for the song's creator
//! and moderators. A song keeps its own lyrics whatever it links to.

use crate::library::{trail, tree, Node};
use crate::{authz, App, AppError};
use domain::{Principal, Role, Violations};
use infrastructure::library::{self as lib_repo, WorkRow};
use infrastructure::passages::{self as repo, AttentionRow, PassageData, PassageRow};
use sqlx::PgConnection;
use std::collections::{hash_map::Entry, HashMap};
use uuid::Uuid;

/// Links on one song.
pub const MAX_PER_SONG: usize = 20;
const RELATIONS: [&str; 3] = ["uses", "based_on", "retells"];
const ATTENTION_LIMIT: i64 = 200;

/// A link as a caller gives it.
#[derive(Debug, Clone)]
pub struct PassageInput {
    /// The chapter.
    pub section_id: Uuid,
    /// Left out for the whole chapter.
    pub verse_from: Option<i32>,
    /// The same as `verse_from` when left out.
    pub verse_to: Option<i32>,
    /// `uses`, `based_on` or `retells`.
    pub relation: String,
}

/// The links as they would be stored, with every problem noted against `passages`. A link the song has
/// already is kept even if its passage has since changed; a new one must lead to public text.
pub(crate) async fn check(
    conn: &mut PgConnection,
    v: &mut Violations,
    given: &[PassageInput],
    current: &[PassageData],
) -> Result<Vec<PassageData>, AppError> {
    if given.len() > MAX_PER_SONG {
        v.push("passages", "too_many");
        return Ok(Vec::new());
    }
    let mut out: Vec<PassageData> = Vec::with_capacity(given.len());
    for p in given {
        let relation = p.relation.trim();
        if !RELATIONS.contains(&relation) {
            v.push("passages", "invalid_choice");
            continue;
        }
        let from = p.verse_from;
        let to = p.verse_to.or(from);
        let bad_range = match (from, to) {
            (None, None) => false,
            (Some(a), Some(b)) => !(1..=domain::library::MAX_VERSE as i32).contains(&a) || b < a,
            _ => true,
        };
        if bad_range {
            v.push("passages", "unknown_verse");
            continue;
        }
        let data = PassageData {
            section_id: p.section_id,
            verse_from: from,
            verse_to: to,
            relation: relation.to_owned(),
        };
        let same_place = |o: &PassageData| (o.section_id, o.verse_from, o.verse_to) == (p.section_id, from, to);
        if out.iter().any(same_place) {
            v.push("passages", "duplicate_passage");
            continue;
        }
        if !current.iter().any(same_place) {
            match repo::target(conn, p.section_id, from, to).await? {
                Some(t) if t.is_chapter && t.public => {
                    if !t.has_verses {
                        v.push("passages", "unknown_verse");
                        continue;
                    }
                }
                _ => {
                    v.push("passages", "unknown_chapter");
                    continue;
                }
            }
        }
        out.push(data);
    }
    Ok(out)
}

pub(crate) fn data_of(rows: &[PassageRow]) -> Vec<PassageData> {
    rows.iter()
        .map(|r| PassageData {
            section_id: r.section_id,
            verse_from: r.verse_from,
            verse_to: r.verse_to,
            relation: r.relation.clone(),
        })
        .collect()
}

/// A link with where it leads.
#[derive(Debug, Clone)]
pub struct Passage {
    pub row: PassageRow,
    pub work: WorkRow,
    /// The chapter and the sections above it.
    pub trail: Vec<Node>,
}

/// Names and addresses for links; each work is read once.
async fn resolve(conn: &mut PgConnection, rows: Vec<PassageRow>) -> Result<Vec<Passage>, AppError> {
    let mut works: HashMap<Uuid, (WorkRow, Vec<Node>)> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        if let Entry::Vacant(slot) = works.entry(row.work_id) {
            let Some(work) = lib_repo::work(conn, row.work_id).await? else {
                continue;
            };
            let nodes = tree(lib_repo::sections(conn, work.id).await?);
            slot.insert((work, nodes));
        }
        let (work, nodes) = &works[&row.work_id];
        out.push(Passage {
            trail: trail(nodes, row.section_id),
            work: work.clone(),
            row,
        });
    }
    Ok(out)
}

/// A song's links, all of them: what its edit page works on.
pub(crate) async fn of_song(conn: &mut PgConnection, song_id: Uuid) -> Result<Vec<Passage>, AppError> {
    let rows = repo::of_song(conn, song_id).await?;
    resolve(conn, rows).await
}

/// A song's links as readers see them: those whose chapter can be read.
pub(crate) async fn public_of_song(conn: &mut PgConnection, song_id: Uuid) -> Result<Vec<Passage>, AppError> {
    let mut rows = repo::of_song(conn, song_id).await?;
    rows.retain(|r| r.status != "unavailable");
    resolve(conn, rows).await
}

pub struct Attention {
    pub song: AttentionRow,
    pub passage: Passage,
}

/// Links that no longer lead where they did, for moderators, with the total (the list is capped).
pub async fn attention(app: &App, p: &Principal) -> Result<(Vec<Attention>, i64), AppError> {
    authz::require_role(p, Role::Moderator)?;
    let mut conn = app.pool.acquire().await?;
    let (rows, total) = repo::attention(&mut conn, ATTENTION_LIMIT).await?;
    let mut out = Vec::with_capacity(rows.len());
    for song in rows {
        let row = PassageRow {
            song_id: song.song_id,
            section_id: song.section_id,
            verse_from: song.verse_from,
            verse_to: song.verse_to,
            relation: song.relation.clone(),
            work_id: song.work_id,
            status: song.status.clone(),
        };
        for passage in resolve(&mut conn, vec![row]).await? {
            out.push(Attention {
                song: song.clone(),
                passage,
            });
        }
    }
    Ok((out, total))
}
