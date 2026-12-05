ALTER TABLE command_workspaces
    ADD COLUMN IF NOT EXISTS harness_instructions_present boolean NOT NULL DEFAULT false CHECK(NOT harness_instructions_present OR COALESCE(setup_harness_enabled,false)),
    ADD COLUMN IF NOT EXISTS harness_mcp_present boolean NOT NULL DEFAULT false CHECK(NOT harness_mcp_present OR COALESCE(setup_harness_enabled,false)),
    ADD COLUMN IF NOT EXISTS harness_servers_present boolean NOT NULL DEFAULT false CHECK(NOT harness_servers_present OR harness_mcp_present);
CREATE TABLE IF NOT EXISTS command_harness_instructions (
    command_id text COLLATE "C" NOT NULL REFERENCES command_workspaces(command_id) ON DELETE CASCADE,
    position integer NOT NULL CHECK(position>=0),
    path_utf8 bytea NOT NULL,
    PRIMARY KEY(command_id,position)
);
