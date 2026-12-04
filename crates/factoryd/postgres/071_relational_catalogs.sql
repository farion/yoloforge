-- Relational normalization for devices, knowledge, notifications, releases,
-- models, skills and MCP catalogs/grants. Zero JSON columns or constraints.

ALTER TABLE devices DROP CONSTRAINT IF EXISTS devices_data_check;
ALTER TABLE devices ALTER COLUMN data DROP NOT NULL;
ALTER TABLE devices
    ADD COLUMN name text,
    ADD COLUMN role text CHECK(role IN ('admin','operator','runner')),
    ADD COLUMN runner_id text COLLATE "C",
    ADD COLUMN created_ms numeric(20,0) CHECK(created_ms BETWEEN 0 AND 18446744073709551615);

DROP INDEX IF EXISTS knowledge_branch_scope;
ALTER TABLE knowledge DROP CONSTRAINT IF EXISTS knowledge_data_check;
ALTER TABLE knowledge ALTER COLUMN data DROP NOT NULL;
ALTER TABLE knowledge
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 1 AND 18446744073709551615),
    ADD COLUMN branch text,
    ADD COLUMN supersedes text COLLATE "C" REFERENCES knowledge(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN superseded_by text COLLATE "C" REFERENCES knowledge(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN title text,
    ADD COLUMN content text,
    ADD COLUMN source text,
    ADD COLUMN source_command text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN created_ms numeric(20,0) CHECK(created_ms BETWEEN 0 AND 18446744073709551615);
CREATE INDEX knowledge_branch_scope ON knowledge(project_id,retired,branch);

ALTER TABLE notifications DROP CONSTRAINT IF EXISTS notifications_data_check;
ALTER TABLE notifications ALTER COLUMN data DROP NOT NULL;
ALTER TABLE notifications
    ADD COLUMN project_id text COLLATE "C",
    ADD COLUMN command_id text COLLATE "C",
    ADD COLUMN question_id text COLLATE "C",
    ADD COLUMN ticket_id text COLLATE "C",
    ADD COLUMN title text,
    ADD COLUMN kind text COLLATE "C",
    ADD COLUMN created_ms numeric(20,0) CHECK(created_ms BETWEEN 0 AND 18446744073709551615);

ALTER TABLE project_releases DROP CONSTRAINT IF EXISTS project_releases_data_check;
ALTER TABLE project_releases ALTER COLUMN data DROP NOT NULL;
ALTER TABLE project_releases
    ADD COLUMN runner_id text COLLATE "C",
    ADD COLUMN status text CHECK(status IN ('running','succeeded','failed','cancelled')),
    ADD COLUMN started_ms numeric(20,0) CHECK(started_ms BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN script text,
    ADD COLUMN checkout_commit text,
    ADD COLUMN checkout_dirty boolean;
CREATE TABLE project_release_attributes (
    release_id text COLLATE "C" NOT NULL REFERENCES project_releases(id) ON DELETE CASCADE,
    attr_key text COLLATE "C" NOT NULL,
    value_kind text NOT NULL CHECK(value_kind IN ('bool','int','uint','float','text')),
    bool_value boolean,
    int_value bigint,
    uint_value numeric(20,0) CHECK(uint_value BETWEEN 0 AND 18446744073709551615),
    float_value double precision,
    text_value text,
    PRIMARY KEY(release_id,attr_key)
);

ALTER TABLE factory_model_settings DROP CONSTRAINT IF EXISTS factory_model_settings_data_check;
ALTER TABLE factory_model_settings ALTER COLUMN data DROP NOT NULL;
ALTER TABLE factory_model_settings
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN default_access_id text COLLATE "C",
    ADD COLUMN default_model_id text,
    ADD COLUMN orchestrator_access_id text COLLATE "C",
    ADD COLUMN orchestrator_model_id text,
    ADD COLUMN implementer_access_id text COLLATE "C",
    ADD COLUMN implementer_model_id text,
    ADD COLUMN reviewer_access_id text COLLATE "C",
    ADD COLUMN reviewer_model_id text,
    ADD COLUMN supervisor_access_id text COLLATE "C",
    ADD COLUMN supervisor_model_id text,
    ADD COLUMN memorizer_access_id text COLLATE "C",
    ADD COLUMN memorizer_model_id text,
    ADD COLUMN merger_access_id text COLLATE "C",
    ADD COLUMN merger_model_id text;
CREATE TABLE factory_model_accesses (
    position bigint PRIMARY KEY CHECK(position>=0),
    access_id text COLLATE "C" NOT NULL UNIQUE,
    name text NOT NULL
);
CREATE TABLE factory_model_access_models (
    access_id text COLLATE "C" NOT NULL REFERENCES factory_model_accesses(access_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    model_id text NOT NULL,
    transport text CHECK(transport IN ('chat','responses','messages')),
    PRIMARY KEY(access_id,position)
);

ALTER TABLE project_model_settings DROP CONSTRAINT IF EXISTS project_model_settings_data_check;
ALTER TABLE project_model_settings ALTER COLUMN data DROP NOT NULL;
ALTER TABLE project_model_settings
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN orchestrator_access_id text COLLATE "C",
    ADD COLUMN orchestrator_model_id text,
    ADD COLUMN implementer_access_id text COLLATE "C",
    ADD COLUMN implementer_model_id text,
    ADD COLUMN reviewer_access_id text COLLATE "C",
    ADD COLUMN reviewer_model_id text,
    ADD COLUMN supervisor_access_id text COLLATE "C",
    ADD COLUMN supervisor_model_id text,
    ADD COLUMN memorizer_access_id text COLLATE "C",
    ADD COLUMN memorizer_model_id text,
    ADD COLUMN merger_access_id text COLLATE "C",
    ADD COLUMN merger_model_id text;

ALTER TABLE task_models DROP CONSTRAINT IF EXISTS task_models_data_check;
ALTER TABLE task_models ALTER COLUMN data DROP NOT NULL;
ALTER TABLE task_models
    ADD COLUMN override_access_id text COLLATE "C",
    ADD COLUMN override_model_id text,
    ADD COLUMN orchestrator_access_id text COLLATE "C",
    ADD COLUMN orchestrator_model_id text,
    ADD COLUMN implementer_access_id text COLLATE "C",
    ADD COLUMN implementer_model_id text,
    ADD COLUMN reviewer_access_id text COLLATE "C",
    ADD COLUMN reviewer_model_id text,
    ADD COLUMN supervisor_access_id text COLLATE "C",
    ADD COLUMN supervisor_model_id text,
    ADD COLUMN memorizer_access_id text COLLATE "C",
    ADD COLUMN memorizer_model_id text;

ALTER TABLE model_oauth_completions
    ADD COLUMN outcome_kind text CHECK(outcome_kind IN ('connected_new','connected_rebound','cancelled','state')),
    ADD COLUMN outcome_state text,
    ADD COLUMN default_access_id text COLLATE "C",
    ADD COLUMN default_model_id text;

ALTER TABLE project_skills DROP CONSTRAINT IF EXISTS project_skills_data_check;
ALTER TABLE project_skills ALTER COLUMN data DROP NOT NULL;
ALTER TABLE project_skills
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615);
CREATE TABLE project_repo_skills (
    project_id text COLLATE "C" NOT NULL REFERENCES project_skills(project_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    skill_id text NOT NULL,
    PRIMARY KEY(project_id,position)
);
CREATE TABLE project_factory_skills (
    project_id text COLLATE "C" NOT NULL REFERENCES project_skills(project_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    skill_id text NOT NULL,
    version bigint NOT NULL CHECK(version BETWEEN 1 AND 4294967295),
    PRIMARY KEY(project_id,position)
);

ALTER TABLE task_skills DROP CONSTRAINT IF EXISTS task_skills_data_check;
ALTER TABLE task_skills ALTER COLUMN data DROP NOT NULL;
ALTER TABLE task_skills
    ADD COLUMN repo_selected boolean;
CREATE TABLE task_repo_skills (
    ticket_id text COLLATE "C" NOT NULL REFERENCES task_skills(ticket_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    skill_id text NOT NULL,
    PRIMARY KEY(ticket_id,position)
);
CREATE TABLE task_factory_skills (
    ticket_id text COLLATE "C" NOT NULL REFERENCES task_skills(ticket_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    skill_id text NOT NULL,
    version bigint NOT NULL CHECK(version BETWEEN 1 AND 4294967295),
    PRIMARY KEY(ticket_id,position)
);

ALTER TABLE factory_skill_versions
    DROP CONSTRAINT IF EXISTS factory_skill_versions_summary_check,
    DROP CONSTRAINT IF EXISTS factory_skill_versions_files_check,
    ALTER COLUMN summary DROP NOT NULL,
    ALTER COLUMN files DROP NOT NULL,
    ADD COLUMN name text,
    ADD COLUMN description text;
CREATE TABLE factory_skill_files (
    skill_id text COLLATE "C" NOT NULL,
    version bigint NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    path text NOT NULL,
    content_utf8 bytea NOT NULL,
    PRIMARY KEY(skill_id,version,position),
    UNIQUE(skill_id,version,path),
    FOREIGN KEY(skill_id,version) REFERENCES factory_skill_versions(id,version) ON DELETE CASCADE
);

ALTER TABLE local_mcp_catalog DROP CONSTRAINT IF EXISTS local_mcp_catalog_data_check;
ALTER TABLE local_mcp_catalog ALTER COLUMN data DROP NOT NULL;
ALTER TABLE local_mcp_catalog
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615);
CREATE TABLE local_mcp_entries (
    position bigint PRIMARY KEY CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL UNIQUE,
    name text NOT NULL,
    all_runners boolean NOT NULL
);
CREATE TABLE local_mcp_arguments (
    mcp_id text COLLATE "C" NOT NULL REFERENCES local_mcp_entries(mcp_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    argument text NOT NULL,
    PRIMARY KEY(mcp_id,position)
);
CREATE TABLE local_mcp_runners (
    mcp_id text COLLATE "C" NOT NULL REFERENCES local_mcp_entries(mcp_id) ON DELETE CASCADE,
    excluded boolean NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    runner_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(mcp_id,excluded,position)
);

ALTER TABLE project_local_mcps DROP CONSTRAINT IF EXISTS project_local_mcps_data_check;
ALTER TABLE project_local_mcps ALTER COLUMN data DROP NOT NULL;
ALTER TABLE project_local_mcps
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615);
CREATE TABLE project_mcp_grants (
    project_id text COLLATE "C" NOT NULL REFERENCES project_local_mcps(project_id) ON DELETE CASCADE,
    required boolean NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(project_id,required,position)
);

ALTER TABLE task_local_mcps DROP CONSTRAINT IF EXISTS task_local_mcps_data_check;
ALTER TABLE task_local_mcps ALTER COLUMN data DROP NOT NULL;
CREATE TABLE task_mcp_entries (
    ticket_id text COLLATE "C" NOT NULL REFERENCES task_local_mcps(ticket_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    name text NOT NULL,
    all_runners boolean NOT NULL,
    PRIMARY KEY(ticket_id,position)
);
CREATE TABLE task_mcp_arguments (
    ticket_id text COLLATE "C" NOT NULL,
    mcp_position bigint NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    argument text NOT NULL,
    PRIMARY KEY(ticket_id,mcp_position,position),
    FOREIGN KEY(ticket_id,mcp_position) REFERENCES task_mcp_entries(ticket_id,position) ON DELETE CASCADE
);
CREATE TABLE task_mcp_runners (
    ticket_id text COLLATE "C" NOT NULL,
    mcp_position bigint NOT NULL,
    excluded boolean NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    runner_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(ticket_id,mcp_position,excluded,position),
    FOREIGN KEY(ticket_id,mcp_position) REFERENCES task_mcp_entries(ticket_id,position) ON DELETE CASCADE
);
CREATE TABLE task_remote_mcps (
    ticket_id text COLLATE "C" NOT NULL REFERENCES task_local_mcps(ticket_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    name text NOT NULL,
    revision numeric(20,0) NOT NULL CHECK(revision BETWEEN 0 AND 18446744073709551615),
    PRIMARY KEY(ticket_id,position)
);
CREATE TABLE task_optional_mcps (
    ticket_id text COLLATE "C" NOT NULL REFERENCES task_local_mcps(ticket_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(ticket_id,position)
);

ALTER TABLE remote_mcps DROP CONSTRAINT IF EXISTS remote_mcps_data_check;
ALTER TABLE remote_mcps ALTER COLUMN data DROP NOT NULL;
ALTER TABLE remote_mcps
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN deleted boolean,
    ADD COLUMN name text,
    ADD COLUMN url text,
    ADD COLUMN auth_kind text CHECK(auth_kind IN ('none','header','oauth')),
    ADD COLUMN header_name text,
    ADD COLUMN header_bearer boolean,
    ADD COLUMN oauth_client_id text,
    ADD COLUMN oauth_auth_url text,
    ADD COLUMN oauth_token_url text,
    ADD COLUMN oauth_redirect_uri text,
    ADD COLUMN oauth_scope text,
    ADD COLUMN has_key boolean;
