CREATE TABLE factory_reasoning (
    settings_id bigint NOT NULL REFERENCES factory_model_settings(id) ON DELETE CASCADE,
    role text NOT NULL CHECK(role IN ('default','orchestrator','implementer','reviewer','supervisor','memorizer','merger')),
    variant text NOT NULL,
    PRIMARY KEY(settings_id,role)
);
CREATE TABLE project_reasoning (
    project_id text COLLATE "C" NOT NULL REFERENCES project_model_settings(project_id) ON DELETE CASCADE,
    role text NOT NULL CHECK(role IN ('orchestrator','implementer','reviewer','supervisor','memorizer','merger')),
    variant text NOT NULL,
    PRIMARY KEY(project_id,role)
);
CREATE TABLE task_reasoning (
    ticket_id text COLLATE "C" NOT NULL REFERENCES task_models(ticket_id) ON DELETE CASCADE,
    role text NOT NULL CHECK(role IN ('override','orchestrator','implementer','reviewer','supervisor','memorizer')),
    variant text NOT NULL,
    PRIMARY KEY(ticket_id,role)
);
CREATE TABLE session_reasoning (
    root_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    variant text
);
CREATE TABLE session_selection_delivery (
    root_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    command_id text COLLATE "C" NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    request_id text COLLATE "C" NOT NULL,
    settled boolean NOT NULL DEFAULT false
);
CREATE TABLE session_prompt_selections (
    sequence bigint PRIMARY KEY REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE,
    access_id text COLLATE "C" NOT NULL,
    model_id text COLLATE "C" NOT NULL,
    reasoning_variant text
);
ALTER TABLE factory_model_access_models ADD CONSTRAINT factory_model_identity UNIQUE(access_id,model_id);
CREATE TABLE model_details (
    access_id text COLLATE "C" NOT NULL,
    model_id text NOT NULL,
    name text NOT NULL,
    PRIMARY KEY(access_id,model_id),
    FOREIGN KEY(access_id,model_id) REFERENCES factory_model_access_models(access_id,model_id) ON DELETE CASCADE
);
CREATE TABLE model_reasoning_variants (
    access_id text COLLATE "C" NOT NULL,
    model_id text NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    variant text NOT NULL CHECK(length(variant)>0),
    PRIMARY KEY(access_id,model_id,position),
    UNIQUE(access_id,model_id,variant),
    FOREIGN KEY(access_id,model_id) REFERENCES model_details(access_id,model_id) ON DELETE CASCADE
);
CREATE TABLE claude_model_details (
    runner_id text COLLATE "C" NOT NULL,
    model_id text NOT NULL,
    name text NOT NULL,
    PRIMARY KEY(runner_id,model_id),
    FOREIGN KEY(runner_id,model_id) REFERENCES claude_runner_models(runner_id,model_id) ON DELETE CASCADE
);
CREATE TABLE claude_reasoning_variants (
    runner_id text COLLATE "C" NOT NULL,
    model_id text NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    variant text NOT NULL CHECK(length(variant)>0),
    PRIMARY KEY(runner_id,model_id,position),
    UNIQUE(runner_id,model_id,variant),
    FOREIGN KEY(runner_id,model_id) REFERENCES claude_model_details(runner_id,model_id) ON DELETE CASCADE
);
ALTER TABLE command_agents ADD COLUMN reasoning_variant text;
ALTER TABLE directs ADD COLUMN reasoning_variant text;
ALTER TABLE projects ADD COLUMN profile_reasoning_variant text;
ALTER TABLE checkpoints ADD COLUMN reasoning_variant text;
ALTER TABLE deferred_turn_agents ADD COLUMN reasoning_variant text;
