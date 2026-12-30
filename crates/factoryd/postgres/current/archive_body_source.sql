-- A turn keeps its own cursor and capture time, but may point directly at
-- an immutable native body from the same chat. No chains of references.
ALTER TABLE archive_messages ADD COLUMN body_sequence bigint
    REFERENCES archive_native(sequence) DEFERRABLE INITIALLY DEFERRED
    CHECK (body_sequence IS NULL OR (body_sequence < sequence AND child_session_id IS NULL));
CREATE INDEX archive_body_dependents ON archive_messages(body_sequence) WHERE body_sequence IS NOT NULL;
