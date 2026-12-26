-- Current session deletion queue.
CREATE TABLE project_agent_session_deletions (
    root_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    execution_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    complete BOOLEAN NOT NULL DEFAULT false,
    retry_after_ms BIGINT NOT NULL DEFAULT 0,
    error TEXT
);
CREATE INDEX project_agent_session_deletions_pending ON project_agent_session_deletions(retry_after_ms) WHERE NOT complete;
