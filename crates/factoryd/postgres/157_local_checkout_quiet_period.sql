ALTER TABLE project_local_targets ADD COLUMN auto_submit_at_ms bigint
    CHECK (auto_submit_at_ms IS NULL OR (auto_submit_at_ms >= 0 AND phase = 'local_changes'));
