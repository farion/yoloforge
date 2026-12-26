CREATE TABLE project_local_targets (
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id),
    desktop_id text COLLATE "C" NOT NULL,
    name text NOT NULL CHECK(octet_length(name)<=240),
    path text NOT NULL CHECK(octet_length(path)<=4096),
    commit_oid text CHECK(commit_oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    phase text NOT NULL CHECK(phase IN ('waiting','syncing','current','local_changes','unavailable')),
    seen_ms bigint NOT NULL CHECK(seen_ms>=0),
    auto_submit_at_ms bigint CHECK(auto_submit_at_ms IS NULL OR (auto_submit_at_ms>=0 AND phase='local_changes')),
    PRIMARY KEY(project_id,desktop_id)
);
CREATE INDEX project_integrations_unfinished ON project_integrations(project_id,sequence)
    WHERE status<>'integrated';
CREATE TABLE project_mergers (
    project_id text COLLATE "C" PRIMARY KEY REFERENCES projects(id),
    stream_id text NOT NULL REFERENCES streams(id),
    prepare_id text NOT NULL REFERENCES commands(id),
    command_id text REFERENCES commands(id)
);
CREATE TABLE factory_merger_workers (
    runner_id text COLLATE "C" PRIMARY KEY
);
CREATE TABLE project_merger_prompts (
    sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id),
    request_id text COLLATE "C" NOT NULL UNIQUE,
    prompt_utf8 bytea NOT NULL,
    command_id text REFERENCES commands(id),
    retry_after_ms bigint NOT NULL DEFAULT 0,
    blocker text CHECK(blocker IN ('worker_missing','model_missing','workspace_failed','busy','factory_state','direct_prompts_disabled')),
    native_queued boolean NOT NULL DEFAULT false,
    delivery_attempted boolean NOT NULL DEFAULT false,
    delivery_retry boolean NOT NULL DEFAULT false
);
CREATE INDEX project_merger_prompts_pending ON project_merger_prompts(project_id,sequence)
    WHERE command_id IS NULL;
