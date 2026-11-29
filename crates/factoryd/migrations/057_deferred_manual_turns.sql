CREATE TABLE IF NOT EXISTS deferred_manual_turns (
    root_id TEXT PRIMARY KEY REFERENCES manual_sessions(root_id),
    data TEXT NOT NULL
);
PRAGMA user_version=57;
