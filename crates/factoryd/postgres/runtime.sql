-- Instance-local live state, shared across every pooled connection. The owning
-- pool creates a unique schema and drops it when the last lease is released.
CREATE VIEW active_projects AS
SELECT * FROM projects WHERE COALESCE((data::jsonb->>'deleted')::boolean,false)=false;

CREATE UNLOGGED TABLE live_mcp_runners(
    runner_id TEXT COLLATE "C" PRIMARY KEY, seen_ms BIGINT NOT NULL, remote BIGINT NOT NULL
);
CREATE UNLOGGED TABLE live_automatic_runners(
    runner_id TEXT COLLATE "C" PRIMARY KEY, seen_ms BIGINT NOT NULL,
    local_source BIGINT NOT NULL, checkpoint BIGINT NOT NULL, server_runner BIGINT NOT NULL
);
CREATE UNLOGGED TABLE automatic_runner_contacts(
    runner_id TEXT COLLATE "C" PRIMARY KEY, seen_ms BIGINT NOT NULL
);
CREATE UNLOGGED TABLE native_runner_boots(
    runner_id TEXT COLLATE "C" PRIMARY KEY, data TEXT COLLATE "C" NOT NULL
);
CREATE UNLOGGED TABLE project_sync_ready(
    project_id TEXT COLLATE "C", runner_id TEXT COLLATE "C", oid TEXT COLLATE "C",
    seen_ms BIGINT, PRIMARY KEY(project_id,runner_id)
);
