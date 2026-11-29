//! Catalogue persistence. Every function takes a connection so the caller owns the transaction.
//! Values arrive already validated and normalized by `domain::catalogue`.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::error::ErrorKind;
use sqlx::PgConnection;
use uuid::Uuid;

type Res<T> = Result<T, sqlx::Error>;
type After = Option<(DateTime<Utc>, Uuid)>;

/// A constraint violation the application can turn into a domain response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbViolation {
    Unique(String),
    ForeignKey(String),
    /// Deadlock or serialization failure: the request lost a race and may be retried.
    Concurrency,
}

pub fn violation(e: &sqlx::Error) -> Option<DbViolation> {
    let sqlx::Error::Database(d) = e else { return None };
    if matches!(d.code().as_deref(), Some("40P01" | "40001")) {
        return Some(DbViolation::Concurrency);
    }
    let c = d.constraint().unwrap_or_default().to_owned();
    match d.kind() {
        ErrorKind::UniqueViolation => Some(DbViolation::Unique(c)),
        ErrorKind::ForeignKeyViolation => Some(DbViolation::ForeignKey(c)),
        _ => None,
    }
}

/// Case-insensitive prefix pattern for `lower(col) LIKE $n` with LIKE metacharacters escaped.
pub fn like_prefix(raw: Option<&str>) -> Option<String> {
    let s = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let mut out = String::with_capacity(s.len() + 1);
    for c in s.to_lowercase().chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    Some(out)
}

pub async fn missing_artists(conn: &mut PgConnection, ids: &[Uuid]) -> Res<Vec<Uuid>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_scalar(
        "SELECT x FROM unnest($1::uuid[]) AS x WHERE NOT EXISTS (SELECT 1 FROM artists t WHERE t.id = x)",
    )
    .bind(ids)
    .fetch_all(conn)
    .await
}

pub async fn artist_exists(conn: &mut PgConnection, id: Uuid) -> Res<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM artists WHERE id = $1 AND hidden_at IS NULL)")
        .bind(id)
        .fetch_one(conn)
        .await
}

pub async fn album_exists(conn: &mut PgConnection, id: Uuid) -> Res<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM albums WHERE id = $1 AND hidden_at IS NULL)")
        .bind(id)
        .fetch_one(conn)
        .await
}

pub async fn song_exists(conn: &mut PgConnection, id: Uuid) -> Res<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM songs WHERE id = $1)")
        .bind(id)
        .fetch_one(conn)
        .await
}

// ---------- resolving typed names ----------

/// One writer at a time turns typed artist and album names into records, so two songs saved together
/// cannot create the same person or album twice. Held until the transaction ends.
pub async fn lock_names(conn: &mut PgConnection) -> Res<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('catalogue-names', 0))")
        .execute(conn)
        .await
        .map(|_| ())
}

/// The artists a typed name can mean: those with exactly that name, else those with a name, localized
/// name or alias that reads the same (spacing, punctuation and diacritics aside).
pub async fn artists_named(conn: &mut PgConnection, name: &str) -> Res<Vec<Uuid>> {
    let exact: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM artists WHERE lower(name) = lower($1) AND hidden_at IS NULL ORDER BY created_at, id LIMIT 10",
    )
    .bind(name)
    .fetch_all(&mut *conn)
    .await?;
    if !exact.is_empty() {
        return Ok(exact);
    }
    sqlx::query_scalar(
        "SELECT a.id FROM artists a
         WHERE a.id IN (SELECT entity_id FROM search_keys
                        WHERE entity_type = 'artist' AND compact = replace(lyrics_search_key($1), ' ', '') AND compact <> '')
         ORDER BY a.created_at, a.id LIMIT 10",
    )
    .bind(name)
    .fetch_all(conn)
    .await
}

/// The albums a typed title can mean for a song of this language and year. Two films may share a name:
/// an album whose release year differs, or whose songs are all in other languages, is another album.
pub async fn albums_named(conn: &mut PgConnection, title: &str, language: Uuid, year: Option<i16>) -> Res<Vec<Uuid>> {
    sqlx::query_scalar(
        "SELECT al.id FROM albums al
         WHERE lower(al.title) = lower($1) AND al.hidden_at IS NULL
           AND ($3::smallint IS NULL OR al.release_year IS NULL OR al.release_year = $3)
           AND (NOT EXISTS (SELECT 1 FROM songs s WHERE s.album_id = al.id)
                OR EXISTS (SELECT 1 FROM songs s WHERE s.album_id = al.id AND s.language_id = $2))
         ORDER BY al.created_at, al.id LIMIT 10",
    )
    .bind(title)
    .bind(language)
    .bind(year)
    .fetch_all(conn)
    .await
}

/// Songs already carrying this English name, on this album when one is given.
pub async fn songs_titled(conn: &mut PgConnection, title: &str, album: Option<Uuid>) -> Res<Vec<Uuid>> {
    sqlx::query_scalar(
        "SELECT id FROM songs WHERE lower(title) = lower($1) AND ($2::uuid IS NULL OR album_id = $2) AND hidden_at IS NULL
         ORDER BY created_at, id LIMIT 10",
    )
    .bind(title)
    .bind(album)
    .fetch_all(conn)
    .await
}

// ---------- artists ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistData {
    pub name: String,
    pub kind: String,
    pub disambiguation: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ArtistRow {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub disambiguation: Option<String>,
    pub version: i32,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl ArtistRow {
    pub fn data(&self) -> ArtistData {
        ArtistData {
            name: self.name.clone(),
            kind: self.kind.clone(),
            disambiguation: self.disambiguation.clone(),
        }
    }
}

const ARTIST: &str = "id, name, kind, disambiguation, version, created_by, created_at, updated_at";

pub async fn insert_artist(conn: &mut PgConnection, d: &ArtistData, by: Uuid) -> Res<ArtistRow> {
    sqlx::query_as(&format!(
        "INSERT INTO artists (name, kind, disambiguation, created_by) VALUES ($1, $2, $3, $4) RETURNING {ARTIST}"
    ))
    .bind(&d.name)
    .bind(&d.kind)
    .bind(&d.disambiguation)
    .bind(by)
    .fetch_one(conn)
    .await
}

pub async fn update_artist(conn: &mut PgConnection, id: Uuid, d: &ArtistData) -> Res<ArtistRow> {
    sqlx::query_as(&format!(
        "UPDATE artists SET name = $2, kind = $3, disambiguation = $4, version = version + 1, updated_at = now()
         WHERE id = $1 RETURNING {ARTIST}"
    ))
    .bind(id)
    .bind(&d.name)
    .bind(&d.kind)
    .bind(&d.disambiguation)
    .fetch_one(conn)
    .await
}

/// `lock` takes the row lock that serializes writers of this aggregate.
pub async fn get_artist(conn: &mut PgConnection, id: Uuid, lock: bool) -> Res<Option<ArtistRow>> {
    let lock = if lock { " FOR UPDATE" } else { "" };
    sqlx::query_as(&format!("SELECT {ARTIST} FROM artists WHERE id = $1{lock}"))
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// Who is reading a list. Songs awaiting their first published lyric are listed only for the person who
/// added them and for moderators. Hidden records are listed for nobody.
#[derive(Debug, Clone, Copy, Default)]
pub struct Viewer {
    pub user: Option<Uuid>,
    pub moderator: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ArtistFilter {
    pub viewer: Viewer,
    pub kind: Option<String>,
    pub name_prefix: Option<String>,
}

pub async fn list_artists(conn: &mut PgConnection, f: &ArtistFilter, after: After, limit: i64) -> Res<Vec<ArtistRow>> {
    let (ts, id) = after.unzip();
    sqlx::query_as(&format!(
        "SELECT {ARTIST} FROM artists
         WHERE ($1::text IS NULL OR kind = $1)
           AND ($2::text IS NULL OR lower(name) LIKE $2)
           AND ($3::timestamptz IS NULL OR (created_at, id) < ($3, $4))
           AND hidden_at IS NULL AND ($6 OR created_by = $7 OR entity_is_listed('artist', id))
         ORDER BY created_at DESC, id DESC LIMIT $5"
    ))
    .bind(&f.kind)
    .bind(like_prefix(f.name_prefix.as_deref()))
    .bind(ts)
    .bind(id)
    .bind(limit)
    .bind(f.viewer.moderator)
    .bind(f.viewer.user)
    .fetch_all(conn)
    .await
}

/// Whether a hidden artist or album carries this name, so typing it does not bring it back as a new record.
pub async fn hidden_named(conn: &mut PgConnection, kind: &'static str, name: &str) -> Res<bool> {
    let (table, column) = match kind {
        "artist" => ("artists", "name"),
        _ => ("albums", "title"),
    };
    sqlx::query_scalar(&format!(
        "SELECT EXISTS (SELECT 1 FROM {table} WHERE hidden_at IS NOT NULL
             AND replace(lyrics_search_key({column}), ' ', '') = replace(lyrics_search_key($1), ' ', ''))"
    ))
    .bind(name)
    .fetch_one(conn)
    .await
}

// ---------- songs ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SongData {
    pub title: String,
    pub original_title: Option<String>,
    pub category: String,
    pub language_id: Uuid,
    pub album_id: Option<Uuid>,
    pub year: Option<i16>,
    pub raga: Option<String>,
    pub religion: Option<String>,
    pub deity: Option<String>,
    pub tags: Vec<String>,
    pub devotional_form: Option<String>,
    pub source_work: Option<String>,
    pub occasions: Vec<String>,
    /// The 11-character YouTube video id.
    pub youtube_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct SongRow {
    pub id: Uuid,
    /// The words of its page address.
    pub slug: String,
    pub title: String,
    pub original_title: Option<String>,
    pub category: String,
    pub language_id: Uuid,
    /// The song's language as a tag (`ml`, `kok`).
    pub language: String,
    pub album_id: Option<Uuid>,
    pub album_title: Option<String>,
    pub year: Option<i16>,
    pub raga: Option<String>,
    pub religion: Option<String>,
    pub deity: Option<String>,
    pub tags: Vec<String>,
    pub devotional_form: Option<String>,
    pub source_work: Option<String>,
    pub occasions: Vec<String>,
    pub youtube_id: Option<String>,
    pub version: i32,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl SongRow {
    pub fn data(&self) -> SongData {
        SongData {
            title: self.title.clone(),
            original_title: self.original_title.clone(),
            category: self.category.clone(),
            language_id: self.language_id,
            album_id: self.album_id,
            year: self.year,
            raga: self.raga.clone(),
            religion: self.religion.clone(),
            deity: self.deity.clone(),
            tags: self.tags.clone(),
            devotional_form: self.devotional_form.clone(),
            source_work: self.source_work.clone(),
            occasions: self.occasions.clone(),
            youtube_id: self.youtube_id.clone(),
        }
    }
}

/// A song's raga, deity and tags are catalogue entities; reads show their canonical names.
const SONG: &str =
    "songs.id, song_address(songs.id) AS slug, songs.title, songs.original_title, songs.category, songs.language_id,
    (SELECT coalesce(l.iso639_1, l.iso639_3) FROM languages l WHERE l.id = songs.language_id) AS language,
    songs.album_id, (SELECT al.title FROM albums al WHERE al.id = songs.album_id) AS album_title, songs.year,
    (SELECT r.name FROM ragas r WHERE r.id = songs.raga_id) AS raga, songs.religion,
    (SELECT d.name FROM deities d WHERE d.id = songs.deity_id) AS deity,
    ARRAY(SELECT g.name FROM song_tags st JOIN tags g ON g.id = st.tag_id
          WHERE st.song_id = songs.id ORDER BY st.position, g.id) AS tags,
    songs.devotional_form, songs.source_work, songs.occasions, songs.youtube_id,
    songs.version, songs.created_by, songs.created_at, songs.updated_at";

/// Whether a song was taken down, and which song kept its lyrics if it was merged away.
pub async fn song_state(conn: &mut PgConnection, id: Uuid) -> Res<Option<(bool, Option<Uuid>)>> {
    sqlx::query_as("SELECT hidden_at IS NOT NULL, merged_into_id FROM songs WHERE id = $1")
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// Whether an artist or album was taken down. `kind` is a fixed internal name.
pub async fn is_hidden(conn: &mut PgConnection, kind: &'static str, id: Uuid) -> Res<bool> {
    let table = match kind {
        "artist" => "artists",
        "album" => "albums",
        _ => "songs",
    };
    sqlx::query_scalar(&format!(
        "SELECT EXISTS (SELECT 1 FROM {table} WHERE id = $1 AND hidden_at IS NOT NULL)"
    ))
    .bind(id)
    .fetch_one(conn)
    .await
}

pub async fn is_listed(conn: &mut PgConnection, kind: &'static str, id: Uuid) -> Res<bool> {
    sqlx::query_scalar("SELECT entity_is_listed($1, $2)")
        .bind(kind)
        .bind(id)
        .fetch_one(conn)
        .await
}

/// Which entities a song's raga, deity and tags are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Terms {
    pub raga_id: Option<Uuid>,
    pub deity_id: Option<Uuid>,
    pub tag_ids: Vec<Uuid>,
}

pub async fn insert_song(conn: &mut PgConnection, d: &SongData, t: &Terms, by: Uuid) -> Res<SongRow> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO songs (title, original_title, category, language_id, album_id, year, raga_id, religion, deity_id,
                            devotional_form, source_work, occasions, youtube_id, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING id",
    )
    .bind(&d.title)
    .bind(&d.original_title)
    .bind(&d.category)
    .bind(d.language_id)
    .bind(d.album_id)
    .bind(d.year)
    .bind(t.raga_id)
    .bind(&d.religion)
    .bind(t.deity_id)
    .bind(&d.devotional_form)
    .bind(&d.source_work)
    .bind(&d.occasions)
    .bind(&d.youtube_id)
    .bind(by)
    .fetch_one(&mut *conn)
    .await?;
    set_tags(conn, id, &t.tag_ids).await?;
    Ok(get_song(conn, id, false).await?.expect("just inserted"))
}

pub async fn update_song(conn: &mut PgConnection, id: Uuid, d: &SongData, t: &Terms) -> Res<SongRow> {
    sqlx::query(
        "UPDATE songs SET title = $2, original_title = $3, category = $4, language_id = $5, album_id = $6, year = $7,
                raga_id = $8, religion = $9, deity_id = $10, devotional_form = $11, source_work = $12, occasions = $13,
                youtube_id = $14, version = version + 1, updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&d.title)
    .bind(&d.original_title)
    .bind(&d.category)
    .bind(d.language_id)
    .bind(d.album_id)
    .bind(d.year)
    .bind(t.raga_id)
    .bind(&d.religion)
    .bind(t.deity_id)
    .bind(&d.devotional_form)
    .bind(&d.source_work)
    .bind(&d.occasions)
    .bind(&d.youtube_id)
    .execute(&mut *conn)
    .await?;
    set_tags(conn, id, &t.tag_ids).await?;
    Ok(get_song(conn, id, false).await?.expect("just updated"))
}

/// Replaces a song's tags, keeping the order given.
async fn set_tags(conn: &mut PgConnection, id: Uuid, tags: &[Uuid]) -> Res<()> {
    sqlx::query("DELETE FROM song_tags WHERE song_id = $1 AND NOT (tag_id = ANY($2))")
        .bind(id)
        .bind(tags)
        .execute(&mut *conn)
        .await?;
    for (i, tag) in tags.iter().enumerate() {
        sqlx::query(
            "INSERT INTO song_tags (song_id, tag_id, position) VALUES ($1, $2, $3)
             ON CONFLICT (song_id, tag_id) DO UPDATE SET position = EXCLUDED.position",
        )
        .bind(id)
        .bind(tag)
        .bind(i as i32)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

pub async fn get_song(conn: &mut PgConnection, id: Uuid, lock: bool) -> Res<Option<SongRow>> {
    let lock = if lock { " FOR UPDATE OF songs" } else { "" };
    sqlx::query_as(&format!("SELECT {SONG} FROM songs WHERE id = $1{lock}"))
        .bind(id)
        .fetch_optional(conn)
        .await
}

/// The entity a typed raga, deity or tag stands for. Matches by normalized name, verified localization or
/// alias, and by phonetic key, so "Mohanam" and "മോഹനം" are the same one. Nothing matches: a new entity is
/// created from the text as written. `kind` is a fixed internal name, never user input.
pub async fn resolve_term(conn: &mut PgConnection, kind: &'static str, text: &str, by: Uuid) -> Res<(Uuid, String)> {
    debug_assert!(matches!(kind, "raga" | "deity" | "tag"));
    let table = match kind {
        "raga" => "ragas",
        "deity" => "deities",
        _ => "tags",
    };
    // One writer at a time per kind, so two songs saved together cannot create the same entity twice.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("term:{kind}"))
        .execute(&mut *conn)
        .await?;
    let found: Option<(Uuid, String)> = sqlx::query_as(&format!(
        "WITH q AS (SELECT replace(lyrics_search_key($2), ' ', '') AS c, lyrics_phonetic_key($2) AS p)
         SELECT e.id, e.name FROM search_keys s JOIN {table} e ON e.id = s.entity_id, q
         WHERE s.entity_type = $1 AND q.c <> '' AND (s.compact = q.c OR (q.p <> '' AND s.phon = q.p))
         ORDER BY (s.compact = q.c) DESC, (s.origin = 'name') DESC, e.created_at, e.id LIMIT 1"
    ))
    .bind(kind)
    .bind(text)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(hit) = found {
        return Ok(hit);
    }
    sqlx::query_as(&format!(
        "INSERT INTO {table} (name, created_by) VALUES ($1, $2) RETURNING id, name"
    ))
    .bind(text)
    .bind(by)
    .fetch_one(conn)
    .await
}

/// The entity ids a raga, deity or tag filter text stands for (same matching as `resolve_term`, never creates).
pub async fn find_terms(conn: &mut PgConnection, kind: &'static str, text: &str) -> Res<Vec<Uuid>> {
    sqlx::query_scalar(
        "WITH q AS (SELECT replace(lyrics_search_key($2), ' ', '') AS c, lyrics_phonetic_key($2) AS p)
         SELECT DISTINCT s.entity_id FROM search_keys s, q
         WHERE s.entity_type = $1 AND q.c <> '' AND (s.compact = q.c OR (q.p <> '' AND s.phon = q.p))",
    )
    .bind(kind)
    .bind(text)
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone, Default)]
pub struct SongFilter {
    pub viewer: Viewer,
    pub artist_id: Option<Uuid>,
    pub album_id: Option<Uuid>,
    /// A language code: `ml` or `mal`.
    pub language: Option<String>,
    pub title_prefix: Option<String>,
    pub category: Option<String>,
    pub raga: Option<String>,
    pub deity: Option<String>,
    pub tag: Option<String>,
}

pub async fn list_songs(conn: &mut PgConnection, f: &SongFilter, after: After, limit: i64) -> Res<Vec<SongRow>> {
    let (ts, id) = after.unzip();
    // Filter text means the entities it names, whatever the spelling or script.
    let raga = match &f.raga {
        Some(t) => Some(find_terms(conn, "raga", t).await?),
        None => None,
    };
    let deity = match &f.deity {
        Some(t) => Some(find_terms(conn, "deity", t).await?),
        None => None,
    };
    let tag = match &f.tag {
        Some(t) => Some(find_terms(conn, "tag", t).await?),
        None => None,
    };
    sqlx::query_as(&format!(
        "SELECT {SONG} FROM songs
         WHERE ($1::uuid IS NULL OR EXISTS (SELECT 1 FROM song_credits k WHERE k.song_id = songs.id AND k.artist_id = $1))
           AND ($2::uuid IS NULL OR album_id = $2)
           AND ($3::text IS NULL OR lower(title) LIKE $3)
           AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5))
           AND ($7::text IS NULL OR category = $7)
           AND ($8::uuid[] IS NULL OR raga_id = ANY($8))
           AND ($9::uuid[] IS NULL OR deity_id = ANY($9))
           AND ($10::uuid[] IS NULL OR EXISTS (SELECT 1 FROM song_tags st WHERE st.song_id = songs.id AND st.tag_id = ANY($10)))
           AND ($11::text IS NULL OR language_id IN (SELECT l.id FROM languages l
                WHERE lower(l.iso639_1) = lower($11) OR l.iso639_3 = lower($11)))
           AND hidden_at IS NULL AND ($12 OR created_by = $13 OR entity_is_listed('song', id))
         ORDER BY created_at DESC, id DESC LIMIT $6"
    ))
    .bind(f.artist_id)
    .bind(f.album_id)
    .bind(like_prefix(f.title_prefix.as_deref()))
    .bind(ts)
    .bind(id)
    .bind(limit)
    .bind(&f.category)
    .bind(raga)
    .bind(deity)
    .bind(tag)
    .bind(&f.language)
    .bind(f.viewer.moderator)
    .bind(f.viewer.user)
    .fetch_all(conn)
    .await
}

// ---------- credits ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CreditData {
    pub artist_id: Uuid,
    pub role: String,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CreditRow {
    pub artist_id: Uuid,
    pub artist_name: String,
    pub role: String,
    pub role_id: Uuid,
    pub role_category: String,
    pub role_label: String,
}

pub async fn list_credits(conn: &mut PgConnection, song_id: Uuid) -> Res<Vec<CreditRow>> {
    sqlx::query_as(
        "SELECT k.artist_id, a.name AS artist_name, k.role, r.id AS role_id, r.category AS role_category,
                r.label_en AS role_label
         FROM song_credits k JOIN artists a ON a.id = k.artist_id JOIN credit_roles r ON r.code = k.role
         WHERE k.song_id = $1 ORDER BY k.position, k.id",
    )
    .bind(song_id)
    .fetch_all(conn)
    .await
}

/// Replaces the whole credit list (order preserved).
pub async fn replace_credits(conn: &mut PgConnection, song_id: Uuid, credits: &[CreditData]) -> Res<()> {
    sqlx::query("DELETE FROM song_credits WHERE song_id = $1")
        .bind(song_id)
        .execute(&mut *conn)
        .await?;
    for (i, c) in credits.iter().enumerate() {
        sqlx::query("INSERT INTO song_credits (song_id, artist_id, role, position) VALUES ($1, $2, $3, $4)")
            .bind(song_id)
            .bind(c.artist_id)
            .bind(&c.role)
            .bind(i as i32)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ArtistCreditRow {
    pub song_id: Uuid,
    pub song_slug: String,
    pub title: String,
    pub role: String,
    pub role_id: Uuid,
    pub role_category: String,
    pub role_label: String,
}

/// The songs an artist is credited on, newest first, capped.
pub async fn artist_credits(
    conn: &mut PgConnection,
    artist_id: Uuid,
    v: Viewer,
    cap: i64,
) -> Res<Vec<ArtistCreditRow>> {
    sqlx::query_as(
        "SELECT s.id AS song_id, song_address(s.id) AS song_slug, s.title, k.role, cr.id AS role_id, cr.category AS role_category, cr.label_en AS role_label
         FROM song_credits k
         JOIN credit_roles cr ON cr.code = k.role
         JOIN songs s ON s.id = k.song_id
         WHERE k.artist_id = $1 AND s.hidden_at IS NULL
           AND ($3 OR s.created_by = $4 OR entity_is_listed('song', s.id))
         ORDER BY k.created_at DESC, k.id DESC LIMIT $2",
    )
    .bind(artist_id)
    .bind(cap)
    .bind(v.moderator)
    .bind(v.user)
    .fetch_all(conn)
    .await
}

// ---------- albums ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumData {
    pub title: String,
    pub kind: String,
    pub release_year: Option<i16>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct AlbumRow {
    pub id: Uuid,
    pub title: String,
    pub kind: String,
    pub release_year: Option<i16>,
    pub version: i32,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl AlbumRow {
    pub fn data(&self) -> AlbumData {
        AlbumData {
            title: self.title.clone(),
            kind: self.kind.clone(),
            release_year: self.release_year,
        }
    }
}

const ALBUM: &str = "id, title, kind, release_year, version, created_by, created_at, updated_at";

pub async fn insert_album(conn: &mut PgConnection, d: &AlbumData, by: Uuid) -> Res<AlbumRow> {
    sqlx::query_as(&format!(
        "INSERT INTO albums (title, kind, release_year, created_by) VALUES ($1, $2, $3, $4) RETURNING {ALBUM}"
    ))
    .bind(&d.title)
    .bind(&d.kind)
    .bind(d.release_year)
    .bind(by)
    .fetch_one(conn)
    .await
}

pub async fn update_album(conn: &mut PgConnection, id: Uuid, d: &AlbumData) -> Res<AlbumRow> {
    sqlx::query_as(&format!(
        "UPDATE albums SET title = $2, kind = $3, release_year = $4, version = version + 1, updated_at = now()
         WHERE id = $1 RETURNING {ALBUM}"
    ))
    .bind(id)
    .bind(&d.title)
    .bind(&d.kind)
    .bind(d.release_year)
    .fetch_one(conn)
    .await
}

pub async fn get_album(conn: &mut PgConnection, id: Uuid, lock: bool) -> Res<Option<AlbumRow>> {
    let lock = if lock { " FOR UPDATE" } else { "" };
    sqlx::query_as(&format!("SELECT {ALBUM} FROM albums WHERE id = $1{lock}"))
        .bind(id)
        .fetch_optional(conn)
        .await
}

#[derive(Debug, Clone, Default)]
pub struct AlbumFilter {
    pub viewer: Viewer,
    /// Albums with a song this artist is credited on.
    pub artist_id: Option<Uuid>,
    pub kind: Option<String>,
    pub title_prefix: Option<String>,
}

pub async fn list_albums(conn: &mut PgConnection, f: &AlbumFilter, after: After, limit: i64) -> Res<Vec<AlbumRow>> {
    let (ts, id) = after.unzip();
    sqlx::query_as(&format!(
        "SELECT {ALBUM} FROM albums al
         WHERE ($1::uuid IS NULL OR EXISTS (SELECT 1 FROM songs s JOIN song_credits k ON k.song_id = s.id
                                            WHERE s.album_id = al.id AND k.artist_id = $1))
           AND ($2::text IS NULL OR kind = $2)
           AND ($3::text IS NULL OR lower(title) LIKE $3)
           AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5))
           AND hidden_at IS NULL AND ($7 OR created_by = $8 OR entity_is_listed('album', id))
         ORDER BY created_at DESC, id DESC LIMIT $6"
    ))
    .bind(f.artist_id)
    .bind(&f.kind)
    .bind(like_prefix(f.title_prefix.as_deref()))
    .bind(ts)
    .bind(id)
    .bind(limit)
    .bind(f.viewer.moderator)
    .bind(f.viewer.user)
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AlbumSongRow {
    pub id: Uuid,
    pub slug: String,
    pub title: String,
}

/// The songs on an album, in the order they were added, capped.
pub async fn album_songs(conn: &mut PgConnection, album_id: Uuid, v: Viewer, cap: i64) -> Res<Vec<AlbumSongRow>> {
    sqlx::query_as(
        "SELECT id, song_address(id) AS slug, title FROM songs WHERE album_id = $1 AND hidden_at IS NULL
           AND ($3 OR created_by = $4 OR entity_is_listed('song', id))
         ORDER BY created_at, id LIMIT $2",
    )
    .bind(album_id)
    .bind(cap)
    .bind(v.moderator)
    .bind(v.user)
    .fetch_all(conn)
    .await
}

#[cfg(test)]
mod tests {
    use super::like_prefix;

    #[test]
    fn like_prefix_escapes_metacharacters() {
        assert_eq!(like_prefix(Some(" Ab%_\\ ")).as_deref(), Some("ab\\%\\_\\\\%"));
        assert_eq!(like_prefix(Some("  ")), None);
        assert_eq!(like_prefix(None), None);
    }
}
