-- Instance-local live state, shared across every pooled connection. The owning
-- pool creates a unique schema and drops it when the last lease is released.
CREATE VIEW active_projects AS
SELECT id,rowid,revision,key,name,repository,base_branch,created_ms,deleted,
    paused,max_sessions,mapping_kind,mapping_runner
FROM projects WHERE NOT deleted;

-- A checkout can still be referenced by historical requests and repair
-- commands. Removal ends its participation, not the command history.
-- Legacy sources without an identity and merely offline runners stay active.
CREATE VIEW active_runner_checkouts AS
SELECT t.* FROM project_runner_checkouts t
WHERE NOT EXISTS (SELECT 1 FROM runner_identities i WHERE i.id=t.runner_id AND i.removed);

CREATE VIEW active_sync_sources AS
SELECT s.* FROM project_sync_sources s
WHERE NOT EXISTS (SELECT 1 FROM runner_identities i
    WHERE i.id=split_part(s.source_key,'/',1) AND i.removed);

CREATE VIEW active_sync_runner_state AS
SELECT s.* FROM project_sync_runner_state s
WHERE NOT EXISTS (SELECT 1 FROM runner_identities i WHERE i.id=s.runner_key AND i.removed);

CREATE UNLOGGED TABLE live_automatic_runners(
    runner_id TEXT COLLATE "C" PRIMARY KEY, seen_ms BIGINT NOT NULL,
    local_source BIGINT NOT NULL, checkpoint BIGINT NOT NULL, server_runner BIGINT NOT NULL,
    logical_cpus BIGINT NOT NULL DEFAULT 0, memory_bytes BIGINT NOT NULL DEFAULT 0,
    host_cpu_percent DOUBLE PRECISION, cpu_captured_ms BIGINT
);
CREATE UNLOGGED TABLE automatic_runner_contacts(
    runner_id TEXT COLLATE "C" PRIMARY KEY, seen_ms BIGINT NOT NULL,
    presence_generation BIGINT NOT NULL DEFAULT 0, presence_online BOOLEAN
);
CREATE UNLOGGED TABLE native_runner_boots(
    runner_id TEXT COLLATE "C" PRIMARY KEY, machine TEXT COLLATE "C" NOT NULL, boot TEXT COLLATE "C" NOT NULL
);
CREATE UNLOGGED TABLE project_sync_ready(
    project_id TEXT COLLATE "C", runner_id TEXT COLLATE "C", oid TEXT COLLATE "C",
    seen_ms BIGINT, PRIMARY KEY(project_id,runner_id)
);
CREATE TRIGGER background_sync_readiness_removed AFTER DELETE ON project_sync_ready
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE UNLOGGED TABLE direct_decision_cache(
    command_id text COLLATE "C" PRIMARY KEY
);
CREATE UNLOGGED TABLE direct_decision_bootstrap(
    singleton boolean PRIMARY KEY CHECK(singleton), ready boolean NOT NULL
);
INSERT INTO direct_decision_bootstrap VALUES(true,false);
