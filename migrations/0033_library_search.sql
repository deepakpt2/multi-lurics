-- Search over the Library: what works and chapters are called, who wrote a work, and the words of
-- published chapters. Both tables are derived data kept by triggers, so no write path can forget them.
-- What the public may find (a hidden work, a work with nothing published) is decided when searching.

-- A work's names and author, and the titles of its sections.
CREATE TABLE library_name_search (
    work_id     uuid NOT NULL REFERENCES library_works (id) ON DELETE CASCADE,
    -- Null for the work's own names.
    section_id  uuid NULL REFERENCES library_sections (id) ON DELETE CASCADE,
    -- The language the name is written for, when known.
    language_id uuid NULL,
    origin      text NOT NULL CHECK (origin IN ('name', 'localization', 'metadata')),
    display     text NOT NULL,
    key         text NOT NULL CHECK (key <> ''),
    compact     text NOT NULL CHECK (compact <> ''),
    phon        text NOT NULL DEFAULT ''
);
CREATE INDEX library_name_search_key_trgm ON library_name_search USING gin (key gin_trgm_ops);
CREATE INDEX library_name_search_compact_idx ON library_name_search (compact text_pattern_ops);
CREATE INDEX library_name_search_work_idx ON library_name_search (work_id) WHERE section_id IS NULL;
CREATE INDEX library_name_search_section_idx ON library_name_search (section_id) WHERE section_id IS NOT NULL;

-- One row per verse of each published text, and one for the lines before the first verse (verse 0).
-- `lines` are normalized, `written` the same lines as published, `key` the lines joined, which is what
-- the trigram index serves, so words that run over a line break are still found.
CREATE TABLE library_verse_search (
    text_id    uuid    NOT NULL REFERENCES library_texts (id) ON DELETE CASCADE,
    verse_from integer NOT NULL,
    verse_to   integer NOT NULL,
    lines      text[]  NOT NULL,
    written    text[]  NOT NULL,
    key        text    NOT NULL,
    PRIMARY KEY (text_id, verse_from)
);
CREATE INDEX library_verse_search_key_trgm ON library_verse_search USING gin (key gin_trgm_ops);

CREATE FUNCTION library_name_search_add(wid uuid, sid uuid, lang uuid, o text, v text) RETURNS void
LANGUAGE sql AS $$
    INSERT INTO library_name_search (work_id, section_id, language_id, origin, display, key, compact, phon)
    SELECT wid, sid, lang, o, v, k, replace(k, ' ', ''), coalesce(lyrics_phonetic_key(v), '')
    FROM (SELECT lyrics_search_key(v) AS k) s
    WHERE k <> ''
$$;

CREATE FUNCTION library_work_search_refresh(wid uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM library_name_search WHERE work_id = wid AND section_id IS NULL;
    PERFORM library_name_search_add(w.id, NULL, x.lang, x.origin, x.v)
    FROM library_works w
    CROSS JOIN LATERAL (
        VALUES (NULL::uuid, 'name', w.title),
               (w.language_id, 'name', w.original_title),
               (NULL, 'metadata', w.author)
        UNION ALL
        SELECT n.language_id, 'localization', n.name FROM library_work_names n WHERE n.work_id = w.id
    ) x (lang, origin, v)
    WHERE w.id = wid AND x.v IS NOT NULL;
END $$;

CREATE FUNCTION library_section_search_refresh(sid uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM library_name_search WHERE section_id = sid;
    PERFORM library_name_search_add(s.work_id, s.id, x.lang, 'name', x.v)
    FROM library_sections s
    JOIN library_works w ON w.id = s.work_id
    CROSS JOIN LATERAL (VALUES (NULL::uuid, s.title), (w.language_id, s.original_title)) x (lang, v)
    WHERE s.id = sid AND x.v IS NOT NULL;
END $$;

-- Lines are divided into verses by the same rule the application reads them with: a line starting
-- `[12]` or `[3-4]` opens a verse.
CREATE FUNCTION library_verse_search_refresh(tid uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM library_verse_search WHERE text_id = tid;
    INSERT INTO library_verse_search (text_id, verse_from, verse_to, lines, written, key)
    SELECT tid, v.verse_from, v.verse_to, v.lines, v.written,
           btrim(regexp_replace(array_to_string(v.lines, ' '), '\s+', ' ', 'g'))
    FROM (
        SELECT coalesce(max((g.m)[1]::integer), 0) AS verse_from,
               coalesce(max(coalesce((g.m)[2], (g.m)[1])::integer), 0) AS verse_to,
               array_agg(lyrics_search_key(g.line) ORDER BY g.n) FILTER (WHERE lyrics_search_key(g.line) <> '') AS lines,
               array_agg(btrim(g.line, E' \t\r') ORDER BY g.n) FILTER (WHERE lyrics_search_key(g.line) <> '') AS written
        FROM (
            SELECT x.n, p.m, CASE WHEN p.m IS NULL THEN x.line ELSE (p.m)[3] END AS line,
                   count(p.m) OVER (ORDER BY x.n) AS block
            FROM library_texts t
            JOIN library_revisions r ON r.id = t.published_revision_id
            CROSS JOIN LATERAL unnest(string_to_array(r.body, E'\n')) WITH ORDINALITY AS x (line, n)
            CROSS JOIN LATERAL (
                SELECT regexp_match(x.line, '^\s*\[\s*([0-9]{1,6})\s*(?:[-–]\s*([0-9]{1,6})\s*)?\]\s*(.*)$') AS m
            ) p
            WHERE t.id = tid
        ) g
        GROUP BY g.block
    ) v
    WHERE v.lines IS NOT NULL
    ON CONFLICT DO NOTHING;
END $$;

CREATE FUNCTION library_work_search_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM library_work_search_refresh(NEW.id);
    RETURN NULL;
END $$;
CREATE TRIGGER library_works_search AFTER INSERT OR UPDATE OF title, original_title, author, language_id ON library_works
    FOR EACH ROW EXECUTE FUNCTION library_work_search_trigger();

CREATE FUNCTION library_work_name_search_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM library_work_search_refresh(CASE WHEN TG_OP = 'DELETE' THEN OLD.work_id ELSE NEW.work_id END);
    RETURN NULL;
END $$;
CREATE TRIGGER library_work_names_search AFTER INSERT OR UPDATE OR DELETE ON library_work_names
    FOR EACH ROW EXECUTE FUNCTION library_work_name_search_trigger();

CREATE FUNCTION library_section_search_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM library_section_search_refresh(NEW.id);
    RETURN NULL;
END $$;
CREATE TRIGGER library_sections_search AFTER INSERT OR UPDATE OF title, original_title ON library_sections
    FOR EACH ROW EXECUTE FUNCTION library_section_search_trigger();

CREATE FUNCTION library_text_search_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' OR NEW.published_revision_id IS DISTINCT FROM OLD.published_revision_id THEN
        PERFORM library_verse_search_refresh(NEW.id);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER library_texts_search AFTER INSERT OR UPDATE OF published_revision_id ON library_texts
    FOR EACH ROW EXECUTE FUNCTION library_text_search_trigger();

-- What is there already.
SELECT library_work_search_refresh(id) FROM library_works;
SELECT library_section_search_refresh(id) FROM library_sections;
SELECT library_verse_search_refresh(id) FROM library_texts WHERE published_revision_id IS NOT NULL;
