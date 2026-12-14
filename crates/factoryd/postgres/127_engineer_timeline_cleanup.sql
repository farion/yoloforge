CREATE TABLE project_engineer_timeline_cleanup (
    project_id TEXT PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    through_ms BIGINT NOT NULL CHECK (through_ms >= 0)
);
