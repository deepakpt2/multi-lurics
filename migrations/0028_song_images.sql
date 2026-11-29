-- A song may have a picture of its own. Where it has one it is shown; otherwise its album's, then a singer's.
ALTER TABLE entity_images DROP CONSTRAINT entity_images_entity_type_check;
ALTER TABLE entity_images ADD CONSTRAINT entity_images_entity_type_check CHECK (entity_type IN
    ('song', 'artist', 'album', 'raga', 'deity'));
