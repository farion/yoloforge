-- The configured destination is business state, not a copy/cache projection.
ALTER TABLE project_integrations ADD COLUMN main_target_revision bigint NOT NULL DEFAULT 0;
CREATE INDEX project_integrations_main_admission
    ON project_integrations(project_id,main_target_revision,sequence) WHERE status='integrated';
ALTER TABLE project_integrations ADD CONSTRAINT project_integrations_project_sequence UNIQUE(sequence,project_id);
CREATE INDEX tickets_legacy_factory_completion ON tickets(created_ms,id)
    WHERE status='done' AND routing_note='Ergebnis im Factory-Stand bestätigt.';
CREATE TABLE project_main_targets (
    project_id text COLLATE "C" PRIMARY KEY REFERENCES projects(id),
    runner_id text COLLATE "C" NOT NULL REFERENCES runner_identities(id),
    path text NOT NULL CHECK(path<>''),
    branch text NOT NULL CHECK(branch<>''),
    revision bigint NOT NULL CHECK(revision>0)
);
-- Preserve the sole existing, explicitly registered personal checkout as the
-- destination. Multiple destinations remain unconfigured, never guessed.
INSERT INTO project_main_targets(project_id,runner_id,path,branch,revision)
SELECT m.project_id,m.runner_id,m.path,p.base_branch,1 FROM project_mirrors m
JOIN projects p ON p.id=m.project_id
JOIN runner_identities r ON r.id=m.runner_id AND NOT r.removed
WHERE NOT p.deleted AND m.path<>'' AND EXISTS(SELECT 1 FROM devices d
    WHERE d.runner_id=r.id AND d.role='runner' AND d.revoked=0) AND
    NOT EXISTS(SELECT 1 FROM project_mirrors other
        WHERE other.project_id=m.project_id AND other.runner_id<>m.runner_id);
CREATE TABLE integration_main_deliveries (
    sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    request_id text COLLATE "C" NOT NULL UNIQUE,
    integration_sequence bigint NOT NULL REFERENCES project_integrations(sequence),
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id),
    runner_id text COLLATE "C" NOT NULL REFERENCES runner_identities(id),
    target_revision bigint NOT NULL CHECK(target_revision>0),
    path text NOT NULL,
    branch text NOT NULL,
    required_oid text NOT NULL CHECK(required_oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    state text NOT NULL CHECK(state IN ('pending','blocked','confirmed')),
    retry_after_ms bigint NOT NULL DEFAULT 0,
    lease_until_ms bigint NOT NULL DEFAULT 0,
    lease_token text,
    blocker text,
    main_oid text CHECK(main_oid IS NULL OR main_oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    factory_oid text CHECK(factory_oid IS NULL OR factory_oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    observed_ms bigint,
    UNIQUE(integration_sequence,target_revision),
    FOREIGN KEY(integration_sequence,project_id) REFERENCES project_integrations(sequence,project_id),
    CHECK(state<>'confirmed' OR (main_oid IS NOT NULL AND main_oid=factory_oid AND observed_ms IS NOT NULL
        AND blocker IS NULL AND lease_token IS NOT NULL))
);
CREATE INDEX integration_main_deliveries_runner
    ON integration_main_deliveries(runner_id,retry_after_ms,sequence) WHERE state<>'confirmed';
CREATE INDEX integration_main_deliveries_project
    ON integration_main_deliveries(project_id,target_revision,integration_sequence);
CREATE INDEX integration_main_deliveries_lease
    ON integration_main_deliveries(runner_id,lease_until_ms) WHERE lease_until_ms>0;
CREATE INDEX integration_main_deliveries_project_lease
    ON integration_main_deliveries(project_id,lease_until_ms) WHERE lease_until_ms>0;
