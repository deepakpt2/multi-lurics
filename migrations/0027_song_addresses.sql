-- Every song has an address made from its English name, from the moment it is saved. An address no longer
-- means the song is public: that is still `seo_is_public`.

-- The address to link a song by: the current English one, else any current one. A song saved before this
-- migration has none until the worker next indexes it, and is addressed by its id until then.
CREATE FUNCTION song_address(sid uuid) RETURNS text LANGUAGE sql STABLE AS $$
    SELECT coalesce(
        (SELECT s.slug FROM localized_slugs s JOIN languages l ON l.id = s.language_id
         WHERE s.entity_type = 'song' AND s.entity_id = sid AND s.is_current
         ORDER BY l.iso639_1 IS DISTINCT FROM 'en', l.iso639_3 LIMIT 1),
        sid::text)
$$;
