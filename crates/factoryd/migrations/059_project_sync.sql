CREATE TABLE IF NOT EXISTS project_sync (
    project_id TEXT PRIMARY KEY,
    data TEXT NOT NULL
);
PRAGMA user_version=59;
