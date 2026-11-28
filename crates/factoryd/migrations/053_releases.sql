CREATE TABLE IF NOT EXISTS project_releases (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id),
    registration TEXT NOT NULL,
    active INTEGER NOT NULL,
    cancelled INTEGER NOT NULL DEFAULT 0,
    lease_until INTEGER NOT NULL,
    log TEXT NOT NULL DEFAULT '',
    data TEXT NOT NULL CHECK(json_valid(data))
);
CREATE UNIQUE INDEX IF NOT EXISTS project_release_lock ON project_releases(project_id) WHERE active=1;
CREATE INDEX IF NOT EXISTS project_release_history ON project_releases(project_id);
CREATE TABLE IF NOT EXISTS release_agents (
    project_id TEXT PRIMARY KEY REFERENCES projects(id),
    direct_id TEXT NOT NULL UNIQUE REFERENCES directs(id)
);
PRAGMA user_version=53;
