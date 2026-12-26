CREATE TABLE project_integrations (
    sequence BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id TEXT NOT NULL REFERENCES projects(id),
    source TEXT NOT NULL,
    command_id TEXT REFERENCES commands(id),
    oid TEXT NOT NULL CHECK (oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    status TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued','conflict','proposed','integrated')),
    base_oid TEXT,
    resolution_oid TEXT,
    result_oid TEXT,
    merger_prepare TEXT REFERENCES commands(id),
    merger_command TEXT REFERENCES commands(id),
    retry_after_ms BIGINT NOT NULL DEFAULT 0 CHECK (retry_after_ms >= 0),
    processing_token text,
    processing_until_ms bigint NOT NULL DEFAULT 0,
    processing_failed boolean NOT NULL DEFAULT false,
    main_target_revision bigint NOT NULL DEFAULT 0,
    CONSTRAINT project_integrations_project_sequence UNIQUE(sequence,project_id),
    CONSTRAINT project_integrations_candidate_check CHECK(
        (status<>'proposed' OR resolution_oid IS NOT NULL) AND (status<>'integrated' OR resolution_oid IS NULL)),
    CHECK ((status = 'integrated') = (result_oid IS NOT NULL)),
    UNIQUE (project_id, source, oid)
);
CREATE INDEX project_integrations_history ON project_integrations(project_id, sequence DESC);
CREATE INDEX project_integrations_queued ON project_integrations(sequence) WHERE status = 'queued';
CREATE INDEX project_integrations_project_queued ON project_integrations(project_id,sequence) WHERE status = 'queued';
CREATE UNIQUE INDEX project_integrations_command ON project_integrations(command_id) WHERE command_id IS NOT NULL;
CREATE INDEX project_integrations_personal_conflicts ON project_integrations(sequence)
    WHERE command_id IS NULL AND status = 'conflict';
CREATE INDEX project_integrations_bundle ON project_integrations(project_id,oid);
CREATE INDEX project_integrations_base ON project_integrations(project_id,base_oid) WHERE base_oid IS NOT NULL;
