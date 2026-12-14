-- Both Checkpoint commands and Direct RunAgent commands own snapshot bundles.
-- A Direct snapshot intentionally has no row in the checkpoints subtype.
ALTER TABLE checkpoint_bundles DROP CONSTRAINT checkpoint_bundles_command_id_fkey;
ALTER TABLE checkpoint_bundles ADD CONSTRAINT checkpoint_bundles_command_id_fkey
    FOREIGN KEY (command_id) REFERENCES commands(id) ON DELETE NO ACTION
    DEFERRABLE INITIALLY IMMEDIATE;
