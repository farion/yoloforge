-- Current ordered checkpoint context.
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
