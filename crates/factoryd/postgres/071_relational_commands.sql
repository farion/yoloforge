-- Unregistered until ALL command readers, writers, archive views and purge
-- paths switch together. No parallel document/projection may be deployed.
ALTER TABLE commands
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT commands_data_check,
    ADD COLUMN ownership_epoch numeric(20,0) CHECK(ownership_epoch BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN kind text CHECK(kind IN ('check_open_code','prepare_workspace','run_agent','checkpoint',
        'review_checkpoint','integrate_review','target_git')),
    ADD COLUMN intent_key text,
    ADD COLUMN created_ms numeric(20,0) CHECK(created_ms BETWEEN 0 AND 18446744073709551615);
CREATE TABLE command_agents (
    command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    prompt_utf8 bytea NOT NULL,
    user_prompt_utf8 bytea,
    role text NOT NULL,
    read_only boolean NOT NULL,
    factory_handoff boolean NOT NULL,
    discussion boolean NOT NULL,
    manual_turn boolean NOT NULL,
    defer_publication boolean NOT NULL,
    direct_merge_prompt boolean NOT NULL,
    merge_source text COLLATE "C",
    merge_parent text COLLATE "C",
    approved_publication_source text COLLATE "C",
    merge_recovery boolean NOT NULL,
    reviewed_merger boolean NOT NULL,
    repo_skills_selected boolean NOT NULL,
    review_of text COLLATE "C" REFERENCES tickets(id) DEFERRABLE INITIALLY DEFERRED,
    review_source text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    continuation_root text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    continuation_previous text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    toolchain text NOT NULL,
    start_command text NOT NULL,
    test_command text NOT NULL,
    provider_id text NOT NULL,
    model_id text NOT NULL,
    context_tokenizer text CHECK(context_tokenizer IN ('cl100k_base','o200k_base','p50k_base')),
    context_knowledge_tokens numeric(20,0) CHECK(context_knowledge_tokens BETWEEN 0 AND 18446744073709551615),
    CHECK((continuation_root IS NULL)=(continuation_previous IS NULL)),
    CHECK((context_tokenizer IS NULL)=(context_knowledge_tokens IS NULL))
);
CREATE INDEX command_agents_root ON command_agents(continuation_root,command_id);
CREATE INDEX command_agents_review ON command_agents(review_of,review_source,command_id);
CREATE TABLE command_repo_skills (
    command_id text COLLATE "C" NOT NULL REFERENCES command_agents(command_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    skill_id text NOT NULL,
    PRIMARY KEY(command_id,position)
);
CREATE TABLE command_factory_skills (
    command_id text COLLATE "C" NOT NULL REFERENCES command_agents(command_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    skill_id text NOT NULL,
    version bigint NOT NULL CHECK(version BETWEEN 0 AND 4294967295),
    PRIMARY KEY(command_id,position)
);
CREATE TABLE command_local_mcps (
    command_id text COLLATE "C" NOT NULL REFERENCES command_agents(command_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text NOT NULL,
    name text NOT NULL,
    all_runners boolean NOT NULL,
    PRIMARY KEY(command_id,position)
);
CREATE TABLE command_mcp_arguments (
    command_id text COLLATE "C" NOT NULL,
    mcp_position bigint NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    argument text NOT NULL,
    PRIMARY KEY(command_id,mcp_position,position),
    FOREIGN KEY(command_id,mcp_position) REFERENCES command_local_mcps(command_id,position) ON DELETE CASCADE
);
CREATE TABLE command_mcp_runners (
    command_id text COLLATE "C" NOT NULL,
    mcp_position bigint NOT NULL,
    excluded boolean NOT NULL,
    position bigint NOT NULL CHECK(position>=0),
    runner_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(command_id,mcp_position,excluded,position),
    FOREIGN KEY(command_id,mcp_position) REFERENCES command_local_mcps(command_id,position) ON DELETE CASCADE
);
CREATE TABLE command_remote_mcps (
    command_id text COLLATE "C" NOT NULL REFERENCES command_agents(command_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    mcp_id text NOT NULL,
    name text NOT NULL,
    revision numeric(20,0) NOT NULL CHECK(revision BETWEEN 0 AND 18446744073709551615),
    PRIMARY KEY(command_id,position)
);
CREATE TABLE command_attachments (
    command_id text COLLATE "C" NOT NULL REFERENCES command_agents(command_id) ON DELETE CASCADE,
    kind text NOT NULL CHECK(kind IN ('image','file')),
    position bigint NOT NULL CHECK(position>=0),
    name text NOT NULL,
    mime text NOT NULL,
    blob_digest text COLLATE "C" NOT NULL REFERENCES input_blobs(digest),
    encoded_sha256 text COLLATE "C" NOT NULL CHECK(length(encoded_sha256)=64),
    PRIMARY KEY(command_id,kind,position)
);
CREATE INDEX command_attachments_blob ON command_attachments(blob_digest);
CREATE INDEX command_attachments_encoded ON command_attachments(encoded_sha256,command_id);
CREATE TABLE command_workspaces (
    command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    project_id text COLLATE "C" NOT NULL REFERENCES projects(id),
    branch text NOT NULL,
    base_branch text NOT NULL,
    checkpoint_command text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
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
    git_remote text,
    CHECK((checkpoint_command IS NULL AND checkpoint_commit IS NULL AND checkpoint_sha256 IS NULL AND checkpoint_bytes IS NULL)
        OR (checkpoint_command IS NOT NULL AND checkpoint_commit IS NOT NULL AND checkpoint_sha256 IS NOT NULL AND checkpoint_bytes IS NOT NULL)),
    CHECK((setup_runner IS NULL AND setup_source IS NULL AND setup_path IS NULL AND setup_registration IS NULL AND setup_harness_enabled IS NULL)
        OR (setup_runner IS NOT NULL AND setup_source IS NOT NULL AND setup_path IS NOT NULL AND setup_registration IS NOT NULL AND setup_harness_enabled IS NOT NULL)),
    CHECK((NOT git_present AND git_resume IS NULL AND git_commit IS NULL AND git_commit_message IS NULL
            AND git_tag_kind IS NULL AND git_tag_name IS NULL AND git_push IS NULL AND git_remote IS NULL)
        OR (git_present AND git_resume IS NOT NULL AND git_commit IS NOT NULL AND git_push IS NOT NULL)),
    CHECK((git_tag_kind IS NOT DISTINCT FROM 'named')=(git_tag_name IS NOT NULL))
);
CREATE TABLE command_progress (
    command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    session_id text NOT NULL,
    message_id text NOT NULL,
    phase text NOT NULL CHECK(phase IN ('starting','running','waiting_input','finalizing','unknown','succeeded','failed','interrupted')),
    summary_utf8 bytea NOT NULL
);
CREATE TABLE command_results (
    command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    kind text NOT NULL CHECK(kind IN ('target_git','review','integration','review_error','checkpoint',
        'checkpoint_error','not_configured','ready','unsupported','unavailable','workspace','workspace_error','agent')),
    git_summary_utf8 bytea,
    git_succeeded boolean,
    review_checkpoint text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    target_commit text,
    candidate_commit text,
    tree text,
    image text,
    test_exit_code integer,
    removal_container text,
    removal_started_at text,
    removal_daemon text,
    removal_observed_ms numeric(20,0) CHECK(removal_observed_ms BETWEEN 0 AND 18446744073709551615),
    log_path text,
    review_command text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    target_branch text,
    previous_commit text,
    integration_commit text,
    error_utf8 bytea,
    checkpoint_commit text,
    checkpoint_parent text,
    checkpoint_tree text,
    checkpoint_bundle_path text,
    checkpoint_sha256 text,
    checkpoint_bytes numeric(20,0) CHECK(checkpoint_bytes BETWEEN 0 AND 18446744073709551615),
    checkpoint_manifest_path text,
    opencode_version text,
    workspace_path text,
    workspace_branch text,
    workspace_base_commit text,
    agent_session_id text,
    agent_message_id text,
    agent_phase text CHECK(agent_phase IN ('starting','running','waiting_input','finalizing','unknown','succeeded','failed','interrupted')),
    agent_summary_utf8 bytea,
    publication_confirmed boolean NOT NULL,
    publication_confirmed_prefix boolean NOT NULL,
    publication_blocked boolean NOT NULL,
    publication_conflict boolean NOT NULL,
    publication_prepared boolean NOT NULL,
    session_stopped boolean NOT NULL,
    unsent_continuation boolean NOT NULL,
    workspace_identity_failed boolean NOT NULL,
    merger_uncommitted boolean NOT NULL,
    old_merger_preflight boolean NOT NULL,
    reviewer_action text CHECK(reviewer_action IN ('approve','approve_decision','rework')),
    CHECK(kind='agent' OR (NOT publication_confirmed AND NOT publication_blocked AND NOT publication_confirmed_prefix
        AND NOT publication_conflict AND NOT publication_prepared AND NOT session_stopped AND NOT unsent_continuation
        AND NOT workspace_identity_failed AND NOT merger_uncommitted AND NOT old_merger_preflight
        AND reviewer_action IS NULL)),
    CONSTRAINT command_results_variant CHECK(
        num_nonnulls(git_summary_utf8,git_succeeded,review_checkpoint,target_commit,candidate_commit,tree,image,
            test_exit_code,removal_container,removal_started_at,removal_daemon,removal_observed_ms,log_path,
            review_command,target_branch,previous_commit,integration_commit,error_utf8,checkpoint_commit,
            checkpoint_parent,checkpoint_tree,checkpoint_bundle_path,checkpoint_sha256,checkpoint_bytes,checkpoint_manifest_path,
            opencode_version,workspace_path,workspace_branch,workspace_base_commit,agent_session_id,agent_message_id,
            agent_phase,agent_summary_utf8)=CASE
                WHEN kind='target_git' THEN 2 WHEN kind='review' THEN 11 WHEN kind='integration' THEN 4
                WHEN kind IN ('review_error','checkpoint_error','workspace_error','ready','unsupported') THEN 1
                WHEN kind='checkpoint' THEN 7 WHEN kind='workspace' THEN 3 WHEN kind='agent' THEN 4 ELSE 0 END
        AND CASE
            WHEN kind='target_git' THEN git_summary_utf8 IS NOT NULL AND git_succeeded IS NOT NULL
            WHEN kind='review' THEN review_checkpoint IS NOT NULL AND target_commit IS NOT NULL AND candidate_commit IS NOT NULL
                AND tree IS NOT NULL AND image IS NOT NULL AND test_exit_code IS NOT NULL AND removal_container IS NOT NULL
                AND removal_started_at IS NOT NULL AND removal_daemon IS NOT NULL AND removal_observed_ms IS NOT NULL AND log_path IS NOT NULL
            WHEN kind='integration' THEN review_command IS NOT NULL AND target_branch IS NOT NULL AND previous_commit IS NOT NULL AND integration_commit IS NOT NULL
            WHEN kind IN ('review_error','checkpoint_error','workspace_error') THEN error_utf8 IS NOT NULL
            WHEN kind='checkpoint' THEN checkpoint_commit IS NOT NULL AND checkpoint_parent IS NOT NULL AND checkpoint_tree IS NOT NULL
                AND checkpoint_bundle_path IS NOT NULL AND checkpoint_sha256 IS NOT NULL AND checkpoint_bytes IS NOT NULL AND checkpoint_manifest_path IS NOT NULL
            WHEN kind IN ('ready','unsupported') THEN opencode_version IS NOT NULL
            WHEN kind='workspace' THEN workspace_path IS NOT NULL AND workspace_branch IS NOT NULL AND workspace_base_commit IS NOT NULL
            WHEN kind='agent' THEN agent_session_id IS NOT NULL AND agent_message_id IS NOT NULL AND agent_phase IS NOT NULL AND agent_summary_utf8 IS NOT NULL
            ELSE kind IN ('not_configured','unavailable') END)
);
CREATE INDEX commands_typed_agent_queue ON commands(runner_id,state,created_ms,id) WHERE kind='run_agent';
CREATE INDEX commands_typed_stream ON commands(stream_id,created_ms DESC,id DESC);
CREATE INDEX commands_typed_intent_key ON commands(intent_key,id) WHERE intent_key IS NOT NULL;
CREATE INDEX command_results_published ON command_results(command_id) WHERE kind='agent' AND publication_confirmed;
