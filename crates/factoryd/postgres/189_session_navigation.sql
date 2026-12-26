ALTER TABLE archive_subagents ADD COLUMN IF NOT EXISTS native_status TEXT;
ALTER TABLE archive_subagents ADD COLUMN IF NOT EXISTS started_ms BIGINT;
ALTER TABLE archive_subagents ADD COLUMN IF NOT EXISTS ended_ms BIGINT;
ALTER TABLE archive_subagents ADD COLUMN IF NOT EXISTS observed_ms BIGINT NOT NULL DEFAULT 0;
CREATE TABLE IF NOT EXISTS native_shells (
    root_command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    command TEXT NOT NULL,
    directory TEXT NOT NULL,
    status TEXT NOT NULL,
    output BYTEA NOT NULL,
    output_cursor BIGINT NOT NULL,
    output_size BIGINT NOT NULL,
    started_ms BIGINT NOT NULL,
    ended_ms BIGINT,
    observed_ms BIGINT NOT NULL,
    revision BIGINT NOT NULL DEFAULT 1 CHECK(revision>0),
    PRIMARY KEY (root_command_id,id)
);
CREATE INDEX IF NOT EXISTS native_shells_running ON native_shells(root_command_id,status,id);
