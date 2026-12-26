-- Factory-owned executions use the existing command/archive model, not devices
-- or runner registrations. All execution receipts are typed source records.
CREATE TABLE factory_merger_executions (
    command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id),
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id),
    workspace_path text NOT NULL,
    archive_cursor text,
    prompt_admitted boolean NOT NULL DEFAULT false,
    prompt_attempted boolean NOT NULL DEFAULT false,
    retry_after_ms bigint NOT NULL DEFAULT 0,
    blocker text CHECK(blocker IN ('opencode_unavailable','prompt_unconfirmed','execution_idle','workspace_failed',
        'archive_failed','git_failed','agent_failed','claude_agent_unconfigured','internal_failure'))
);
CREATE INDEX factory_merger_executions_project ON factory_merger_executions(project_id,command_id);
CREATE INDEX project_merger_prompts_command ON project_merger_prompts(command_id,sequence DESC);
CREATE INDEX commands_factory_merger_queue ON commands(runner_id,rowid,id)
    WHERE state IN ('pending','accepted');
CREATE TABLE project_merger_git_operations (
    sequence bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id),
    integration_sequence bigint REFERENCES project_integrations(sequence),
    started_ms bigint NOT NULL CHECK(started_ms>=0),
    finished_ms bigint NOT NULL CHECK(finished_ms>=started_ms),
    directory text NOT NULL,
    exit_code integer,
    spawn_failed boolean NOT NULL,
    response_bytes bigint NOT NULL CHECK(response_bytes>0 AND response_bytes<=160000),
    integration_step text CHECK(integration_step IN ('handoff','factory_merged','conflict','target_confirmed','target_blocked')),
    commit_oid text CHECK(commit_oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    target_branch text, blocker text, batch_sequence bigint,
    CHECK(integration_step IS NULL OR (integration_sequence IS NOT NULL AND commit_oid IS NOT NULL)),
    CHECK((blocker IS NOT NULL)=COALESCE(integration_step='target_blocked',false)),
    CONSTRAINT merger_git_project_sequence UNIQUE(project_id,sequence),
    CONSTRAINT merger_git_batch_owner FOREIGN KEY(project_id,batch_sequence) REFERENCES project_merger_git_operations(project_id,sequence),
    CONSTRAINT merger_git_batch_root CHECK(batch_sequence IS NULL OR (integration_sequence IS NULL AND batch_sequence<=sequence))
);
CREATE INDEX project_merger_git_operations_project ON project_merger_git_operations(project_id,sequence DESC);
CREATE TABLE project_merger_git_arguments (
    operation_sequence bigint NOT NULL REFERENCES project_merger_git_operations(sequence),
    position integer NOT NULL CHECK(position>=0),
    value text NOT NULL,
    PRIMARY KEY(operation_sequence,position)
);
CREATE TABLE factory_merger_takeovers (
    old_command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id),
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id),
    old_directory text NOT NULL,
    head_oid text NOT NULL CHECK(head_oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    session_id text NOT NULL,
    observed_ms bigint NOT NULL CHECK(observed_ms>=0)
);
