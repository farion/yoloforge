CREATE TABLE IF NOT EXISTS model_oauth_completions (
    access_id TEXT NOT NULL,
    attempt_id TEXT NOT NULL,
    created_ms INTEGER NOT NULL,
    result TEXT,
    PRIMARY KEY (access_id, attempt_id)
);
PRAGMA user_version=56;
