ALTER TABLE workspaces ADD COLUMN harness_instructions_present INTEGER NOT NULL DEFAULT 0 CHECK(harness_instructions_present IN (0,1));
ALTER TABLE workspaces ADD COLUMN harness_mcp_present INTEGER NOT NULL DEFAULT 0 CHECK(harness_mcp_present IN (0,1));
ALTER TABLE workspaces ADD COLUMN harness_servers_present INTEGER NOT NULL DEFAULT 0 CHECK(harness_servers_present IN (0,1));
ALTER TABLE target_git_executions ADD COLUMN harness_instructions_present INTEGER NOT NULL DEFAULT 0 CHECK(harness_instructions_present IN (0,1));
ALTER TABLE target_git_executions ADD COLUMN harness_mcp_present INTEGER NOT NULL DEFAULT 0 CHECK(harness_mcp_present IN (0,1));
ALTER TABLE target_git_executions ADD COLUMN harness_servers_present INTEGER NOT NULL DEFAULT 0 CHECK(harness_servers_present IN (0,1));
CREATE TABLE workspace_harness_instructions (
    stream_id TEXT NOT NULL REFERENCES workspaces(stream_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    path TEXT NOT NULL,
    PRIMARY KEY(stream_id,position)
);
CREATE TABLE git_harness_instructions (
    execution_id TEXT NOT NULL REFERENCES target_git_executions(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    path TEXT NOT NULL,
    PRIMARY KEY(execution_id,position)
);
