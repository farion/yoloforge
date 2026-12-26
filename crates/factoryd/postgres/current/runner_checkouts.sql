-- Current durable runner checkout synchronization.
CREATE TABLE project_runner_checkouts (
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id),
    runner_id text COLLATE "C" NOT NULL,
    name text NOT NULL,
    path text NOT NULL CHECK(octet_length(path)<=4096),
    commit_oid text CHECK(commit_oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    phase text NOT NULL CHECK(phase IN ('waiting','syncing','current','local_changes','unavailable')),
    seen_ms bigint NOT NULL CHECK(seen_ms>=0),
    auto_submit_at_ms bigint,
    error text,
    PRIMARY KEY(project_id,runner_id)
);
CREATE TABLE runner_checkout_requests (
    request_id text PRIMARY KEY,
    sequence bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    project_id text COLLATE "C" NOT NULL,
    runner_id text COLLATE "C" NOT NULL,
    completed boolean NOT NULL DEFAULT false,
    FOREIGN KEY(project_id,runner_id) REFERENCES project_runner_checkouts(project_id,runner_id)
);
CREATE INDEX runner_checkout_requests_pending ON runner_checkout_requests(runner_id,project_id,sequence)
    WHERE NOT completed;
