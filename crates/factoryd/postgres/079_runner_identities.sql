CREATE TABLE runner_identities (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
    workspace_path TEXT CHECK (octet_length(workspace_path) <= 2048),
    removed BOOLEAN NOT NULL DEFAULT FALSE
);
CREATE UNIQUE INDEX runner_active_name ON runner_identities (lower(name)) WHERE NOT removed;
CREATE INDEX devices_active_runner ON devices (runner_id) WHERE revoked=0 AND runner_id IS NOT NULL;
