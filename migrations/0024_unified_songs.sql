-- One song, one record. Compositions, recordings and album tracks become `songs`: type, language, both
-- names, album, devotional details and video sit on the row, and singers, music directors and lyricists
-- are credits of the song. Lyrics hang off the song. Nothing is copied from the old tables, so this refuses
-- to run where they hold data.
DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM compositions) OR EXISTS (SELECT 1 FROM recordings) THEN
        RAISE EXCEPTION 'migration 0024 replaces compositions and recordings with songs without copying them; start from an empty database';
    END IF;
END $$;

-- ---- the song ----
CREATE TABLE songs (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    -- The name in English, in Latin letters: it makes the page address.
    title               text        NOT NULL CHECK (length(title) BETWEEN 1 AND 300),
    -- The name as written in the song's own language; required unless that language is English.
    original_title      text        NULL CHECK (length(original_title) BETWEEN 1 AND 300),
    category            text        NOT NULL CHECK (category IN ('film', 'non_film', 'devotional')),
    -- The language the song is sung in.
    language_id         uuid        NOT NULL REFERENCES languages (id),
    -- The language of `title`, used by the shared localization machinery; not the song's language.
    default_language_id uuid        NULL REFERENCES languages (id),
    album_id            uuid        NULL REFERENCES albums (id),
    year                smallint    NULL CHECK (year BETWEEN 1000 AND 2100),
    raga_id             uuid        NULL REFERENCES ragas (id),
    religion            text        NULL CHECK (religion IN ('hindu', 'sikh', 'buddhist', 'jain', 'christian', 'muslim', 'other')),
    deity_id            uuid        NULL REFERENCES deities (id),
    devotional_form     text        NULL CHECK (devotional_form IN (
        'bhajan', 'kirtan', 'stotra', 'stuti', 'aarti', 'mantra', 'shloka', 'chalisa', 'ashtakam',
        'sahasranamam', 'suprabhatam', 'keerthanam', 'namavali', 'abhang', 'shabad', 'qawwali', 'naat',
        'hamd', 'marsiya', 'hymn', 'psalm', 'carol', 'gospel', 'sutta', 'other')),
    source_work         text        NULL CHECK (length(source_work) BETWEEN 1 AND 200),
    occasions           text[]      NOT NULL DEFAULT '{}' CHECK (cardinality(occasions) <= 10),
    youtube_id          text        NULL CHECK (youtube_id ~ '^[A-Za-z0-9_-]{11}$'),
    version             integer     NOT NULL DEFAULT 1 CHECK (version > 0),
    created_by          uuid        NOT NULL REFERENCES users (id),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT songs_devotional_check CHECK (category = 'devotional'
        OR (religion IS NULL AND deity_id IS NULL AND devotional_form IS NULL AND source_work IS NULL AND occasions = '{}')),
    CONSTRAINT songs_religion_required_check CHECK (category <> 'devotional' OR religion IS NOT NULL)
);
CREATE INDEX songs_list_idx ON songs (created_at DESC, id DESC);
CREATE INDEX songs_title_prefix_idx ON songs (lower(title) text_pattern_ops);
CREATE INDEX songs_title_idx ON songs (lower(title));
CREATE INDEX songs_category_idx ON songs (category, created_at DESC, id DESC);
CREATE INDEX songs_language_idx ON songs (language_id);
CREATE INDEX songs_album_idx ON songs (album_id) WHERE album_id IS NOT NULL;
CREATE INDEX songs_raga_idx ON songs (raga_id) WHERE raga_id IS NOT NULL;
CREATE INDEX songs_deity_idx ON songs (deity_id) WHERE deity_id IS NOT NULL;
CREATE INDEX songs_religion_idx ON songs (religion) WHERE religion IS NOT NULL;
CREATE INDEX songs_form_idx ON songs (devotional_form) WHERE devotional_form IS NOT NULL;

CREATE TABLE song_tags (
    song_id  uuid    NOT NULL REFERENCES songs (id),
    tag_id   uuid    NOT NULL REFERENCES tags (id),
    position integer NOT NULL CHECK (position >= 0),
    PRIMARY KEY (song_id, tag_id)
);
CREATE INDEX song_tags_tag_idx ON song_tags (tag_id, song_id);

-- ---- drop the old model ----
DROP VIEW published_lyrics;
DROP TRIGGER contributions_search_docs ON contributions;
ALTER TABLE contributions DROP COLUMN recording_id;
ALTER TABLE contributions ADD COLUMN song_id uuid NOT NULL REFERENCES songs (id);
CREATE UNIQUE INDEX contributions_primary_key ON contributions (song_id, type, language_id, script_id) WHERE is_primary;
CREATE INDEX contributions_slot_idx ON contributions (song_id, type, language_id, script_id);
CREATE INDEX contributions_song_idx ON contributions (song_id, created_at DESC, id DESC)
    WHERE published_revision_id IS NOT NULL;
CREATE INDEX contributions_published_language_idx ON contributions (song_id, language_id)
    WHERE published_revision_id IS NOT NULL;

DELETE FROM lyric_search;
ALTER TABLE lyric_search DROP COLUMN composition_id;
ALTER TABLE lyric_search ADD COLUMN song_id uuid NOT NULL REFERENCES songs (id) ON DELETE CASCADE;
CREATE INDEX lyric_search_song_idx ON lyric_search (song_id);

DROP TABLE editors_picks;
CREATE TABLE editors_picks (
    song_id   uuid PRIMARY KEY REFERENCES songs (id) ON DELETE CASCADE,
    picked_by uuid NOT NULL REFERENCES users (id),
    picked_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX editors_picks_recent_idx ON editors_picks (picked_at DESC, song_id);

DROP TABLE recording_relationships, album_tracks, credits, composition_tags, recordings, compositions;
DROP TABLE labels, publishers, genres;
DROP FUNCTION search_enqueue_recording(uuid);
DROP FUNCTION search_documents_track_trigger();

ALTER TABLE artists DROP COLUMN isni;
ALTER TABLE albums DROP COLUMN barcode;

-- ---- credits: who sang it, who composed it, who wrote it ----
DELETE FROM credit_roles WHERE code NOT IN ('composer', 'lyricist', 'performer');
UPDATE credit_roles SET code = 'singer', label_en = 'Singer' WHERE code = 'performer';
UPDATE credit_roles SET label_en = 'Music director' WHERE code = 'composer';

CREATE TABLE song_credits (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    song_id    uuid        NOT NULL REFERENCES songs (id),
    artist_id  uuid        NOT NULL REFERENCES artists (id),
    role       text        NOT NULL REFERENCES credit_roles (code) CHECK (role IN ('singer', 'composer', 'lyricist')),
    position   integer     NOT NULL CHECK (position >= 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT song_credits_key UNIQUE (song_id, artist_id, role)
);
CREATE INDEX song_credits_artist_idx ON song_credits (artist_id, role);

-- ---- the types that can be named, searched, merged and addressed ----
DELETE FROM search_keys WHERE entity_type IN ('label', 'publisher', 'genre');
ALTER TABLE search_keys DROP CONSTRAINT search_keys_entity_type_check;
ALTER TABLE search_keys ADD CONSTRAINT search_keys_entity_type_check CHECK (entity_type IN
    ('artist', 'album', 'raga', 'deity', 'tag', 'language', 'script'));
ALTER TABLE entity_localizations DROP CONSTRAINT entity_localizations_entity_type_check;
ALTER TABLE entity_localizations ADD CONSTRAINT entity_localizations_entity_type_check CHECK (entity_type IN
    ('song', 'artist', 'album', 'raga', 'deity', 'tag', 'credit_role'));
ALTER TABLE entity_aliases DROP CONSTRAINT entity_aliases_entity_type_check;
ALTER TABLE entity_aliases ADD CONSTRAINT entity_aliases_entity_type_check CHECK (entity_type IN
    ('song', 'artist', 'album', 'raga', 'deity', 'tag', 'credit_role'));
ALTER TABLE entity_images DROP CONSTRAINT entity_images_entity_type_check;
ALTER TABLE entity_images ADD CONSTRAINT entity_images_entity_type_check CHECK (entity_type IN
    ('artist', 'album', 'raga', 'deity'));
ALTER TABLE entity_proposals DROP CONSTRAINT entity_proposals_entity_type_check;
ALTER TABLE entity_proposals ADD CONSTRAINT entity_proposals_entity_type_check CHECK (entity_type IN
    ('artist', 'album', 'raga', 'deity', 'tag'));
ALTER TABLE entity_merges DROP CONSTRAINT entity_merges_entity_type_check;
ALTER TABLE entity_merges ADD CONSTRAINT entity_merges_entity_type_check CHECK (entity_type IN
    ('artist', 'album', 'raga', 'deity', 'tag'));
DELETE FROM search_documents WHERE entity_type IN ('composition', 'recording');
ALTER TABLE search_documents DROP CONSTRAINT search_documents_entity_type_check;
ALTER TABLE search_documents ADD CONSTRAINT search_documents_entity_type_check CHECK (entity_type IN
    ('song', 'artist', 'album', 'raga', 'deity', 'tag'));
ALTER TABLE localized_slugs DROP CONSTRAINT localized_slugs_entity_type_check;
ALTER TABLE localized_slugs ADD CONSTRAINT localized_slugs_entity_type_check CHECK (entity_type IN ('song', 'artist'));
DELETE FROM outbox WHERE processed_at IS NULL AND aggregate_type IN ('composition', 'recording');

UPDATE settings SET value = jsonb_set(value, '{type_bonus}', '{"song": 4, "album": 2, "artist": 1}')
WHERE key = 'search_ranking';

-- ---- functions that read the model ----
CREATE OR REPLACE FUNCTION localization_entity_exists(t text, eid uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
    SELECT CASE t
        WHEN 'song'        THEN EXISTS (SELECT 1 FROM songs WHERE id = eid)
        WHEN 'artist'      THEN EXISTS (SELECT 1 FROM artists WHERE id = eid)
        WHEN 'album'       THEN EXISTS (SELECT 1 FROM albums WHERE id = eid)
        WHEN 'raga'        THEN EXISTS (SELECT 1 FROM ragas WHERE id = eid)
        WHEN 'deity'       THEN EXISTS (SELECT 1 FROM deities WHERE id = eid)
        WHEN 'tag'         THEN EXISTS (SELECT 1 FROM tags WHERE id = eid)
        WHEN 'credit_role' THEN EXISTS (SELECT 1 FROM credit_roles WHERE id = eid)
        ELSE false END
$$;

CREATE OR REPLACE FUNCTION search_keys_refresh(t text, eid uuid) RETURNS void LANGUAGE plpgsql AS $$
DECLARE canonical text[];
BEGIN
    canonical := CASE t
        WHEN 'artist'    THEN ARRAY(SELECT name FROM artists WHERE id = eid)
        WHEN 'album'     THEN ARRAY(SELECT title FROM albums WHERE id = eid)
        WHEN 'raga'      THEN ARRAY(SELECT name FROM ragas WHERE id = eid)
        WHEN 'deity'     THEN ARRAY(SELECT name FROM deities WHERE id = eid)
        WHEN 'tag'       THEN ARRAY(SELECT name FROM tags WHERE id = eid)
        WHEN 'language'  THEN ARRAY(SELECT x FROM languages l, unnest(ARRAY[l.name_en, l.endonym, l.iso639_3, l.iso639_1]) x WHERE l.id = eid)
        WHEN 'script'    THEN ARRAY(SELECT x FROM scripts s, unnest(ARRAY[s.name_en, s.iso15924]) x WHERE s.id = eid)
    END;
    DELETE FROM search_keys WHERE entity_type = t AND entity_id = eid;
    INSERT INTO search_keys (entity_type, entity_id, origin, key, compact, phon)
    SELECT t, eid, o, k, replace(k, ' ', ''), lyrics_phonetic_key(disp)
    FROM (
        SELECT 1 AS prio, 'name' AS o, lyrics_search_key(v) AS k, v AS disp FROM unnest(canonical) v WHERE v IS NOT NULL
        UNION ALL
        SELECT 2, 'localization', lyrics_search_key(name), name FROM entity_localizations
            WHERE entity_type = t AND entity_id = eid AND verification_state = 'verified'
        UNION ALL
        SELECT 3, 'alias', lyrics_search_key(alias), alias FROM entity_aliases
            WHERE entity_type = t AND entity_id = eid AND verification_state = 'verified'
    ) s
    WHERE k <> ''
    ORDER BY prio
    ON CONFLICT DO NOTHING;
END $$;

CREATE OR REPLACE FUNCTION search_keys_child_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'DELETE' AND NEW.entity_type IN ('artist', 'album', 'raga', 'deity', 'tag') THEN
        PERFORM search_keys_refresh(NEW.entity_type, NEW.entity_id);
    END IF;
    IF TG_OP <> 'INSERT' AND OLD.entity_type IN ('artist', 'album', 'raga', 'deity', 'tag')
       AND (TG_OP = 'DELETE' OR (OLD.entity_type, OLD.entity_id) IS DISTINCT FROM (NEW.entity_type, NEW.entity_id)) THEN
        PERFORM search_keys_refresh(OLD.entity_type, OLD.entity_id);
    END IF;
    RETURN NULL;
END $$;

CREATE OR REPLACE FUNCTION search_documents_refresh(t text, eid uuid) RETURNS void LANGUAGE plpgsql AS $$
DECLARE canonical text; pop integer; writer boolean;
BEGIN
    DELETE FROM search_documents WHERE entity_type = t AND entity_id = eid;
    canonical := CASE t
        WHEN 'artist' THEN (SELECT name  FROM artists WHERE id = eid)
        WHEN 'album'  THEN (SELECT title FROM albums  WHERE id = eid)
        WHEN 'song'   THEN (SELECT title FROM songs   WHERE id = eid)
        WHEN 'raga'   THEN (SELECT name  FROM ragas   WHERE id = eid)
        WHEN 'deity'  THEN (SELECT name  FROM deities WHERE id = eid)
        WHEN 'tag'    THEN (SELECT name  FROM tags    WHERE id = eid)
    END;
    IF canonical IS NULL THEN RETURN; END IF;   -- deleted (for example merged away)

    pop := CASE t
        WHEN 'song' THEN (SELECT count(*) FROM contributions WHERE song_id = eid AND published_revision_id IS NOT NULL)
        WHEN 'album' THEN (SELECT count(*) FROM contributions c JOIN songs s ON s.id = c.song_id
                           WHERE s.album_id = eid AND c.published_revision_id IS NOT NULL)
        WHEN 'artist' THEN (SELECT count(*) FROM contributions c
                            WHERE c.published_revision_id IS NOT NULL AND EXISTS (
                                SELECT 1 FROM song_credits x WHERE x.artist_id = eid AND x.song_id = c.song_id))
        WHEN 'raga' THEN (SELECT count(*) FROM songs s WHERE s.raga_id = eid)
        WHEN 'deity' THEN (SELECT count(*) FROM songs s WHERE s.deity_id = eid)
        WHEN 'tag' THEN (SELECT count(*) FROM song_tags s WHERE s.tag_id = eid)
    END;
    writer := t = 'artist' AND EXISTS (SELECT 1 FROM song_credits WHERE artist_id = eid AND role IN ('composer', 'lyricist'));

    INSERT INTO search_documents (entity_type, entity_id, key, compact, display, origin, language_id, script_id,
                                  source_id, popularity, contributor, phon)
    SELECT t, eid, k.key, replace(k.key, ' ', ''), s.disp, s.o, s.lang, s.scr, s.src, pop, writer, lyrics_phonetic_key(s.disp)
    FROM (
        SELECT 1 AS prio, 'name' AS o, canonical AS disp, NULL::uuid AS lang, NULL::uuid AS scr, NULL::uuid AS src
        UNION ALL
        -- A song is found by its name in its own language too. That is one of its own names, not a
        -- localization somebody proposed, so it has no review state to check.
        SELECT 2, 'name', original_title, language_id, NULL::uuid, NULL::uuid
        FROM songs WHERE t = 'song' AND id = eid AND original_title IS NOT NULL
        UNION ALL
        SELECT 3, CASE WHEN provenance = 'transliteration' THEN 'transliteration' ELSE 'localization' END,
               name, language_id, script_id, id
        FROM entity_localizations
        WHERE entity_type = t AND entity_id = eid AND verification_state = 'verified'
        UNION ALL
        SELECT 4, 'alias', alias, language_id, script_id, id
        FROM entity_aliases
        WHERE entity_type = t AND entity_id = eid AND verification_state = 'verified'
        UNION ALL
        -- Raga, deity and tags make a song findable ("Hanuman", "Mohanam", "bhajan").
        SELECT 5, 'metadata', v, NULL::uuid, NULL::uuid, NULL::uuid
        FROM songs c, LATERAL unnest(ARRAY[
            (SELECT name FROM ragas WHERE id = c.raga_id), (SELECT name FROM deities WHERE id = c.deity_id)]
            || ARRAY(SELECT g.name FROM song_tags st JOIN tags g ON g.id = st.tag_id WHERE st.song_id = c.id)) AS v
        WHERE t = 'song' AND c.id = eid AND v IS NOT NULL
    ) s
    CROSS JOIN LATERAL (SELECT lyrics_search_key(s.disp) AS key) k
    WHERE k.key <> ''
    ORDER BY s.prio
    ON CONFLICT DO NOTHING;
END $$;

CREATE OR REPLACE FUNCTION search_documents_child_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'DELETE' AND NEW.entity_type IN ('song', 'artist', 'album', 'raga', 'deity', 'tag') THEN
        PERFORM search_enqueue(NEW.entity_type, NEW.entity_id);
    END IF;
    IF TG_OP <> 'INSERT' AND OLD.entity_type IN ('song', 'artist', 'album', 'raga', 'deity', 'tag') THEN
        PERFORM search_enqueue(OLD.entity_type, OLD.entity_id);
    END IF;
    RETURN NULL;
END $$;

-- Everything whose search entry depends on a song's published lyrics.
CREATE FUNCTION search_enqueue_song(sid uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    PERFORM search_enqueue('song', sid);
    PERFORM search_enqueue('artist', artist_id) FROM song_credits WHERE song_id = sid;
    PERFORM search_enqueue('album', album_id) FROM songs WHERE id = sid AND album_id IS NOT NULL;
END $$;

CREATE OR REPLACE FUNCTION search_documents_contribution_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' OR NEW.published_revision_id IS DISTINCT FROM OLD.published_revision_id THEN
        PERFORM search_enqueue_song(NEW.song_id);
    END IF;
    RETURN NULL;
END $$;

CREATE FUNCTION search_documents_song_album_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'DELETE' AND NEW.album_id IS NOT NULL THEN PERFORM search_enqueue('album', NEW.album_id); END IF;
    IF TG_OP <> 'INSERT' AND OLD.album_id IS NOT NULL THEN PERFORM search_enqueue('album', OLD.album_id); END IF;
    RETURN NULL;
END $$;

CREATE OR REPLACE FUNCTION search_documents_song_tag_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP <> 'DELETE' THEN PERFORM search_enqueue('song', NEW.song_id); END IF;
    IF TG_OP <> 'INSERT' THEN PERFORM search_enqueue('song', OLD.song_id); END IF;
    RETURN NULL;
END $$;

CREATE OR REPLACE FUNCTION search_documents_term_rename_trigger() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM search_enqueue('song', c.id) FROM songs c
        WHERE (TG_ARGV[0] = 'raga' AND c.raga_id = NEW.id) OR (TG_ARGV[0] = 'deity' AND c.deity_id = NEW.id)
        OR (TG_ARGV[0] = 'tag' AND EXISTS (SELECT 1 FROM song_tags t WHERE t.song_id = c.id AND t.tag_id = NEW.id));
    RETURN NULL;
END $$;

CREATE OR REPLACE FUNCTION lyric_search_refresh(cid uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM lyric_search WHERE contribution_id = cid;
    INSERT INTO lyric_search (contribution_id, song_id, language_id, lines, key)
    SELECT c.id, c.song_id, c.language_id, l.lines, btrim(regexp_replace(array_to_string(l.lines, ' '), '\s+', ' ', 'g'))
    FROM contributions c
    JOIN lyric_revisions v ON v.id = c.published_revision_id
    CROSS JOIN LATERAL (
        SELECT array_agg(lyrics_search_key(x.line) ORDER BY x.n) AS lines
        FROM unnest(string_to_array(v.body, E'\n')) WITH ORDINALITY AS x(line, n)
    ) l
    WHERE c.id = cid AND l.lines IS NOT NULL;
END $$;

-- A page exists only for published content: a song with a published lyric, or an artist credited on one.
CREATE OR REPLACE FUNCTION seo_is_public(t text, eid uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT CASE t
        WHEN 'song' THEN EXISTS (
            SELECT 1 FROM contributions WHERE song_id = eid AND published_revision_id IS NOT NULL)
        WHEN 'artist' THEN EXISTS (
            SELECT 1 FROM contributions c JOIN song_credits x ON x.song_id = c.song_id
            WHERE x.artist_id = eid AND c.published_revision_id IS NOT NULL)
        ELSE false
    END
$$;

CREATE VIEW published_lyrics AS
SELECT c.id AS contribution_id, c.song_id, c.type, c.language_id, c.script_id, c.is_primary,
       r.id AS revision_id, r.body, r.created_at AS revised_at
FROM contributions c
JOIN lyric_revisions r ON r.id = c.published_revision_id;

-- ---- triggers ----
CREATE TRIGGER contributions_search_docs AFTER INSERT OR UPDATE OF published_revision_id ON contributions
    FOR EACH ROW EXECUTE FUNCTION search_documents_contribution_trigger();
CREATE TRIGGER songs_search_docs
    AFTER INSERT OR DELETE OR UPDATE OF title, original_title, language_id, raga_id, deity_id, default_language_id ON songs
    FOR EACH ROW EXECUTE FUNCTION search_documents_entity_trigger('song');
CREATE TRIGGER songs_album_search_docs AFTER INSERT OR DELETE OR UPDATE OF album_id ON songs
    FOR EACH ROW EXECUTE FUNCTION search_documents_song_album_trigger();
CREATE TRIGGER song_credits_search_docs AFTER INSERT OR DELETE OR UPDATE ON song_credits
    FOR EACH ROW EXECUTE FUNCTION search_documents_credit_trigger();
CREATE TRIGGER song_tags_search_docs AFTER INSERT OR DELETE OR UPDATE ON song_tags
    FOR EACH ROW EXECUTE FUNCTION search_documents_song_tag_trigger();
