-- Journal 19 immutable WorkspaceSpec bindings, before data conversion.
CREATE TABLE workspaces_v19 (
    stream_id TEXT PRIMARY KEY NOT NULL,
    repository TEXT NOT NULL,
    common_dir TEXT NOT NULL,
    path TEXT NOT NULL,
    commit_oid TEXT NOT NULL,
    ready INTEGER NOT NULL CHECK(ready IN (0,1)),
    spec_id TEXT NOT NULL REFERENCES workspace_specs(spec_id)
);
CREATE TABLE target_git_executions_v19 (
    id TEXT PRIMARY KEY NOT NULL,
    path TEXT NOT NULL,
    before_oid TEXT NOT NULL,
    commit_oid TEXT,
    tag TEXT,
    push_remote TEXT,
    push_ref TEXT,
    push_url TEXT,
    expected TEXT,
    pub_state TEXT NOT NULL CHECK(pub_state IN ('unknown','fresh','retryable','blocked')),
    pub_baseline TEXT,
    spec_id TEXT NOT NULL REFERENCES workspace_specs(spec_id)
);
