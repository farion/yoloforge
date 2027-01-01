CREATE TABLE project_validation_runs (
    id TEXT PRIMARY KEY,
    sequence BIGSERIAL NOT NULL UNIQUE,
    integration BIGINT NOT NULL REFERENCES project_integrations(sequence),
    commit_oid TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('queued','running','succeeded','failed','script_error','interrupted')),
    runner_id TEXT REFERENCES runner_identities(id),
    registration TEXT,
    lease_until BIGINT NOT NULL DEFAULT 0,
    started_ms BIGINT NOT NULL,
    finished_ms BIGINT,
    exit_code INTEGER,
    log_utf8 BYTEA NOT NULL DEFAULT ''::bytea,
    engineer_command TEXT REFERENCES commands(id),
    repair_command TEXT REFERENCES commands(id),
    queued_ms bigint,
    script_started_ms bigint,
    start_protocol boolean NOT NULL DEFAULT false,
    lease_token text,
    repair_applied boolean NOT NULL DEFAULT false,
    CHECK (state<>'running' OR registration IS NOT NULL)
);
CREATE UNIQUE INDEX project_validation_candidate ON project_validation_runs(integration,commit_oid)
    WHERE state IN ('queued','running','succeeded');
CREATE INDEX project_validation_queue ON project_validation_runs(state,lease_until,integration);
CREATE TABLE project_engineer_publications (
    command_id TEXT PRIMARY KEY REFERENCES commands(id),
    commit_oid TEXT NOT NULL
);
CREATE TABLE project_engineer_requests (
    project_id TEXT PRIMARY KEY REFERENCES projects(id),
    reason_utf8 BYTEA,
    validation_run TEXT REFERENCES project_validation_runs(id),
    release_id TEXT REFERENCES project_releases(id),
    requested_ms BIGINT NOT NULL,
    command_id TEXT REFERENCES commands(id),
    CHECK (num_nonnulls(reason_utf8,validation_run,release_id)=1)
);
CREATE TABLE project_engineer_release_requests (
    command_id TEXT PRIMARY KEY REFERENCES commands(id),
    configuration_blocked BOOLEAN NOT NULL DEFAULT false
);
