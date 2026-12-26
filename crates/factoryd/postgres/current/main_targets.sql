-- Current registered destinations and immutable delivery receipts.
CREATE INDEX project_integrations_main_admission
    ON project_integrations(project_id,main_target_revision,sequence) WHERE status='integrated';
CREATE TABLE project_main_targets (
    project_id text COLLATE "C" PRIMARY KEY REFERENCES projects(id),
    runner_id text COLLATE "C" NOT NULL REFERENCES runner_identities(id),
    path text NOT NULL CHECK(path<>''),
    branch text NOT NULL CHECK(branch<>''),
    revision bigint NOT NULL CHECK(revision>0)
);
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
