-- Only the project timeline is cleared. Intent logs and Git receipts are retained.
CREATE TABLE project_integrator_timeline_cleanup (
    project_id TEXT PRIMARY KEY REFERENCES projects(id),
    through_ms BIGINT NOT NULL CHECK (through_ms >= 0),
    through_integration BIGINT NOT NULL CHECK (through_integration >= 0),
    through_git BIGINT NOT NULL CHECK (through_git >= 0)
);
