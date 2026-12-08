-- Preserve the timeline position when a queued validation is claimed.
ALTER TABLE project_validation_runs ADD COLUMN queued_ms BIGINT;

CREATE TABLE project_handoffs (
    sequence BIGSERIAL PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id),
    at_ms BIGINT NOT NULL,
    reason TEXT NOT NULL CHECK (reason IN ('release_failed','engineer_release','script_changes','script_conflict','validation_retry','product_repair')),
    release_id TEXT REFERENCES project_releases(id),
    integration BIGINT REFERENCES project_integrations(sequence),
    CHECK ((reason IN ('release_failed','engineer_release')) = (release_id IS NOT NULL)),
    CHECK (release_id IS NULL OR integration IS NULL)
);
CREATE INDEX project_handoff_history ON project_handoffs(project_id, sequence DESC);
