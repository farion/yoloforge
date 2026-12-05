-- Received RunnerCommand input package. `commands` stays the identity parent:
-- id, stream, runner, ownership epoch, kind and state are never copied here.
-- Every nested list is an ordered relation; there is no JSON or generic tree.

-- One immutable WorkspaceSpec version. This table deliberately has no foreign
-- key to commands: an input purge may clear the command binding while the
-- historical specification (and Workspace/Git execution references) survive.
-- spec_id is a canonical SHA-256 content address (workspace-spec/<hex>); the
-- diagnostic key at a call site never participates in identity.
CREATE TABLE IF NOT EXISTS workspace_specs (
    spec_id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    branch TEXT NOT NULL,
    base_branch TEXT NOT NULL,
    checkpoint_command TEXT,
    checkpoint_commit TEXT,
    checkpoint_sha256 TEXT,
    checkpoint_bytes TEXT CHECK(checkpoint_bytes IS NULL OR (
        length(checkpoint_bytes) BETWEEN 1 AND 20 AND checkpoint_bytes NOT GLOB '*[^0-9]*'
        AND (checkpoint_bytes='0' OR substr(checkpoint_bytes,1,1)<>'0')
        AND (length(checkpoint_bytes)<20 OR checkpoint_bytes<='18446744073709551615'))),
    setup_runner TEXT,
    setup_source TEXT,
    setup_path TEXT,
    setup_registration TEXT,
    harness_present INTEGER NOT NULL CHECK(harness_present IN (0,1)),
    harness_instructions_present INTEGER NOT NULL CHECK(harness_instructions_present IN (0,1)),
    harness_mcp_present INTEGER NOT NULL CHECK(harness_mcp_present IN (0,1)),
    harness_servers_present INTEGER NOT NULL CHECK(harness_servers_present IN (0,1)),
    git_present INTEGER NOT NULL CHECK(git_present IN (0,1)),
    git_resume INTEGER CHECK(git_resume IN (0,1)),
    git_commit INTEGER CHECK(git_commit IN (0,1)),
    git_commit_message TEXT,
    git_tag_kind TEXT CHECK(git_tag_kind IS NULL OR git_tag_kind IN ('named','patch','minor','major')),
    git_tag_name TEXT,
    git_push INTEGER CHECK(git_push IN (0,1)),
    git_remote TEXT,
    CHECK((checkpoint_command IS NULL)=(checkpoint_commit IS NULL)
        AND (checkpoint_command IS NULL)=(checkpoint_sha256 IS NULL)
        AND (checkpoint_command IS NULL)=(checkpoint_bytes IS NULL)),
    CHECK((setup_runner IS NULL)=(setup_source IS NULL)
        AND (setup_runner IS NULL)=(setup_path IS NULL)
        AND (setup_runner IS NULL)=(setup_registration IS NULL)),
    CHECK(harness_present=0 OR setup_runner IS NOT NULL),
    CHECK(harness_present=1 OR (harness_instructions_present=0
        AND harness_mcp_present=0 AND harness_servers_present=0)),
    CHECK(harness_servers_present<=harness_mcp_present),
    CHECK(git_present=0 OR (git_resume IS NOT NULL AND git_commit IS NOT NULL AND git_push IS NOT NULL)),
    CHECK(git_present=1 OR (git_resume IS NULL AND git_commit IS NULL AND git_commit_message IS NULL
        AND git_tag_kind IS NULL AND git_tag_name IS NULL AND git_push IS NULL AND git_remote IS NULL)),
    CHECK(git_tag_name IS NULL OR git_tag_kind='named')
);
CREATE INDEX IF NOT EXISTS workspace_specs_project ON workspace_specs(project_id,branch);

CREATE TABLE IF NOT EXISTS workspace_spec_harness_instructions (
    spec_id TEXT NOT NULL REFERENCES workspace_specs(spec_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    path TEXT NOT NULL,
    PRIMARY KEY(spec_id,position)
);

CREATE TABLE IF NOT EXISTS command_inputs (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    intent_key TEXT,
    created_unix_ms TEXT NOT NULL CHECK(
        length(created_unix_ms) BETWEEN 1 AND 20 AND created_unix_ms NOT GLOB '*[^0-9]*'
        AND (created_unix_ms='0' OR substr(created_unix_ms,1,1)<>'0')
        AND (length(created_unix_ms)<20 OR created_unix_ms<='18446744073709551615')),

    -- Nullable command binding. It may be cleared by an input purge; the
    -- workspace_specs row and any Workspace/Git execution references remain.
    workspace_spec_id TEXT REFERENCES workspace_specs(spec_id),

    agent_present INTEGER NOT NULL CHECK(agent_present IN (0,1)),
    agent_prompt TEXT,
    agent_user_prompt TEXT,
    agent_role TEXT,
    agent_read_only INTEGER CHECK(agent_read_only IN (0,1)),
    agent_factory_handoff INTEGER CHECK(agent_factory_handoff IN (0,1)),
    agent_discussion INTEGER CHECK(agent_discussion IN (0,1)),
    agent_manual_turn INTEGER CHECK(agent_manual_turn IN (0,1)),
    agent_defer_publication INTEGER CHECK(agent_defer_publication IN (0,1)),
    agent_repo_skills_selected INTEGER CHECK(agent_repo_skills_selected IN (0,1)),
    agent_review_of TEXT,
    agent_review_source TEXT,
    agent_continuation_root TEXT,
    agent_continuation_previous TEXT,
    agent_toolchain TEXT,
    agent_start_command TEXT,
    agent_test_command TEXT,
    agent_provider_id TEXT,
    agent_model_id TEXT,
    agent_context_tokenizer TEXT CHECK(agent_context_tokenizer IS NULL
        OR agent_context_tokenizer IN ('cl100k_base','o200k_base','p50k_base')),
    agent_context_knowledge_tokens TEXT CHECK(agent_context_knowledge_tokens IS NULL OR (
        length(agent_context_knowledge_tokens) BETWEEN 1 AND 20 AND agent_context_knowledge_tokens NOT GLOB '*[^0-9]*'
        AND (agent_context_knowledge_tokens='0' OR substr(agent_context_knowledge_tokens,1,1)<>'0')
        AND (length(agent_context_knowledge_tokens)<20 OR agent_context_knowledge_tokens<='18446744073709551615'))),

    progress_session_id TEXT,
    progress_message_id TEXT,
    progress_phase TEXT CHECK(progress_phase IS NULL OR progress_phase IN
        ('starting','running','waiting_input','finalizing','unknown','succeeded','failed','interrupted')),
    progress_summary TEXT,

    CHECK (
        (agent_present=0 AND agent_prompt IS NULL AND agent_user_prompt IS NULL AND agent_role IS NULL
            AND agent_read_only IS NULL AND agent_factory_handoff IS NULL AND agent_discussion IS NULL
            AND agent_manual_turn IS NULL AND agent_defer_publication IS NULL
            AND agent_repo_skills_selected IS NULL AND agent_review_of IS NULL AND agent_review_source IS NULL
            AND agent_continuation_root IS NULL AND agent_continuation_previous IS NULL
            AND agent_toolchain IS NULL AND agent_start_command IS NULL AND agent_test_command IS NULL
            AND agent_provider_id IS NULL AND agent_model_id IS NULL
            AND agent_context_tokenizer IS NULL AND agent_context_knowledge_tokens IS NULL)
        OR
        (agent_present=1 AND agent_prompt IS NOT NULL AND agent_role IS NOT NULL
            AND agent_read_only IS NOT NULL AND agent_factory_handoff IS NOT NULL
            AND agent_discussion IS NOT NULL AND agent_manual_turn IS NOT NULL
            AND agent_defer_publication IS NOT NULL AND agent_repo_skills_selected IS NOT NULL
            AND agent_toolchain IS NOT NULL AND agent_start_command IS NOT NULL
            AND agent_test_command IS NOT NULL AND agent_provider_id IS NOT NULL
            AND agent_model_id IS NOT NULL)
    ),
    CHECK((agent_continuation_root IS NULL)=(agent_continuation_previous IS NULL)),
    CHECK((agent_context_tokenizer IS NULL)=(agent_context_knowledge_tokens IS NULL)),
    CHECK (
        (progress_session_id IS NULL AND progress_message_id IS NULL
            AND progress_phase IS NULL AND progress_summary IS NULL)
        OR
        (progress_session_id IS NOT NULL AND progress_message_id IS NOT NULL
            AND progress_phase IS NOT NULL AND progress_summary IS NOT NULL)
    )
);
CREATE INDEX IF NOT EXISTS command_inputs_intent ON command_inputs(intent_key) WHERE intent_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS command_inputs_agent ON command_inputs(agent_role,agent_read_only,agent_defer_publication);
CREATE INDEX IF NOT EXISTS command_inputs_workspace ON command_inputs(workspace_spec_id);

CREATE TABLE IF NOT EXISTS command_agent_repo_skills (
    command_id TEXT NOT NULL REFERENCES command_inputs(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    skill_id TEXT NOT NULL,
    PRIMARY KEY(command_id,position)
);
CREATE TABLE IF NOT EXISTS command_agent_factory_skills (
    command_id TEXT NOT NULL REFERENCES command_inputs(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    skill_id TEXT NOT NULL,
    version INTEGER NOT NULL CHECK(version BETWEEN 0 AND 4294967295),
    PRIMARY KEY(command_id,position)
);
CREATE TABLE IF NOT EXISTS command_agent_local_mcps (
    command_id TEXT NOT NULL REFERENCES command_inputs(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    mcp_id TEXT NOT NULL,
    name TEXT NOT NULL,
    all_runners INTEGER NOT NULL CHECK(all_runners IN (0,1)),
    PRIMARY KEY(command_id,position)
);
CREATE TABLE IF NOT EXISTS command_agent_local_mcp_arguments (
    command_id TEXT NOT NULL,
    mcp_position INTEGER NOT NULL CHECK(mcp_position>=0),
    position INTEGER NOT NULL CHECK(position>=0),
    argument TEXT NOT NULL,
    PRIMARY KEY(command_id,mcp_position,position),
    FOREIGN KEY(command_id,mcp_position) REFERENCES command_agent_local_mcps(command_id,position) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS command_agent_local_mcp_runners (
    command_id TEXT NOT NULL,
    mcp_position INTEGER NOT NULL CHECK(mcp_position>=0),
    excluded INTEGER NOT NULL CHECK(excluded IN (0,1)),
    position INTEGER NOT NULL CHECK(position>=0),
    runner_id TEXT NOT NULL,
    PRIMARY KEY(command_id,mcp_position,excluded,position),
    FOREIGN KEY(command_id,mcp_position) REFERENCES command_agent_local_mcps(command_id,position) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS command_agent_remote_mcps (
    command_id TEXT NOT NULL REFERENCES command_inputs(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    mcp_id TEXT NOT NULL,
    name TEXT NOT NULL,
    revision TEXT NOT NULL CHECK(
        length(revision) BETWEEN 1 AND 20 AND revision NOT GLOB '*[^0-9]*'
        AND (revision='0' OR substr(revision,1,1)<>'0')
        AND (length(revision)<20 OR revision<='18446744073709551615')),
    PRIMARY KEY(command_id,position)
);
-- Encoded payload is never duplicated: original bytes plus the digest of the
-- exact received base64 text prove a lossless round-trip.
CREATE TABLE IF NOT EXISTS command_agent_attachments (
    command_id TEXT NOT NULL REFERENCES command_inputs(command_id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('file','image')),
    position INTEGER NOT NULL CHECK(position>=0),
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    data BLOB NOT NULL,
    encoded_sha256 TEXT NOT NULL,
    PRIMARY KEY(command_id,kind,position)
);
CREATE INDEX IF NOT EXISTS command_agent_attachments_command ON command_agent_attachments(command_id,kind);

-- Integrity guards only: no synchronization, projections or duplicate data.
CREATE TRIGGER IF NOT EXISTS command_agent_repo_skill_guard BEFORE INSERT ON command_agent_repo_skills
WHEN NOT EXISTS(SELECT 1 FROM command_inputs WHERE command_id=NEW.command_id
    AND agent_present=1 AND agent_repo_skills_selected=1)
BEGIN SELECT RAISE(ABORT,'Repository skill without a received selection'); END;
CREATE TRIGGER IF NOT EXISTS command_agent_factory_skill_guard BEFORE INSERT ON command_agent_factory_skills
WHEN NOT EXISTS(SELECT 1 FROM command_inputs WHERE command_id=NEW.command_id AND agent_present=1)
BEGIN SELECT RAISE(ABORT,'Agent detail without a received agent specification'); END;
CREATE TRIGGER IF NOT EXISTS command_agent_local_mcp_guard BEFORE INSERT ON command_agent_local_mcps
WHEN NOT EXISTS(SELECT 1 FROM command_inputs WHERE command_id=NEW.command_id AND agent_present=1)
BEGIN SELECT RAISE(ABORT,'Agent detail without a received agent specification'); END;
CREATE TRIGGER IF NOT EXISTS command_agent_remote_mcp_guard BEFORE INSERT ON command_agent_remote_mcps
WHEN NOT EXISTS(SELECT 1 FROM command_inputs WHERE command_id=NEW.command_id AND agent_present=1)
BEGIN SELECT RAISE(ABORT,'Agent detail without a received agent specification'); END;
CREATE TRIGGER IF NOT EXISTS command_agent_attachment_guard BEFORE INSERT ON command_agent_attachments
WHEN NOT EXISTS(SELECT 1 FROM command_inputs WHERE command_id=NEW.command_id AND agent_present=1)
BEGIN SELECT RAISE(ABORT,'Agent attachment without a received agent specification'); END;
CREATE TRIGGER IF NOT EXISTS workspace_harness_instruction_guard BEFORE INSERT ON workspace_spec_harness_instructions
WHEN NOT EXISTS(SELECT 1 FROM workspace_specs WHERE spec_id=NEW.spec_id AND harness_instructions_present=1)
BEGIN SELECT RAISE(ABORT,'Harness instruction without a received instruction list'); END;
