-- Moderation: content is taken down, never deleted. Every takedown is a row in `content_removals`
-- holding what is needed to put it back.

-- ---- states that mean "taken down" ----
ALTER TABLE contributions DROP CONSTRAINT contributions_status_check;
ALTER TABLE contributions ADD CONSTRAINT contributions_status_check
    CHECK (status IN ('pending', 'approved', 'published', 'rejected', 'removed'));

-- A removed picture keeps its files, so it can come back.
ALTER TABLE entity_images DROP CONSTRAINT entity_images_status_check;
ALTER TABLE entity_images ADD CONSTRAINT entity_images_status_check
    CHECK (status IN ('draft', 'pending', 'approved', 'rejected', 'superseded', 'removed'));

ALTER TABLE songs ADD COLUMN hidden_at timestamptz NULL;
-- A merged duplicate is hidden for good and points at the song that kept its lyrics.
ALTER TABLE songs ADD COLUMN merged_into_id uuid NULL REFERENCES songs (id);
ALTER TABLE songs ADD CONSTRAINT songs_merged_hidden_check CHECK (merged_into_id IS NULL OR hidden_at IS NOT NULL);
ALTER TABLE songs ADD CONSTRAINT songs_merged_other_check CHECK (merged_into_id <> id);
CREATE INDEX songs_merged_into_idx ON songs (merged_into_id) WHERE merged_into_id IS NOT NULL;
ALTER TABLE artists ADD COLUMN hidden_at timestamptz NULL;
ALTER TABLE albums ADD COLUMN hidden_at timestamptz NULL;

-- ---- the record of every takedown ----
CREATE TABLE content_removals (
    id           uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    kind         text        NOT NULL CHECK (kind IN
        ('lyric', 'comment', 'song', 'artist', 'album', 'image', 'translation', 'alias')),
    target_id    uuid        NOT NULL,
    -- Who made the content; removals are listed on that person's account.
    subject_user uuid        NULL REFERENCES users (id),
    removed_by   uuid        NOT NULL REFERENCES users (id),
    reason       text        NOT NULL CHECK (length(reason) BETWEEN 1 AND 1000),
    -- What the content looked like before, as restoring needs it.
    previous     jsonb       NOT NULL DEFAULT '{}',
    -- Removals made together when an account was disabled share a batch.
    batch_id     uuid        NULL,
    -- A lyric removed because its song was hidden comes back with the song.
    parent_id    uuid        NULL REFERENCES content_removals (id),
    removed_at   timestamptz NOT NULL DEFAULT now(),
    restored_at  timestamptz NULL,
    restored_by  uuid        NULL REFERENCES users (id),
    CONSTRAINT content_removals_restored_check CHECK ((restored_at IS NULL) = (restored_by IS NULL))
);
CREATE UNIQUE INDEX content_removals_open_key ON content_removals (kind, target_id) WHERE restored_at IS NULL;
CREATE INDEX content_removals_list_idx ON content_removals (removed_at DESC, id DESC) WHERE parent_id IS NULL;
CREATE INDEX content_removals_subject_idx ON content_removals (subject_user, removed_at DESC, id DESC);
CREATE INDEX content_removals_parent_idx ON content_removals (parent_id) WHERE parent_id IS NOT NULL;

-- ---- what the public can find ----
-- A song is public when it has a published lyric. An artist or album that has songs is public when one of
-- those songs is; one with no songs yet stays listed. Hidden records are never public.
CREATE FUNCTION entity_is_listed(t text, eid uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT CASE t
        WHEN 'song' THEN EXISTS (SELECT 1 FROM songs WHERE id = eid AND hidden_at IS NULL)
            AND EXISTS (SELECT 1 FROM contributions WHERE song_id = eid AND published_revision_id IS NOT NULL)
        WHEN 'artist' THEN EXISTS (SELECT 1 FROM artists WHERE id = eid AND hidden_at IS NULL)
            AND (NOT EXISTS (SELECT 1 FROM song_credits WHERE artist_id = eid)
                 OR EXISTS (SELECT 1 FROM song_credits x JOIN contributions c ON c.song_id = x.song_id
                            WHERE x.artist_id = eid AND c.published_revision_id IS NOT NULL))
        WHEN 'album' THEN EXISTS (SELECT 1 FROM albums WHERE id = eid AND hidden_at IS NULL)
            AND (NOT EXISTS (SELECT 1 FROM songs WHERE album_id = eid)
                 OR EXISTS (SELECT 1 FROM songs s JOIN contributions c ON c.song_id = s.id
                            WHERE s.album_id = eid AND c.published_revision_id IS NOT NULL))
        ELSE true
    END
$$;

-- Same documents as before, built only for what the public can find.
ALTER FUNCTION search_documents_refresh(text, uuid) RENAME TO search_documents_build;
CREATE FUNCTION search_documents_refresh(t text, eid uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF entity_is_listed(t, eid) THEN
        PERFORM search_documents_build(t, eid);
    ELSE
        DELETE FROM search_documents WHERE entity_type = t AND entity_id = eid;
    END IF;
END $$;

-- Hidden artists and albums are not suggested and never matched by a typed name.
ALTER FUNCTION search_keys_refresh(text, uuid) RENAME TO search_keys_build;
CREATE FUNCTION search_keys_refresh(t text, eid uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF (t = 'artist' AND EXISTS (SELECT 1 FROM artists WHERE id = eid AND hidden_at IS NOT NULL))
       OR (t = 'album' AND EXISTS (SELECT 1 FROM albums WHERE id = eid AND hidden_at IS NOT NULL)) THEN
        DELETE FROM search_keys WHERE entity_type = t AND entity_id = eid;
    ELSE
        PERFORM search_keys_build(t, eid);
    END IF;
END $$;

SELECT search_enqueue('song', id) FROM songs;
SELECT search_enqueue('artist', id) FROM artists;
SELECT search_enqueue('album', id) FROM albums;

-- ---- naming content, whatever it is ----
CREATE FUNCTION entity_label(t text, eid uuid) RETURNS text LANGUAGE sql STABLE AS $$
    SELECT CASE t
        WHEN 'song'        THEN (SELECT title FROM songs WHERE id = eid)
        WHEN 'artist'      THEN (SELECT name FROM artists WHERE id = eid)
        WHEN 'album'       THEN (SELECT title FROM albums WHERE id = eid)
        WHEN 'raga'        THEN (SELECT name FROM ragas WHERE id = eid)
        WHEN 'deity'       THEN (SELECT name FROM deities WHERE id = eid)
        WHEN 'tag'         THEN (SELECT name FROM tags WHERE id = eid)
        WHEN 'credit_role' THEN (SELECT label_en FROM credit_roles WHERE id = eid)
    END
$$;

-- Who made a piece of content.
CREATE FUNCTION content_author(k text, t uuid) RETURNS uuid LANGUAGE sql STABLE AS $$
    SELECT CASE k
        WHEN 'lyric'       THEN (SELECT created_by FROM contributions WHERE id = t)
        WHEN 'comment'     THEN (SELECT author_id FROM comments WHERE id = t)
        WHEN 'song'        THEN (SELECT created_by FROM songs WHERE id = t)
        WHEN 'artist'      THEN (SELECT created_by FROM artists WHERE id = t)
        WHEN 'album'       THEN (SELECT created_by FROM albums WHERE id = t)
        WHEN 'image'       THEN (SELECT created_by FROM entity_images WHERE id = t)
        WHEN 'translation' THEN (SELECT created_by FROM entity_localizations WHERE id = t)
        WHEN 'alias'       THEN (SELECT created_by FROM entity_aliases WHERE id = t)
    END
$$;

-- The words that identify it to a moderator.
CREATE FUNCTION content_label(k text, t uuid) RETURNS text LANGUAGE sql STABLE AS $$
    SELECT left(CASE k
        WHEN 'lyric'       THEN (SELECT r.body FROM contributions c
                                 JOIN lyric_revisions r ON r.id = c.current_revision_id WHERE c.id = t)
        WHEN 'comment'     THEN (SELECT body FROM comments WHERE id = t)
        WHEN 'song'        THEN entity_label('song', t)
        WHEN 'artist'      THEN entity_label('artist', t)
        WHEN 'album'       THEN entity_label('album', t)
        WHEN 'image'       THEN (SELECT entity_label(entity_type, entity_id) FROM entity_images WHERE id = t)
        WHEN 'translation' THEN (SELECT name FROM entity_localizations WHERE id = t)
        WHEN 'alias'       THEN (SELECT alias FROM entity_aliases WHERE id = t)
    END, 300)
$$;

-- The song it belongs to, when it belongs to one.
CREATE FUNCTION content_song(k text, t uuid) RETURNS uuid LANGUAGE sql STABLE AS $$
    SELECT CASE k
        WHEN 'lyric'       THEN (SELECT song_id FROM contributions WHERE id = t)
        WHEN 'comment'     THEN (SELECT c.song_id FROM comments m JOIN contributions c ON c.id = m.contribution_id
                                 WHERE m.id = t)
        WHEN 'song'        THEN t
        WHEN 'translation' THEN (SELECT entity_id FROM entity_localizations WHERE id = t AND entity_type = 'song')
        WHEN 'alias'       THEN (SELECT entity_id FROM entity_aliases WHERE id = t AND entity_type = 'song')
    END
$$;

-- What it is attached to: the song of a lyric or comment, the record a name or picture describes.
CREATE FUNCTION content_context(k text, t uuid) RETURNS text LANGUAGE sql STABLE AS $$
    SELECT CASE
        WHEN k IN ('lyric', 'comment') THEN entity_label('song', content_song(k, t))
        WHEN k = 'translation' THEN (SELECT entity_label(entity_type, entity_id) FROM entity_localizations WHERE id = t)
        WHEN k = 'alias' THEN (SELECT entity_label(entity_type, entity_id) FROM entity_aliases WHERE id = t)
        WHEN k = 'image' THEN (SELECT entity_type FROM entity_images WHERE id = t)
    END
$$;
