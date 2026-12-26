-- Current sync relationships.
CREATE TABLE project_sync_sources (
    project_id text COLLATE "C" NOT NULL REFERENCES project_sync(project_id) ON DELETE CASCADE,
    source_key text COLLATE "C" NOT NULL,
    observed_oid text,
    replaced_oid text,
    PRIMARY KEY(project_id,source_key),
    CHECK(observed_oid IS NOT NULL OR replaced_oid IS NOT NULL)
);
CREATE TABLE project_sync_conflicts (
    project_id text COLLATE "C" NOT NULL REFERENCES project_sync(project_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    oid text NOT NULL,
    PRIMARY KEY(project_id,position)
);
CREATE TABLE project_sync_runner_state (
    project_id text COLLATE "C" NOT NULL REFERENCES project_sync(project_id) ON DELETE CASCADE,
    runner_key text COLLATE "C" NOT NULL,
    blocked_reason text,
    repair_request text COLLATE "C",
    PRIMARY KEY(project_id,runner_key),
    CHECK(blocked_reason IS NOT NULL OR repair_request IS NOT NULL)
);
