-- The Rust migrator decodes legacy JSON once, verifies known fields and checks
-- typed round trips before dropping data. Keep rowid, PKs and all existing FKs.
ALTER TABLE projects
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT projects_data_check,
    ADD COLUMN revision bigint CHECK(revision>0),
    ADD COLUMN key text,
    ADD COLUMN name text,
    ADD COLUMN repository text,
    ADD COLUMN base_branch text,
    ADD COLUMN created_ms bigint CHECK(created_ms>=0),
    ADD COLUMN deleted boolean,
    ADD COLUMN paused boolean,
    ADD COLUMN max_sessions smallint CHECK(max_sessions BETWEEN 1 AND 255),
    ADD COLUMN mapping_kind text CHECK(mapping_kind IN ('automatic','runner')),
    ADD COLUMN mapping_runner text COLLATE "C",
    ADD COLUMN logo_digest text COLLATE "C" REFERENCES input_blobs(digest),
    ADD COLUMN profile_toolchain text,
    ADD COLUMN profile_start_command text,
    ADD COLUMN profile_test_command text,
    ADD COLUMN profile_provider_id text,
    ADD COLUMN profile_model_id text,
    ADD COLUMN context_tokenizer text CHECK(context_tokenizer IN ('cl100k_base','o200k_base','p50k_base')),
    ADD COLUMN context_knowledge_tokens bigint CHECK(context_knowledge_tokens>=0),
    ADD CONSTRAINT projects_context_pair CHECK((context_tokenizer IS NULL)=(context_knowledge_tokens IS NULL)),
    ADD CONSTRAINT projects_mapping_pair CHECK((mapping_kind IS NOT DISTINCT FROM 'runner')=(mapping_runner IS NOT NULL));

CREATE INDEX projects_selection ON projects(deleted,rowid,id);
CREATE INDEX projects_logo_digest ON projects(logo_digest) WHERE logo_digest IS NOT NULL;
CREATE TABLE project_runner_bindings (
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    runner_id text COLLATE "C" NOT NULL,
    repository_path text NOT NULL,
    service_registration text NOT NULL,
    PRIMARY KEY(project_id,runner_id)
);
CREATE INDEX project_runner_bindings_runner ON project_runner_bindings(runner_id,project_id);
CREATE TABLE project_mirrors (
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    runner_id text COLLATE "C" NOT NULL,
    path text NOT NULL,
    PRIMARY KEY(project_id,runner_id)
);
CREATE TABLE project_setups (
    project_id text COLLATE "C" PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    runner_id text COLLATE "C" NOT NULL,
    repository_source text NOT NULL,
    repository_path text NOT NULL,
    service_registration text NOT NULL,
    harness_enabled boolean NOT NULL
);
CREATE INDEX project_setups_runner ON project_setups(runner_id,project_id);
