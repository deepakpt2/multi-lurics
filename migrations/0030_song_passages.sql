-- Links from songs to passages of the Library: "this song uses Bhagavad Gita 2.47". A link points at a
-- chapter, and optionally at a range of its verses, by section id and verse number, so renaming a work or
-- correcting its text never breaks it. The song keeps its own lyrics: nothing here changes them.

-- Which verse numbers the published text of a chapter has; null while nothing is published.
ALTER TABLE library_texts ADD COLUMN verses int4multirange NULL;

-- Chapters published before this migration.
UPDATE library_texts t
   SET verses = coalesce((
       SELECT range_agg(int4range(m[1]::int, coalesce(m[2], m[1])::int, '[]'))
       FROM library_revisions r,
            regexp_matches(r.body, '^[ \t]*\[\s*(\d+)\s*(?:[-–]\s*(\d+)\s*)?\]', 'gn') AS m
       WHERE r.id = t.published_revision_id), '{}'::int4multirange)
 WHERE t.published_revision_id IS NOT NULL;

CREATE TABLE song_passages (
    song_id    uuid        NOT NULL REFERENCES songs (id) ON DELETE CASCADE,
    -- A chapter. A section that songs link to cannot be removed.
    section_id uuid        NOT NULL REFERENCES library_sections (id),
    -- Both null: the whole chapter.
    verse_from integer     NULL CHECK (verse_from BETWEEN 1 AND 100000),
    verse_to   integer     NULL CHECK (verse_to BETWEEN 1 AND 100000),
    relation   text        NOT NULL CHECK (relation IN ('uses', 'based_on', 'retells')),
    position   integer     NOT NULL CHECK (position >= 0),
    created_by uuid        NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT song_passages_range_check CHECK ((verse_from IS NULL) = (verse_to IS NULL) AND verse_to >= verse_from),
    CONSTRAINT song_passages_key UNIQUE NULLS NOT DISTINCT (song_id, section_id, verse_from, verse_to)
);
CREATE INDEX song_passages_section_idx ON song_passages (section_id);

-- The one place that says whether a link still leads where it did:
--   ok              the chapter is public and has the verses
--   verses_missing  the chapter is public, but a linked verse number is gone: the link leads to the chapter
--   unavailable     the chapter is not public (taken down, or its work hidden): readers do not see the link
CREATE VIEW song_passage_states AS
SELECT p.song_id, p.section_id, p.verse_from, p.verse_to, p.relation, p.position, x.work_id,
       CASE
           WHEN w.hidden_at IS NOT NULL OR t.id IS NULL THEN 'unavailable'
           WHEN p.verse_from IS NOT NULL AND NOT (t.verses @> p.verse_from AND t.verses @> p.verse_to) THEN 'verses_missing'
           ELSE 'ok'
       END AS status
FROM song_passages p
JOIN library_sections x ON x.id = p.section_id
JOIN library_works w ON w.id = x.work_id
LEFT JOIN LATERAL (
    SELECT t.id, t.verses FROM library_texts t
    WHERE t.section_id = p.section_id AND t.published_revision_id IS NOT NULL
    ORDER BY t.created_at, t.id LIMIT 1
) t ON true;
