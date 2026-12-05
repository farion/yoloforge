ALTER TABLE project_setups
    ADD COLUMN IF NOT EXISTS harness_instructions_present boolean NOT NULL DEFAULT false CHECK(NOT harness_instructions_present OR harness_enabled),
    ADD COLUMN IF NOT EXISTS harness_mcp_present boolean NOT NULL DEFAULT false CHECK(NOT harness_mcp_present OR harness_enabled),
    ADD COLUMN IF NOT EXISTS harness_servers_present boolean NOT NULL DEFAULT false CHECK(NOT harness_servers_present OR harness_mcp_present);
CREATE TABLE IF NOT EXISTS project_harness_instructions (
    project_id text COLLATE "C" NOT NULL REFERENCES project_setups(project_id) ON DELETE CASCADE,
    position integer NOT NULL CHECK(position>=0),
    path_utf8 bytea NOT NULL,
    PRIMARY KEY(project_id,position)
);
