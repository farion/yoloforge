CREATE TABLE direct_worktree_discards (
    direct_id TEXT PRIMARY KEY REFERENCES directs(id),
    request_id TEXT UNIQUE NOT NULL,
    runner_id TEXT NOT NULL,
    prepare_id TEXT NOT NULL REFERENCES commands(id),
    last_command_id TEXT NOT NULL REFERENCES commands(id),
    remove_worktree BOOLEAN NOT NULL,
    retry_after_ms BIGINT NOT NULL DEFAULT 0,
    completed BOOLEAN NOT NULL DEFAULT false
);
CREATE INDEX direct_worktree_discards_pending ON direct_worktree_discards(runner_id, retry_after_ms, request_id) WHERE NOT completed;

CREATE TABLE archive_subagent_assets (
    root_command_id TEXT NOT NULL REFERENCES commands(id),
    sha256 TEXT NOT NULL,
    bytes BIGINT NOT NULL CHECK(bytes>0),
    received BIGINT NOT NULL CHECK(received BETWEEN 0 AND bytes),
    PRIMARY KEY(root_command_id,sha256)
);
CREATE TABLE archive_subagent_asset_chunks (
    root_command_id TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    chunk_offset BIGINT NOT NULL CHECK(chunk_offset>=0),
    content BYTEA NOT NULL,
    PRIMARY KEY(root_command_id,sha256,chunk_offset),
    FOREIGN KEY(root_command_id,sha256) REFERENCES archive_subagent_assets(root_command_id,sha256)
);
CREATE TABLE archive_subagent_asset_links (
    root_command_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    uri TEXT NOT NULL,
    native_fingerprint TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    PRIMARY KEY(root_command_id,session_id,message_id,native_fingerprint,uri),
    FOREIGN KEY(root_command_id,sha256) REFERENCES archive_subagent_assets(root_command_id,sha256)
);
CREATE TABLE archive_subagent_asset_requirements (
    sequence BIGINT NOT NULL REFERENCES archive_messages(sequence) ON DELETE CASCADE,
    uri TEXT NOT NULL,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    PRIMARY KEY(sequence,uri)
);
ALTER TABLE archive_subagents ADD COLUMN verified_scan BOOLEAN NOT NULL DEFAULT false;
ALTER TABLE archive_messages ADD COLUMN native_fingerprint TEXT;
