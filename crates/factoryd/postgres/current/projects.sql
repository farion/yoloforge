-- Current project child relations, consolidated from the relational source.
CREATE INDEX projects_selection ON projects(deleted,rowid,id);
CREATE INDEX projects_logo_digest ON projects(logo_digest) WHERE logo_digest IS NOT NULL;
CREATE TABLE project_runner_bindings (
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    runner_id text COLLATE "C" NOT NULL,
    repository_path text NOT NULL,
    service_registration text NOT NULL,
    PRIMARY KEY(project_id,runner_id)
);
CREATE INDEX project_runner_bindings_runner ON project_runner_bindings(runner_id,project_id);
CREATE TABLE project_mirrors (
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    runner_id text COLLATE "C" NOT NULL,
    path text NOT NULL,
    PRIMARY KEY(project_id,runner_id)
);
CREATE TABLE project_setups (
    project_id text COLLATE "C" PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    runner_id text COLLATE "C" NOT NULL,
    repository_source text NOT NULL,
    repository_path text NOT NULL,
    service_registration text NOT NULL,
    harness_enabled boolean NOT NULL,
    harness_instructions_present boolean NOT NULL DEFAULT false CHECK(NOT harness_instructions_present OR harness_enabled),
    harness_mcp_present boolean NOT NULL DEFAULT false CHECK(NOT harness_mcp_present OR harness_enabled),
    harness_servers_present boolean NOT NULL DEFAULT false CHECK(NOT harness_servers_present OR harness_mcp_present)
);
CREATE INDEX project_setups_runner ON project_setups(runner_id,project_id);
CREATE TABLE project_harness_instructions(
    project_id text COLLATE "C" NOT NULL REFERENCES project_setups(project_id) ON DELETE CASCADE,
    position integer NOT NULL CHECK(position>=0), path_utf8 bytea NOT NULL,
    PRIMARY KEY(project_id,position)
);
