-- Current runner journal root relations. Domain DDL is composed in schema.rs.
CREATE TABLE identity (
    id INTEGER PRIMARY KEY CHECK(id=1),
    server TEXT NOT NULL,
    runner TEXT NOT NULL
);
CREATE TABLE commands (
    id TEXT PRIMARY KEY NOT NULL,
    stream_id TEXT NOT NULL,
    runner_id TEXT NOT NULL,
    ownership_epoch INTEGER NOT NULL,
    kind TEXT NOT NULL,
    state TEXT NOT NULL,
    reported INTEGER NOT NULL CHECK(reported IN (0,1)),
    inputs_purged INTEGER NOT NULL CHECK(inputs_purged IN (0,1)),
    recovery_required INTEGER NOT NULL CHECK(recovery_required IN (0,1)),
    target_git_started INTEGER NOT NULL CHECK(target_git_started IN (0,1)),
    target_git_started_known INTEGER NOT NULL CHECK(target_git_started_known IN (0,1)),
    ack_request TEXT,
    result_request TEXT,
    runtime_published INTEGER NOT NULL DEFAULT 0 CHECK(runtime_published IN (0,1)),
    draft_reset_verified TEXT,
    publication_unix_ms TEXT,
    publication_outcome TEXT CHECK(publication_outcome IN ('local','managed','blocked','not_published')),
    repository_path TEXT REFERENCES repositories(path)
);
CREATE INDEX commands_reporting ON commands(reported,inputs_purged,id);
CREATE INDEX commands_stream_git ON commands(stream_id,ownership_epoch,kind,id);
CREATE TABLE workspaces (
    stream_id TEXT PRIMARY KEY NOT NULL,
    repository TEXT NOT NULL,
    common_dir TEXT NOT NULL,
    path TEXT NOT NULL,
    commit_oid TEXT NOT NULL,
    ready INTEGER NOT NULL CHECK(ready IN (0,1)),
    spec_id TEXT NOT NULL REFERENCES workspace_specs(spec_id)
);
CREATE TABLE target_git_executions (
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
CREATE TABLE publications (
    command_id TEXT PRIMARY KEY NOT NULL,
    stream TEXT NOT NULL,
    epoch TEXT NOT NULL,
    target TEXT NOT NULL,
    repository TEXT NOT NULL,
    branch TEXT NOT NULL,
    parent TEXT NOT NULL,
    commit_oid TEXT NOT NULL,
    published INTEGER NOT NULL CHECK(published IN (0,1)),
    snapshot TEXT,
    merger_target TEXT,
    recovery_failed_at TEXT,
    recovery_reported INTEGER NOT NULL CHECK(recovery_reported IN (0,1)),
    preview_original_index TEXT,
    preview_original_work TEXT,
    preview_staged TEXT,
    preview_unstaged TEXT
);
CREATE INDEX publications_stream_epoch ON publications(stream,epoch,published);
CREATE TABLE input_purge_receipts (
    request_id TEXT PRIMARY KEY NOT NULL,
    ticket_id TEXT NOT NULL,
    runner_id TEXT NOT NULL,
    complete INTEGER NOT NULL CHECK(complete IN (0,1))
);
CREATE TABLE input_purge_receipt_commands (
    request_id TEXT NOT NULL REFERENCES input_purge_receipts(request_id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    command_id TEXT NOT NULL,
    root_id TEXT NOT NULL,
    ownership_epoch TEXT NOT NULL,
    may_have_session INTEGER NOT NULL CHECK(may_have_session IN (0,1)),
    PRIMARY KEY(request_id,position)
);
CREATE TABLE input_purge_receipt_verified (
    request_id TEXT NOT NULL REFERENCES input_purge_receipts(request_id) ON DELETE CASCADE,
    root_id TEXT NOT NULL,
    PRIMARY KEY(request_id,root_id)
);
CREATE TABLE failed_inbox_cancellations(
    command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE);
CREATE TABLE session_interrupt_attempts(
    request_id TEXT PRIMARY KEY,
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    turn_busy REAL);
CREATE TABLE cancelled_initial_prompts(
    command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE);
