-- Tile previews read only the latest three stored Git calls of their own job,
-- independently of the size of the project's journal.
CREATE INDEX project_merger_git_integration_preview
    ON project_merger_git_operations(project_id,integration_sequence,sequence DESC)
    WHERE integration_step IS NULL;
