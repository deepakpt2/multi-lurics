//! SQL behind the Postgres search implementation: the published-only `search_documents` read
//! model (migration 0007), ranking weights from `settings`, display facts and usage metrics.
//! Nothing here is exposed to API clients; the application layer hides it behind `SearchService`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

type Res<T> = Result<T, sqlx::Error>;

/// Ranking weights. Defaults mirror the seeded `search_ranking` setting; any key missing from the
/// stored JSON falls back to them, so a partial override is safe.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Ranking {
    pub class_weights: ClassWeights,
    pub origin_multipliers: OriginMultipliers,
    pub type_bonus: TypeBonus,
    pub popularity_weight: f64,
    /// Popularity can reorder results within a class but never lift one over the next class.
    pub popularity_cap: f64,
    pub language_boost: f64,
    pub min_suggest_chars: usize,
    pub cache_max_age_secs: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClassWeights {
    pub exact: f64,
    pub normalized: f64,
    pub prefix: f64,
    pub fuzzy: f64,
    /// Lyrics: the text typed opens the song, starts one of its lines, or is somewhere inside a line.
    /// Below a title match, in that order, so a song that opens with the words comes before one that
    /// merely contains them.
    pub lyric_opening: f64,
    pub lyric_line: f64,
    pub lyric_inside: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OriginMultipliers {
    pub name: f64,
    pub localization: f64,
    pub transliteration: f64,
    pub alias: f64,
    /// Raga, deity or tag of a song.
    pub metadata: f64,
    /// The words of a published lyric.
    pub lyrics: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TypeBonus {
    pub song: f64,
    pub album: f64,
    pub artist: f64,
    pub work: f64,
    pub chapter: f64,
}

impl Default for ClassWeights {
    fn default() -> Self {
        Self {
            exact: 100.0,
            normalized: 90.0,
            prefix: 70.0,
            fuzzy: 40.0,
            lyric_opening: 60.0,
            lyric_line: 50.0,
            lyric_inside: 30.0,
        }
    }
}
impl Default for OriginMultipliers {
    fn default() -> Self {
        Self {
            name: 1.0,
            localization: 1.0,
            transliteration: 0.95,
            alias: 0.9,
            metadata: 0.8,
            lyrics: 1.0,
        }
    }
}
impl Default for TypeBonus {
    fn default() -> Self {
        Self {
            song: 4.0,
            album: 2.0,
            artist: 1.0,
            work: 3.0,
            chapter: 0.0,
        }
    }
}
impl Default for Ranking {
    fn default() -> Self {
        Self {
            class_weights: ClassWeights::default(),
            origin_multipliers: OriginMultipliers::default(),
            type_bonus: TypeBonus::default(),
            popularity_weight: 2.0,
            popularity_cap: 10.0,
            language_boost: 5.0,
            min_suggest_chars: 2,
            cache_max_age_secs: 30,
        }
    }
}

/// Indic scripts the phonetic key can romanize live in this range (Devanagari to Malayalam).
const INDIC: &str = r"'[\u0900-\u0D7F]'";

/// A condition on a `search_documents d` row: it sounds like the start of `q`, across scripts, so
/// "യേശുദാസ്" finds "Yesudas" and the other way round before anybody has linked the two names. Only
/// when one side is in an Indic script: between two Latin spellings this would match far too loosely.
/// The keys are computed once per query (the scalar subqueries), not once per row.
pub(crate) fn push_sounds_like(qb: &mut QueryBuilder<'_, Postgres>, q: &str) {
    qb.push("(length((SELECT lyrics_phonetic_key(")
        .push_bind(q.to_owned())
        .push(", false))) >= 3 AND (d.phon LIKE (SELECT lyrics_phonetic_key(")
        .push_bind(q.to_owned())
        .push(")) || '%' OR d.phon LIKE (SELECT lyrics_phonetic_key(")
        .push_bind(q.to_owned())
        .push(", false)) || '%') AND (")
        .push_bind(q.to_owned())
        .push(format!(" ~ {INDIC} OR d.display ~ {INDIC}))"));
}

pub async fn load_ranking(conn: &mut PgConnection) -> Res<Ranking> {
    let value: Option<Value> = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'search_ranking'")
        .fetch_optional(conn)
        .await?;
    Ok(match value.map(serde_json::from_value) {
        Some(Ok(r)) => r,
        Some(Err(e)) => {
            tracing::warn!(error = %e, "search_ranking setting is invalid; using defaults");
            Ranking::default()
        }
        None => Ranking::default(),
    })
}

pub struct Query<'a> {
    pub q: &'a str,
    pub types: &'a [&'a str],
    pub contributors_only: bool,
    pub language_id: Option<Uuid>,
    pub limit: i64,
    /// Keyset position of the last row of the previous page: (score, entity id).
    pub after: Option<(i64, Uuid)>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Row {
    pub entity_type: String,
    pub entity_id: Uuid,
    pub origin: String,
    pub class: String,
    pub display: String,
    pub score: i64,
    /// A Library passage: the verses that hold the words (0 for the lines before the first verse).
    #[sqlx(default)]
    pub verse_from: Option<i32>,
    #[sqlx(default)]
    pub verse_to: Option<i32>,
    /// The text of the chapter those verses are in.
    #[sqlx(default)]
    pub edition_id: Option<Uuid>,
}

/// Exact → normalized → prefix → sounds-alike (across scripts) → fuzzy classes, weighted by where the name came from, plus a bounded
/// popularity and language boost. One row per entity (its best name). Hidden names are re-checked
/// against their source rows so an unverified name never matches while the worker catches up.
pub async fn search(conn: &mut PgConnection, ranking: &Ranking, q: &Query<'_>) -> Res<Vec<Row>> {
    let cfg = serde_json::to_value(ranking).expect("ranking serializes");
    let types: Vec<String> = q.types.iter().map(|t| (*t).to_owned()).collect();
    sqlx::query_as(
        // `indic`, `p` and `pp` serve matching across scripts: the rule of `push_sounds_like`.
        "WITH q AS (SELECT lyrics_search_key($1) AS k, replace(lyrics_search_key($1), ' ', '') AS c, lower(btrim($1)) AS raw,
                           lyrics_phonetic_key($1) AS p, lyrics_phonetic_key($1, false) AS pp,
                           $1 ~ '[\\u0900-\\u0D7F]' AS indic),
              w AS (SELECT $5::jsonb AS j),
              cand AS (
                SELECT d.entity_type, d.entity_id, d.origin, d.display, d.popularity,
                       CASE WHEN lower(d.display) = q.raw THEN 'exact'
                            WHEN d.key = q.k OR d.compact = q.c THEN 'normalized'
                            WHEN d.key LIKE q.k || '%' OR d.compact LIKE q.c || '%' THEN 'prefix'
                            WHEN length(q.pp) >= 3 AND (q.indic OR d.display ~ '[\\u0900-\\u0D7F]')
                                 AND (d.phon LIKE q.p || '%' OR d.phon LIKE q.pp || '%') THEN 'phonetic'
                            ELSE 'fuzzy' END AS class,
                       similarity(d.key, q.k)::float8 AS sim,
                       (d.language_id IS NOT NULL AND d.language_id = $4) AS lang_hit
                FROM search_documents d, q
                WHERE d.entity_type = ANY($2) AND q.c <> ''
                  AND (NOT $3 OR d.contributor)
                  AND (d.compact = q.c OR d.key LIKE q.k || '%' OR d.compact LIKE q.c || '%' OR d.key % q.k
                       OR (length(q.pp) >= 3 AND (q.indic OR d.display ~ '[\\u0900-\\u0D7F]')
                           AND (d.phon LIKE q.p || '%' OR d.phon LIKE q.pp || '%')))
                  AND (d.origin IN ('name', 'metadata')
                       OR (d.origin = 'alias' AND EXISTS (
                            SELECT 1 FROM entity_aliases a WHERE a.id = d.source_id AND a.verification_state = 'verified'))
                       OR (d.origin IN ('localization', 'transliteration') AND EXISTS (
                            SELECT 1 FROM entity_localizations l WHERE l.id = d.source_id AND l.verification_state = 'verified')))
                UNION ALL
                -- The words of published lyrics, anywhere in the text (trigram index on `key`; three or more
                -- characters). How early the words come decides the class, and the line that holds them is shown.
                SELECT 'song', m.song_id, 'lyrics', m.snippet, 0, m.class, 1.0::float8, m.lang_hit
                FROM (
                  SELECT s.song_id, s.lang_hit, s.rank,
                         CASE s.rank WHEN 1 THEN 'lyric_opening' WHEN 2 THEN 'lyric_line' ELSE 'lyric_inside' END AS class,
                         split_part(v.body, E'\n', s.line) AS snippet
                  FROM (
                    SELECT ls.song_id, ls.contribution_id, (ls.language_id = $4) AS lang_hit,
                           CASE WHEN (SELECT l FROM unnest(ls.lines) l WHERE l <> '' LIMIT 1) LIKE q.k || '%' THEN 1
                                WHEN EXISTS (SELECT 1 FROM unnest(ls.lines) l WHERE l LIKE q.k || '%') THEN 2
                                ELSE 3 END AS rank,
                           COALESCE((SELECT i FROM generate_subscripts(ls.lines, 1) i WHERE ls.lines[i] LIKE q.k || '%' ORDER BY i LIMIT 1),
                                    (SELECT i FROM generate_subscripts(ls.lines, 1) i WHERE ls.lines[i] LIKE '%' || q.k || '%' ORDER BY i LIMIT 1),
                                    1) AS line
                    FROM lyric_search ls, q
                    WHERE 'song' = ANY($2) AND NOT $3 AND char_length(q.c) >= 3 AND ls.key LIKE '%' || q.k || '%'
                    ORDER BY 4, 1 LIMIT 600
                  ) s
                  JOIN contributions c ON c.id = s.contribution_id
                  JOIN lyric_revisions v ON v.id = c.published_revision_id
                ) m
              ),
              scored AS (
                SELECT cand.*,
                       (w.j->'class_weights'->>(CASE WHEN cand.class = 'phonetic' THEN 'prefix' ELSE cand.class END))::float8
                         * CASE WHEN cand.class = 'fuzzy' THEN cand.sim WHEN cand.class = 'phonetic' THEN 0.8 ELSE 1 END
                         * (w.j->'origin_multipliers'->>cand.origin)::float8
                       + LEAST((w.j->>'popularity_cap')::float8,
                               (w.j->>'popularity_weight')::float8 * ln(1 + cand.popularity::float8))
                       + CASE WHEN cand.lang_hit THEN (w.j->>'language_boost')::float8 ELSE 0 END
                       + COALESCE((w.j->'type_bonus'->>cand.entity_type)::float8, 0) AS score
                FROM cand, w
              ),
              best AS (
                SELECT DISTINCT ON (entity_type, entity_id) entity_type, entity_id, origin, class, display,
                       round(score * 1000)::bigint AS score
                FROM scored ORDER BY entity_type, entity_id, score DESC, origin
              )
         SELECT entity_type, entity_id, origin, class, display, score FROM best
         WHERE ($6::bigint IS NULL OR (score, entity_id) < ($6, $7))
         ORDER BY score DESC, entity_id DESC LIMIT $8",
    )
    .bind(q.q)
    .bind(types)
    .bind(q.contributors_only)
    .bind(q.language_id)
    .bind(cfg)
    .bind(q.after.map(|a| a.0))
    .bind(q.after.map(|a| a.1))
    .bind(q.limit)
    .fetch_all(conn)
    .await
}

/// The same classes and weights over the Library: `work` (its names, author, deity and tags) and
/// `chapter` (a section's titles, and the words of its published texts). Only what the public can read:
/// no hidden work, and no work or section without published text. Chapters that match equally well keep
/// their reading order, by a tie-break too small to move one past a better match.
pub async fn search_library(conn: &mut PgConnection, ranking: &Ranking, q: &Query<'_>) -> Res<Vec<Row>> {
    let cfg = serde_json::to_value(ranking).expect("ranking serializes");
    let types: Vec<String> = q.types.iter().map(|t| (*t).to_owned()).collect();
    sqlx::query_as(
        "WITH q AS (SELECT lyrics_search_key($1) AS k, replace(lyrics_search_key($1), ' ', '') AS c, lower(btrim($1)) AS raw,
                           lyrics_phonetic_key($1) AS p, lyrics_phonetic_key($1, false) AS pp,
                           $1 ~ '[ऀ-ൿ]' AS indic),
              w AS (SELECT $4::jsonb AS j),
              named AS (
                SELECT CASE WHEN n.section_id IS NULL THEN 'work' ELSE 'chapter' END AS entity_type,
                       coalesce(n.section_id, n.work_id) AS entity_id, n.origin, n.display, n.key, n.compact, n.phon,
                       n.language_id
                FROM library_name_search n
                UNION ALL
                SELECT 'work', m.work_id, 'metadata', entity_label(m.t, m.term), k.key, k.compact, k.phon, NULL
                FROM (SELECT id AS work_id, 'deity'::text AS t, deity_id AS term FROM library_works WHERE deity_id IS NOT NULL
                      UNION ALL SELECT work_id, 'tag', tag_id FROM library_work_tags) m
                JOIN search_keys k ON k.entity_type = m.t AND k.entity_id = m.term
              ),
              cand AS (
                SELECT d.entity_type, d.entity_id, d.origin, d.display,
                       CASE WHEN lower(d.display) = q.raw THEN 'exact'
                            WHEN d.key = q.k OR d.compact = q.c THEN 'normalized'
                            WHEN d.key LIKE q.k || '%' OR d.compact LIKE q.c || '%' THEN 'prefix'
                            WHEN length(q.pp) >= 3 AND (q.indic OR d.display ~ '[ऀ-ൿ]')
                                 AND (d.phon LIKE q.p || '%' OR d.phon LIKE q.pp || '%') THEN 'phonetic'
                            ELSE 'fuzzy' END AS class,
                       -- A later word of a title (\"gita\" in \"Bhagavad Gita\") counts as a close match.
                       CASE WHEN char_length(q.c) >= 3 AND d.key LIKE '% ' || q.k || '%' THEN 0.9
                            ELSE similarity(d.key, q.k)::float8 END AS sim,
                       (d.language_id IS NOT NULL AND d.language_id = $3) AS lang_hit,
                       NULL::integer AS verse_from, NULL::integer AS verse_to, NULL::uuid AS edition_id
                FROM named d, q
                WHERE d.entity_type = ANY($2) AND q.c <> ''
                  AND (d.compact = q.c OR d.key LIKE q.k || '%' OR d.compact LIKE q.c || '%' OR d.key % q.k
                       OR (char_length(q.c) >= 3 AND d.key LIKE '% ' || q.k || '%')
                       OR (length(q.pp) >= 3 AND (q.indic OR d.display ~ '[ऀ-ൿ]')
                           AND (d.phon LIKE q.p || '%' OR d.phon LIKE q.pp || '%')))
                UNION ALL
                -- The words of published chapters (trigram index on `key`; three or more characters). One
                -- verse per chapter: a line that starts with the words before one that only holds them, then
                -- the reader's language, then the earliest.
                SELECT 'chapter', m.section_id, 'text', m.snippet,
                       CASE m.rank WHEN 2 THEN 'lyric_line' ELSE 'lyric_inside' END, 1.0::float8, m.lang_hit,
                       m.verse_from, m.verse_to, m.edition_id
                FROM (
                  SELECT * FROM (
                    SELECT DISTINCT ON (t.section_id) t.section_id, t.edition_id, v.verse_from, v.verse_to, r.rank,
                           coalesce(e.language_id = $3, false) AS lang_hit,
                           v.written[COALESCE(
                               (SELECT i FROM generate_subscripts(v.lines, 1) i WHERE v.lines[i] LIKE q.k || '%' ORDER BY i LIMIT 1),
                               (SELECT i FROM generate_subscripts(v.lines, 1) i WHERE v.lines[i] LIKE '%' || q.k || '%' ORDER BY i LIMIT 1),
                               1)] AS snippet
                    FROM q
                    JOIN library_verse_search v ON v.key LIKE '%' || q.k || '%'
                    JOIN library_texts t ON t.id = v.text_id
                    JOIN library_editions e ON e.id = t.edition_id
                    JOIN library_works lw ON lw.id = e.work_id AND lw.hidden_at IS NULL
                    CROSS JOIN LATERAL (
                        SELECT CASE WHEN EXISTS (SELECT 1 FROM unnest(v.lines) l WHERE l LIKE q.k || '%') THEN 2 ELSE 3 END AS rank
                    ) r
                    WHERE 'chapter' = ANY($2) AND char_length(q.c) >= 3
                    ORDER BY t.section_id, r.rank, lang_hit DESC, v.verse_from, t.edition_id
                  ) one ORDER BY rank, lang_hit DESC, section_id LIMIT 600
                ) m
              ),
              scored AS (
                SELECT cand.*,
                       (w.j->'class_weights'->>(CASE WHEN cand.class = 'phonetic' THEN 'prefix' ELSE cand.class END))::float8
                         * CASE WHEN cand.class = 'fuzzy' THEN cand.sim WHEN cand.class = 'phonetic' THEN 0.8 ELSE 1 END
                         * (w.j->'origin_multipliers'->>(CASE cand.origin WHEN 'text' THEN 'lyrics' ELSE cand.origin END))::float8
                       + CASE WHEN cand.lang_hit THEN (w.j->>'language_boost')::float8 ELSE 0 END
                       + COALESCE((w.j->'type_bonus'->>cand.entity_type)::float8, 0) AS score
                FROM cand, w
              ),
              best AS (
                SELECT DISTINCT ON (entity_type, entity_id) entity_type, entity_id, origin, class, display,
                       round(score * 1000)::bigint AS score, verse_from, verse_to, edition_id
                FROM scored ORDER BY entity_type, entity_id, score DESC, origin
              ),
              visible AS (
                SELECT b.entity_type, b.entity_id, b.origin, b.class, b.display,
                       b.score - coalesce(LEAST(999, coalesce(up.number, 0) * 128 + x.number), 0) AS score,
                       b.verse_from, b.verse_to, b.edition_id
                FROM best b
                LEFT JOIN library_sections x ON b.entity_type = 'chapter' AND x.id = b.entity_id
                LEFT JOIN library_sections up ON up.id = x.parent_id
                WHERE CASE b.entity_type
                    WHEN 'work' THEN EXISTS (
                        SELECT 1 FROM library_works lw
                        JOIN library_sections s ON s.work_id = lw.id
                        JOIN library_texts t ON t.section_id = s.id AND t.published_revision_id IS NOT NULL
                        WHERE lw.id = b.entity_id AND lw.hidden_at IS NULL)
                    ELSE EXISTS (SELECT 1 FROM library_works lw WHERE lw.id = x.work_id AND lw.hidden_at IS NULL)
                         AND (b.origin = 'text' OR EXISTS (
                            WITH RECURSIVE under AS (
                                SELECT x.id
                                UNION ALL
                                SELECT c.id FROM library_sections c JOIN under u ON c.parent_id = u.id)
                            SELECT 1 FROM under u
                            JOIN library_texts t ON t.section_id = u.id AND t.published_revision_id IS NOT NULL))
                    END
              )
         SELECT * FROM visible
         WHERE ($5::bigint IS NULL OR (score, entity_id) < ($5, $6))
         ORDER BY score DESC, entity_id DESC LIMIT $7",
    )
    .bind(q.q)
    .bind(types)
    .bind(q.language_id)
    .bind(cfg)
    .bind(q.after.map(|a| a.0))
    .bind(q.after.map(|a| a.1))
    .bind(q.limit)
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LibraryFact {
    /// The work's id, or the section's.
    pub id: Uuid,
    pub slug: String,
    /// The work's English name, and its name in the language asked for.
    pub title: String,
    pub local_name: Option<String>,
    pub category: Option<String>,
    /// A work's author; a section's place in it, "Chapter 2: Sankhya Yoga".
    pub detail: Option<String>,
    /// A section's address below the work's.
    pub path: Option<String>,
}

/// Display facts for Library hits: `kind` is `work` or `chapter`.
pub async fn library_facts(
    conn: &mut PgConnection,
    kind: &str,
    ids: &[Uuid],
    language_id: Option<Uuid>,
) -> Res<Vec<LibraryFact>> {
    let sql = match kind {
        "work" => {
            "SELECT w.id, w.slug, w.title,
                    (SELECT n.name FROM library_work_names n WHERE n.work_id = w.id AND n.language_id = $2) AS local_name,
                    w.category, w.author AS detail, NULL::text AS path
             FROM library_works w WHERE w.id = ANY($1) AND w.hidden_at IS NULL"
        }
        "chapter" => {
            "WITH RECURSIVE up AS (
                 SELECT s.id AS leaf, s.work_id, s.parent_id, s.depth, s.number, s.slug, s.title
                 FROM library_sections s WHERE s.id = ANY($1)
                 UNION ALL
                 SELECT up.leaf, p.work_id, p.parent_id, p.depth, p.number, p.slug, p.title
                 FROM up JOIN library_sections p ON p.id = up.parent_id
             )
             SELECT up.leaf AS id, w.slug, w.title,
                    (SELECT n.name FROM library_work_names n WHERE n.work_id = w.id AND n.language_id = $2) AS local_name,
                    w.category,
                    string_agg(concat_ws(': ', w.levels[up.depth] || ' ' || up.number, up.title), ', ' ORDER BY up.depth) AS detail,
                    string_agg(up.slug, '/' ORDER BY up.depth) AS path
             FROM up JOIN library_works w ON w.id = up.work_id AND w.hidden_at IS NULL
             GROUP BY up.leaf, w.id"
        }
        _ => return Ok(Vec::new()),
    };
    sqlx::query_as(sql).bind(ids).bind(language_id).fetch_all(conn).await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Fact {
    pub id: Uuid,
    pub title: String,
    pub sub_kind: Option<String>,
    pub detail: Option<String>,
    pub year: Option<i16>,
}

/// Display facts for hits. An id that no longer exists (merged away, deleted) is simply absent.
pub async fn facts(conn: &mut PgConnection, entity_type: &str, ids: &[Uuid]) -> Res<Vec<Fact>> {
    let sql = match entity_type {
        "song" => "SELECT s.id, s.title, s.category AS sub_kind, (SELECT a.title FROM albums a WHERE a.id = s.album_id) AS detail, s.year FROM songs s WHERE s.id = ANY($1)",
        "artist" => "SELECT id, name AS title, kind AS sub_kind, disambiguation AS detail, NULL::smallint AS year FROM artists WHERE id = ANY($1)",
        "album" => "SELECT id, title, kind AS sub_kind, NULL::text AS detail, release_year AS year FROM albums WHERE id = ANY($1)",
        _ => return Ok(Vec::new()),
    };
    sqlx::query_as(sql).bind(ids).fetch_all(conn).await
}

/// Aggregate counters only: no query text, user or address is stored.
pub async fn record_metric(
    conn: &mut PgConnection,
    endpoint: &str,
    shard: i16,
    empty: bool,
    latency_ms: i64,
    accepted: bool,
) -> Res<()> {
    sqlx::query(
        "INSERT INTO search_metrics (day, endpoint, shard, requests, empty, latency_ms, accepted)
         VALUES (current_date, $1, $2, $3, $4, $5, $6)
         ON CONFLICT (day, endpoint, shard) DO UPDATE SET
             requests = search_metrics.requests + EXCLUDED.requests,
             empty = search_metrics.empty + EXCLUDED.empty,
             latency_ms = search_metrics.latency_ms + EXCLUDED.latency_ms,
             accepted = search_metrics.accepted + EXCLUDED.accepted",
    )
    .bind(endpoint)
    .bind(shard)
    .bind(i64::from(!accepted))
    .bind(i64::from(empty))
    .bind(latency_ms)
    .bind(i64::from(accepted))
    .execute(conn)
    .await
    .map(|_| ())
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MetricsDay {
    pub day: chrono::NaiveDate,
    pub endpoint: String,
    pub requests: i64,
    pub empty: i64,
    pub latency_ms: i64,
    pub accepted: i64,
}

pub async fn metrics(conn: &mut PgConnection, days: i32) -> Res<Vec<MetricsDay>> {
    sqlx::query_as(
        "SELECT day, endpoint, sum(requests)::bigint AS requests, sum(empty)::bigint AS empty,
                sum(latency_ms)::bigint AS latency_ms, sum(accepted)::bigint AS accepted
         FROM search_metrics WHERE day > current_date - $1::int
         GROUP BY day, endpoint ORDER BY day DESC, endpoint",
    )
    .bind(days)
    .fetch_all(conn)
    .await
}

/// Rebuilds one entity's documents from the source tables (idempotent; used by the worker).
pub async fn reindex(conn: &mut PgConnection, entity_type: &str, id: Uuid) -> Res<()> {
    sqlx::query("SELECT search_documents_refresh($1, $2)")
        .bind(entity_type)
        .bind(id)
        .execute(conn)
        .await
        .map(|_| ())
}
