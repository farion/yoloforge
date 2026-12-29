ALTER TABLE directs ADD COLUMN deferred_release_command_id text COLLATE "C"
    REFERENCES commands(id) ON DELETE SET NULL DEFERRABLE INITIALLY IMMEDIATE;
CREATE INDEX directs_deferred_release_command ON directs(deferred_release_command_id)
    WHERE deferred_release_command_id IS NOT NULL;
