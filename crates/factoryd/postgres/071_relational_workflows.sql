-- Relational normalization for directs, draft resets, session prompt queues,
-- deferred manual turns and orchestration/supervisor/memory evaluations.

ALTER TABLE directs DROP CONSTRAINT IF EXISTS directs_data_check;
ALTER TABLE directs DROP CONSTRAINT IF EXISTS directs_pending_turn_check;
ALTER TABLE directs ALTER COLUMN data DROP NOT NULL;
ALTER TABLE directs
    ADD COLUMN release_agent boolean,
    ADD COLUMN state text CHECK(state IN ('open','archiving','archived')),
    ADD COLUMN created_ms numeric(20,0) CHECK(created_ms BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN selection_runner text COLLATE "C",
    ADD COLUMN model_access_id text COLLATE "C",
    ADD COLUMN model_id text,
    ADD COLUMN optional_mcps_selected boolean,
    ADD COLUMN root_command_id text COLLATE "C",
    ADD COLUMN current_command_id text COLLATE "C",
    ADD COLUMN preparation_failed boolean;
CREATE INDEX directs_root_command ON directs(root_command_id) WHERE root_command_id IS NOT NULL;
CREATE INDEX directs_project_page ON directs(project_id,state,created_ms DESC,id DESC) WHERE NOT release_agent;
CREATE TABLE direct_optional_mcps (
    direct_id text COLLATE "C" NOT NULL REFERENCES directs(id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(direct_id,position)
);
CREATE TABLE direct_pending_turns (
    direct_id text COLLATE "C" PRIMARY KEY REFERENCES directs(id) ON DELETE CASCADE,
    prompt_utf8 bytea NOT NULL,
    mcps_pinned boolean NOT NULL
);
CREATE TABLE direct_pending_attachments (
    direct_id text COLLATE "C" NOT NULL REFERENCES direct_pending_turns(direct_id) ON DELETE CASCADE,
    kind text NOT NULL CHECK(kind IN ('image','file')),
    position bigint NOT NULL CHECK(position>=0),
    name text NOT NULL,
    mime text NOT NULL,
    blob_digest text COLLATE "C" NOT NULL REFERENCES input_blobs(digest),
    PRIMARY KEY(direct_id,kind,position)
);
CREATE INDEX direct_pending_attachments_blob ON direct_pending_attachments(blob_digest);
CREATE TABLE direct_pending_local_mcps (
    direct_id text COLLATE "C" NOT NULL REFERENCES direct_pending_turns(direct_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    name text NOT NULL,
    all_runners boolean NOT NULL,
    PRIMARY KEY(direct_id,position)
);
CREATE TABLE direct_pending_mcp_arguments (
    direct_id text COLLATE "C" NOT NULL,
    mcp_position bigint NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    argument text NOT NULL,
    PRIMARY KEY(direct_id,mcp_position,position),
    FOREIGN KEY(direct_id,mcp_position) REFERENCES direct_pending_local_mcps(direct_id,position) ON DELETE CASCADE
);
CREATE TABLE direct_pending_mcp_runners (
    direct_id text COLLATE "C" NOT NULL,
    mcp_position bigint NOT NULL,
    excluded boolean NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    runner_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(direct_id,mcp_position,excluded,position),
    FOREIGN KEY(direct_id,mcp_position) REFERENCES direct_pending_local_mcps(direct_id,position) ON DELETE CASCADE
);
CREATE TABLE direct_pending_remote_mcps (
    direct_id text COLLATE "C" NOT NULL REFERENCES direct_pending_turns(direct_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    name text NOT NULL,
    revision numeric(20,0) NOT NULL CHECK(revision BETWEEN 0 AND 18446744073709551615),
    PRIMARY KEY(direct_id,position)
);

ALTER TABLE draft_resets DROP CONSTRAINT IF EXISTS draft_resets_data_check;
ALTER TABLE draft_resets ALTER COLUMN data DROP NOT NULL;
ALTER TABLE draft_resets
    ADD COLUMN command_id text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN ownership_epoch numeric(20,0) CHECK(ownership_epoch BETWEEN 0 AND 18446744073709551615);
CREATE TABLE draft_reset_mergers (
    request_id text COLLATE "C" NOT NULL REFERENCES draft_resets(request_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    command_id text COLLATE "C" NOT NULL REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    PRIMARY KEY(request_id,position)
);

ALTER TABLE session_prompt_queue DROP CONSTRAINT IF EXISTS session_prompt_queue_data_check;
ALTER TABLE session_prompt_queue ALTER COLUMN data DROP NOT NULL;
ALTER TABLE session_prompt_queue
    ADD COLUMN request_id text COLLATE "C",
    ADD COLUMN prompt_utf8 bytea,
    ADD COLUMN steering text CHECK(steering IN ('requested','settled'));
CREATE INDEX session_prompt_queue_request ON session_prompt_queue(command_id,request_id,sequence);
CREATE TABLE session_prompt_queue_attachments (
    sequence bigint NOT NULL REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE,
    kind text NOT NULL CHECK(kind IN ('image','file')),
    position bigint NOT NULL CHECK(position>=0),
    name text NOT NULL,
    mime text NOT NULL,
    blob_digest text COLLATE "C" NOT NULL REFERENCES input_blobs(digest),
    PRIMARY KEY(sequence,kind,position)
);
CREATE INDEX session_prompt_queue_attachments_blob ON session_prompt_queue_attachments(blob_digest);

ALTER TABLE deferred_manual_turns ALTER COLUMN data DROP NOT NULL;
ALTER TABLE deferred_manual_turns
    ADD COLUMN command_id text COLLATE "C" UNIQUE,
    ADD COLUMN stream_id text COLLATE "C",
    ADD COLUMN runner_id text COLLATE "C",
    ADD COLUMN ownership_epoch numeric(20,0) CHECK(ownership_epoch BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN kind text CHECK(kind IN ('check_open_code','prepare_workspace','run_agent','checkpoint','review_checkpoint','integrate_review','target_git')),
    ADD COLUMN state text CHECK(state IN ('pending','accepted','succeeded','failed')),
    ADD COLUMN intent_key text,
    ADD COLUMN created_ms numeric(20,0) CHECK(created_ms BETWEEN 0 AND 18446744073709551615);
CREATE TABLE deferred_turn_workspaces (
    root_id text COLLATE "C" PRIMARY KEY REFERENCES deferred_manual_turns(root_id) ON DELETE CASCADE,
    project_id text COLLATE "C" NOT NULL,
    branch text NOT NULL,
    base_branch text NOT NULL,
    checkpoint_command text COLLATE "C",
    checkpoint_commit text,
    checkpoint_sha256 text,
    checkpoint_bytes numeric(20,0) CHECK(checkpoint_bytes BETWEEN 0 AND 18446744073709551615),
    setup_runner text COLLATE "C",
    setup_source text,
    setup_path text,
    setup_registration text,
    setup_harness_enabled boolean,
    git_present boolean NOT NULL,
    git_resume boolean,
    git_commit boolean,
    git_commit_message text,
    git_tag_kind text CHECK(git_tag_kind IN ('named','patch','minor','major')),
    git_tag_name text,
    git_push boolean,
    git_remote text
);
CREATE TABLE deferred_turn_agents (
    root_id text COLLATE "C" PRIMARY KEY REFERENCES deferred_manual_turns(root_id) ON DELETE CASCADE,
    prompt_utf8 bytea NOT NULL,
    user_prompt_utf8 bytea,
    role text NOT NULL,
    read_only boolean NOT NULL,
    factory_handoff boolean NOT NULL,
    discussion boolean NOT NULL,
    manual_turn boolean NOT NULL,
    defer_publication boolean NOT NULL,
    repo_skills_selected boolean NOT NULL,
    review_of text COLLATE "C",
    review_source text COLLATE "C",
    continuation_root text COLLATE "C",
    continuation_previous text COLLATE "C",
    toolchain text NOT NULL,
    start_command text NOT NULL,
    test_command text NOT NULL,
    provider_id text NOT NULL,
    model_id text NOT NULL,
    context_tokenizer text CHECK(context_tokenizer IN ('cl100k_base','o200k_base','p50k_base')),
    context_knowledge_tokens numeric(20,0) CHECK(context_knowledge_tokens BETWEEN 0 AND 18446744073709551615)
);
CREATE TABLE deferred_turn_repo_skills (
    root_id text COLLATE "C" NOT NULL REFERENCES deferred_turn_agents(root_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    skill_id text NOT NULL,
    PRIMARY KEY(root_id,position)
);
CREATE TABLE deferred_turn_factory_skills (
    root_id text COLLATE "C" NOT NULL REFERENCES deferred_turn_agents(root_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    skill_id text NOT NULL,
    version bigint NOT NULL CHECK(version BETWEEN 1 AND 4294967295),
    PRIMARY KEY(root_id,position)
);
CREATE TABLE deferred_turn_local_mcps (
    root_id text COLLATE "C" NOT NULL REFERENCES deferred_turn_agents(root_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    name text NOT NULL,
    all_runners boolean NOT NULL,
    PRIMARY KEY(root_id,position)
);
CREATE TABLE deferred_turn_mcp_arguments (
    root_id text COLLATE "C" NOT NULL,
    mcp_position bigint NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    argument text NOT NULL,
    PRIMARY KEY(root_id,mcp_position,position),
    FOREIGN KEY(root_id,mcp_position) REFERENCES deferred_turn_local_mcps(root_id,position) ON DELETE CASCADE
);
CREATE TABLE deferred_turn_mcp_runners (
    root_id text COLLATE "C" NOT NULL,
    mcp_position bigint NOT NULL,
    excluded boolean NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    runner_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(root_id,mcp_position,excluded,position),
    FOREIGN KEY(root_id,mcp_position) REFERENCES deferred_turn_local_mcps(root_id,position) ON DELETE CASCADE
);
CREATE TABLE deferred_turn_remote_mcps (
    root_id text COLLATE "C" NOT NULL REFERENCES deferred_turn_agents(root_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text COLLATE "C" NOT NULL,
    name text NOT NULL,
    revision numeric(20,0) NOT NULL CHECK(revision BETWEEN 0 AND 18446744073709551615),
    PRIMARY KEY(root_id,position)
);
CREATE TABLE deferred_turn_attachments (
    root_id text COLLATE "C" NOT NULL REFERENCES deferred_turn_agents(root_id) ON DELETE CASCADE,
    kind text NOT NULL CHECK(kind IN ('image','file')),
    position bigint NOT NULL CHECK(position>=0),
    name text NOT NULL,
    mime text NOT NULL,
    blob_digest text COLLATE "C" NOT NULL REFERENCES input_blobs(digest),
    PRIMARY KEY(root_id,kind,position)
);
CREATE INDEX deferred_turn_attachments_blob ON deferred_turn_attachments(blob_digest);

ALTER TABLE supervisor_evaluations DROP CONSTRAINT IF EXISTS supervisor_evaluations_data_check;
ALTER TABLE supervisor_evaluations ALTER COLUMN data DROP NOT NULL;
ALTER TABLE supervisor_evaluations
    ADD COLUMN followup_command_id text COLLATE "C",
    ADD COLUMN runtime_container text,
    ADD COLUMN runtime_started_at text,
    ADD COLUMN target_stream_revision numeric(20,0) CHECK(target_stream_revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN policy_revision numeric(20,0) CHECK(policy_revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN created_ms numeric(20,0) CHECK(created_ms BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN outcome text,
    ADD COLUMN decision_action text CHECK(decision_action IN ('wait','compact','close','terminate','continue','reallocate')),
    ADD COLUMN decision_reason text,
    ADD COLUMN decision_memory text,
    ADD COLUMN decision_followup text,
    ADD COLUMN action_request_id text COLLATE "C",
    ADD COLUMN knowledge_id text COLLATE "C";

ALTER TABLE task_routing DROP CONSTRAINT IF EXISTS task_routing_data_check;
ALTER TABLE task_routing ALTER COLUMN data DROP NOT NULL;
ALTER TABLE task_routing
    ADD COLUMN input text,
    ADD COLUMN max_parallel smallint CHECK(max_parallel BETWEEN 0 AND 255),
    ADD COLUMN command_id text COLLATE "C",
    ADD COLUMN resolved boolean,
    ADD COLUMN after_ms numeric(20,0) CHECK(after_ms BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN attempts bigint CHECK(attempts>=0),
    ADD COLUMN question_id text COLLATE "C",
    ADD COLUMN decision_action text CHECK(decision_action IN ('discussion','new','session','wait','defer','discard','target_git')),
    ADD COLUMN decision_reason text,
    ADD COLUMN decision_session_id text COLLATE "C",
    ADD COLUMN decision_question text,
    ADD COLUMN decision_worktree_prompt text,
    ADD COLUMN git_resume boolean,
    ADD COLUMN git_commit boolean,
    ADD COLUMN git_commit_message text,
    ADD COLUMN git_tag_kind text CHECK(git_tag_kind IN ('named','patch','minor','major')),
    ADD COLUMN git_tag_name text,
    ADD COLUMN git_push boolean,
    ADD COLUMN git_remote text;
CREATE INDEX task_routing_command ON task_routing(command_id);
CREATE INDEX task_routing_question ON task_routing(question_id) WHERE question_id IS NOT NULL;
CREATE TABLE task_routing_candidates (
    ticket_id text COLLATE "C" NOT NULL REFERENCES task_routing(ticket_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    command_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(ticket_id,position)
);

ALTER TABLE task_title_runs DROP CONSTRAINT IF EXISTS task_title_runs_data_check;
ALTER TABLE task_title_runs ALTER COLUMN data DROP NOT NULL;
ALTER TABLE task_title_runs
    ADD COLUMN input text,
    ADD COLUMN max_parallel smallint CHECK(max_parallel BETWEEN 0 AND 255),
    ADD COLUMN command_id text COLLATE "C",
    ADD COLUMN resolved boolean,
    ADD COLUMN after_ms numeric(20,0) CHECK(after_ms BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN attempts bigint CHECK(attempts>=0),
    ADD COLUMN question_id text COLLATE "C",
    ADD COLUMN decision_action text CHECK(decision_action IN ('discussion','new','session','wait','defer','discard','target_git')),
    ADD COLUMN decision_reason text,
    ADD COLUMN decision_session_id text COLLATE "C",
    ADD COLUMN decision_question text,
    ADD COLUMN decision_worktree_prompt text,
    ADD COLUMN git_resume boolean,
    ADD COLUMN git_commit boolean,
    ADD COLUMN git_commit_message text,
    ADD COLUMN git_tag_kind text CHECK(git_tag_kind IN ('named','patch','minor','major')),
    ADD COLUMN git_tag_name text,
    ADD COLUMN git_push boolean,
    ADD COLUMN git_remote text;
CREATE TABLE task_title_candidates (
    ticket_id text COLLATE "C" NOT NULL REFERENCES task_title_runs(ticket_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    command_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(ticket_id,position)
);

ALTER TABLE question_evaluations DROP CONSTRAINT IF EXISTS question_evaluations_data_check;
ALTER TABLE question_evaluations ALTER COLUMN data DROP NOT NULL;
ALTER TABLE question_evaluations
    ADD COLUMN command_id text COLLATE "C",
    ADD COLUMN request_id text COLLATE "C",
    ADD COLUMN outcome text;

ALTER TABLE memory_evaluations DROP CONSTRAINT IF EXISTS memory_evaluations_data_check;
ALTER TABLE memory_evaluations ALTER COLUMN data DROP NOT NULL;
ALTER TABLE memory_evaluations
    ADD COLUMN command_id text COLLATE "C",
    ADD COLUMN outcome text,
    ADD COLUMN knowledge_id text COLLATE "C";
CREATE INDEX memory_evaluations_knowledge ON memory_evaluations(knowledge_id) WHERE outcome='stored_branch_observation';
CREATE TABLE memory_evaluation_candidates (
    source_command_id text COLLATE "C" NOT NULL REFERENCES memory_evaluations(source_command_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    knowledge_id text COLLATE "C" NOT NULL,
    expected_revision numeric(20,0) NOT NULL CHECK(expected_revision BETWEEN 0 AND 18446744073709551615),
    PRIMARY KEY(source_command_id,position)
);

ALTER TABLE workspace_recoveries DROP CONSTRAINT IF EXISTS workspace_recoveries_data_check;
ALTER TABLE workspace_recoveries ALTER COLUMN data DROP NOT NULL;
ALTER TABLE workspace_recoveries
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN controller_id text COLLATE "C",
    ADD COLUMN repair_ticket_id text COLLATE "C",
    ADD COLUMN outcome text;
