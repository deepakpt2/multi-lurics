-- A Library work in several texts: the original, translations and transliterations, each an edition of
-- its own with its source and licence. The tables already allow it; this keeps editions apart and has
-- song links look at every published text of a chapter.

CREATE UNIQUE INDEX library_editions_key ON library_editions (work_id, type, language_id, script_id, lower(name));

-- A link is `ok` while any published text of the chapter has its verses.
CREATE OR REPLACE VIEW song_passage_states AS
SELECT p.song_id, p.section_id, p.verse_from, p.verse_to, p.relation, p.position, x.work_id,
       CASE
           WHEN w.hidden_at IS NOT NULL OR NOT t.readable THEN 'unavailable'
           WHEN p.verse_from IS NOT NULL AND NOT t.covers THEN 'verses_missing'
           ELSE 'ok'
       END AS status
FROM song_passages p
JOIN library_sections x ON x.id = p.section_id
JOIN library_works w ON w.id = x.work_id
CROSS JOIN LATERAL (
    SELECT count(*) > 0 AS readable,
           coalesce(bool_or(t.verses @> p.verse_from AND t.verses @> p.verse_to), false) AS covers
    FROM library_texts t
    WHERE t.section_id = p.section_id AND t.published_revision_id IS NOT NULL
) t;
