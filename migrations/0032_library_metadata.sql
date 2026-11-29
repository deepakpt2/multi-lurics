-- What a Library work is and who it comes from, its names in other languages, translator credits for its
-- texts, and a cover picture.

ALTER TABLE library_works
    ADD COLUMN author   text NULL CHECK (length(author) BETWEEN 1 AND 200),
    ADD COLUMN category text NULL CHECK (category IN
        ('scripture', 'epic', 'purana', 'hymns', 'poetry', 'commentary', 'other')),
    -- The same list songs use, so a deity's page can name both.
    ADD COLUMN deity_id uuid NULL REFERENCES deities (id);
CREATE INDEX library_works_deity_idx ON library_works (deity_id) WHERE deity_id IS NOT NULL;

CREATE TABLE library_work_tags (
    work_id  uuid    NOT NULL REFERENCES library_works (id) ON DELETE CASCADE,
    tag_id   uuid    NOT NULL REFERENCES tags (id),
    position integer NOT NULL CHECK (position >= 0),
    PRIMARY KEY (work_id, tag_id)
);
CREATE INDEX library_work_tags_tag_idx ON library_work_tags (tag_id, work_id);

-- The work's name as readers of another language know it; shown in place of the English name to them.
CREATE TABLE library_work_names (
    work_id     uuid NOT NULL REFERENCES library_works (id) ON DELETE CASCADE,
    language_id uuid NOT NULL REFERENCES languages (id),
    name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 300),
    PRIMARY KEY (work_id, language_id)
);

ALTER TABLE library_editions
    ADD COLUMN translator text     NULL CHECK (length(translator) BETWEEN 1 AND 200),
    -- When this translation or edition was published.
    ADD COLUMN year       smallint NULL CHECK (year BETWEEN 1000 AND 2100);

ALTER TABLE entity_images DROP CONSTRAINT entity_images_entity_type_check;
ALTER TABLE entity_images ADD CONSTRAINT entity_images_entity_type_check CHECK (entity_type IN
    ('song', 'artist', 'album', 'raga', 'deity', 'library_work'));

CREATE OR REPLACE FUNCTION entity_label(t text, eid uuid) RETURNS text LANGUAGE sql STABLE AS $$
    SELECT CASE t
        WHEN 'song'         THEN (SELECT title FROM songs WHERE id = eid)
        WHEN 'artist'       THEN (SELECT name FROM artists WHERE id = eid)
        WHEN 'album'        THEN (SELECT title FROM albums WHERE id = eid)
        WHEN 'raga'         THEN (SELECT name FROM ragas WHERE id = eid)
        WHEN 'deity'        THEN (SELECT name FROM deities WHERE id = eid)
        WHEN 'tag'          THEN (SELECT name FROM tags WHERE id = eid)
        WHEN 'credit_role'  THEN (SELECT label_en FROM credit_roles WHERE id = eid)
        WHEN 'library_work' THEN (SELECT title FROM library_works WHERE id = eid)
    END
$$;
