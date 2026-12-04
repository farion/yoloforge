-- Primary checkpoint inputs, including the formerly serialized context.
ALTER TABLE checkpoints DROP CONSTRAINT IF EXISTS checkpoints_data_check;
ALTER TABLE checkpoints ALTER COLUMN data DROP NOT NULL;
ALTER TABLE checkpoints
    ADD COLUMN committed_only boolean,
    ADD COLUMN origin_runner text COLLATE "C",
    ADD COLUMN origin_repository text,
    ADD COLUMN origin_path text,
    ADD COLUMN origin_base_branch text,
    ADD COLUMN project_id text COLLATE "C" REFERENCES projects(id),
    ADD COLUMN stream_id text COLLATE "C" REFERENCES streams(id),
    ADD COLUMN goal_utf8 bytea,
    ADD COLUMN branch text,
    ADD COLUMN predecessor_command text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN predecessor_commit text,
    ADD COLUMN predecessor_sha256 text,
    ADD COLUMN predecessor_bytes numeric(20,0) CHECK(predecessor_bytes BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN toolchain text,
    ADD COLUMN start_command text,
    ADD COLUMN test_command text,
    ADD COLUMN provider_id text,
    ADD COLUMN model_id text,
    ADD COLUMN context_tokenizer text CHECK(context_tokenizer IN ('cl100k_base','o200k_base','p50k_base')),
    ADD COLUMN knowledge_tokens numeric(20,0) CHECK(knowledge_tokens BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN knowledge_utf8 bytea,
    ADD COLUMN archives_may_be_incomplete boolean,
    ADD CONSTRAINT checkpoint_origin_complete CHECK(
        num_nonnulls(origin_runner,origin_repository,origin_path,origin_base_branch) IN (0,4)),
    ADD CONSTRAINT checkpoint_predecessor_complete CHECK(
        num_nonnulls(predecessor_command,predecessor_commit,predecessor_sha256,predecessor_bytes) IN (0,4)),
    ADD CONSTRAINT checkpoint_context_planning_complete CHECK(
        (context_tokenizer IS NULL)=(knowledge_tokens IS NULL));
CREATE TABLE checkpoint_source_commands (
    command_id text COLLATE "C" NOT NULL REFERENCES checkpoints(command_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    source_id text COLLATE "C" NOT NULL REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    PRIMARY KEY(command_id,position)
);
CREATE TABLE checkpoint_context_tickets (
    command_id text COLLATE "C" NOT NULL REFERENCES checkpoints(command_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    ticket_id text COLLATE "C" NOT NULL REFERENCES tickets(id) DEFERRABLE INITIALLY DEFERRED,
    PRIMARY KEY(command_id,position)
);
CREATE TABLE checkpoint_removal_proofs (
    command_id text COLLATE "C" NOT NULL REFERENCES checkpoints(command_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    container_id text NOT NULL,
    started_at text NOT NULL,
    daemon_id text NOT NULL,
    observed_ms numeric(20,0) NOT NULL CHECK(observed_ms BETWEEN 0 AND 18446744073709551615),
    PRIMARY KEY(command_id,position)
);
CREATE INDEX checkpoint_origins ON checkpoints(origin_runner,origin_repository,origin_base_branch,origin_path,command_id);
