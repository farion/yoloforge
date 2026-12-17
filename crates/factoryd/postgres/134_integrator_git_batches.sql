-- A capture is one repository operation, not one task per Git subprocess.
-- Old calls without a recorded capture identity remain independent.
ALTER TABLE project_merger_git_operations ADD COLUMN batch_sequence BIGINT;
ALTER TABLE project_merger_git_operations ADD CONSTRAINT merger_git_project_sequence UNIQUE(project_id,sequence);
ALTER TABLE project_merger_git_operations ADD CONSTRAINT merger_git_batch_owner
    FOREIGN KEY(project_id,batch_sequence) REFERENCES project_merger_git_operations(project_id,sequence);
ALTER TABLE project_merger_git_operations ADD CONSTRAINT merger_git_batch_root
    CHECK(batch_sequence IS NULL OR (integration_sequence IS NULL AND batch_sequence<=sequence));
CREATE INDEX merger_git_batches ON project_merger_git_operations(project_id,batch_sequence)
    WHERE batch_sequence IS NOT NULL;
