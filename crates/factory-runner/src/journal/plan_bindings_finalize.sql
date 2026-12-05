-- Execute after all operation rows and their immutable spec versions have
-- been copied successfully, inside the same migration transaction.
DROP TABLE workspace_harness_instructions;
DROP TABLE git_harness_instructions;
DROP TABLE workspaces;
ALTER TABLE workspaces_v19 RENAME TO workspaces;
DROP TABLE target_git_executions;
ALTER TABLE target_git_executions_v19 RENAME TO target_git_executions;
