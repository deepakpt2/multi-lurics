-- The Library: long works (scriptures, epics) read a chapter at a time. A work holds a tree of sections,
-- one level per entry of `levels`; the deepest level holds the text and each of its sections is one page.
-- A text belongs to an edition, which says what language it is in and where it came from. Revisions are
-- never changed: a decision publishes or refuses each one, so the same review flow serves moderators now
-- and every member once the `library_policy` setting lets them submit.

CREATE TABLE library_works (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    -- Made from the English title when the work is created, and never changed: it is the page address.
    slug           text        NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 80),
    title          text        NOT NULL CHECK (length(title) BETWEEN 1 AND 300),
    original_title text        NULL CHECK (length(original_title) BETWEEN 1 AND 300),
    description    text        NULL CHECK (length(description) BETWEEN 1 AND 2000),
    religion       text        NULL CHECK (religion IN ('hindu', 'sikh', 'buddhist', 'jain', 'christian', 'muslim', 'other')),
    -- The language the work was composed in.
    language_id    uuid        NOT NULL REFERENCES languages (id),
    -- What each level is called, outermost first: {Chapter}, {Kanda,Sarga}, {Testament,Book,Chapter}.
    levels         text[]      NOT NULL CHECK (cardinality(levels) BETWEEN 1 AND 4),
    -- Hidden works are shown to moderators only (a mistake, or a rights complaint).
    hidden_at      timestamptz NULL,
    version        integer     NOT NULL DEFAULT 1 CHECK (version > 0),
    created_by     uuid        NOT NULL REFERENCES users (id),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE library_sections (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    work_id        uuid        NOT NULL REFERENCES library_works (id) ON DELETE CASCADE,
    parent_id      uuid        NULL REFERENCES library_sections (id),
    -- 1 for the outermost level; equal to the number of levels for a chapter.
    depth          smallint    NOT NULL CHECK (depth BETWEEN 1 AND 4),
    -- Reading order among its siblings.
    number         integer     NOT NULL CHECK (number BETWEEN 0 AND 100000),
    -- Its step in the page address; fixed once created.
    slug           text        NOT NULL CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 80),
    title          text        NULL CHECK (length(title) BETWEEN 1 AND 300),
    original_title text        NULL CHECK (length(original_title) BETWEEN 1 AND 300),
    created_by     uuid        NOT NULL REFERENCES users (id),
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT library_sections_parent_check CHECK ((parent_id IS NULL) = (depth = 1)),
    CONSTRAINT library_sections_slug_key UNIQUE NULLS NOT DISTINCT (work_id, parent_id, slug),
    CONSTRAINT library_sections_number_key UNIQUE NULLS NOT DISTINCT (work_id, parent_id, number)
);
CREATE INDEX library_sections_parent_idx ON library_sections (parent_id) WHERE parent_id IS NOT NULL;

CREATE TABLE library_editions (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    work_id    uuid        NOT NULL REFERENCES library_works (id) ON DELETE CASCADE,
    type       text        NOT NULL CHECK (type IN ('original', 'translation', 'transliteration')),
    language_id uuid       NOT NULL REFERENCES languages (id),
    script_id  uuid        NOT NULL REFERENCES scripts (id),
    name       text        NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    -- Where the text was taken from and on what terms; both are shown with it.
    source     text        NOT NULL CHECK (length(source) BETWEEN 1 AND 500),
    licence    text        NOT NULL CHECK (length(licence) BETWEEN 1 AND 200),
    created_by uuid        NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX library_editions_work_idx ON library_editions (work_id);

CREATE TABLE library_texts (
    id                    uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    section_id            uuid        NOT NULL REFERENCES library_sections (id),
    edition_id            uuid        NOT NULL REFERENCES library_editions (id),
    -- What the public reads; null until something is published, or after a moderator takes it down.
    published_revision_id uuid        NULL,
    published_at          timestamptz NULL,
    created_at            timestamptz NOT NULL DEFAULT now(),
    UNIQUE (section_id, edition_id)
);

CREATE TABLE library_revisions (
    id               uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    text_id          uuid        NOT NULL REFERENCES library_texts (id),
    -- The published revision this one was written against; publishing refuses it once that has moved on.
    base_revision_id uuid        NULL REFERENCES library_revisions (id),
    body             text        NOT NULL CHECK (length(body) BETWEEN 1 AND 100000),
    note             text        NULL CHECK (length(note) BETWEEN 1 AND 500),
    created_by       uuid        NOT NULL REFERENCES users (id),
    created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX library_revisions_text_idx ON library_revisions (text_id, created_at DESC, id DESC);
CREATE INDEX library_revisions_creator_idx ON library_revisions (created_by, created_at DESC);
ALTER TABLE library_texts
    ADD CONSTRAINT library_texts_published_fk FOREIGN KEY (published_revision_id) REFERENCES library_revisions (id);

-- A revision with no decision is waiting for review. `superseded`: its author sent a newer one first.
CREATE TABLE library_decisions (
    revision_id uuid        PRIMARY KEY REFERENCES library_revisions (id),
    decision    text        NOT NULL CHECK (decision IN ('published', 'rejected', 'superseded')),
    note        text        NULL CHECK (length(note) BETWEEN 1 AND 1000),
    decided_by  uuid        NOT NULL REFERENCES users (id),
    decided_at  timestamptz NOT NULL DEFAULT now()
);

-- History is append-only, for every role including the table owner.
CREATE TRIGGER library_revisions_no_update_delete BEFORE UPDATE OR DELETE ON library_revisions
    FOR EACH ROW EXECUTE FUNCTION lyrics_append_only();
CREATE TRIGGER library_revisions_no_truncate BEFORE TRUNCATE ON library_revisions
    FOR EACH STATEMENT EXECUTE FUNCTION lyrics_append_only();
CREATE TRIGGER library_decisions_no_update_delete BEFORE UPDATE OR DELETE ON library_decisions
    FOR EACH ROW EXECUTE FUNCTION lyrics_append_only();
CREATE TRIGGER library_decisions_no_truncate BEFORE TRUNCATE ON library_decisions
    FOR EACH STATEMENT EXECUTE FUNCTION lyrics_append_only();

-- Who may send chapter text (`moderators` or `members`), and whose text skips review. Creating works,
-- sections and editions, importing and reviewing stay with moderators whatever this says.
INSERT INTO settings (key, value) VALUES
    ('library_policy', '{"submit": "moderators", "auto_publish_roles": ["moderator", "admin"]}');
