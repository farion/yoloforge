-- Primary termination records, pinned binding snapshots and result evidence.
-- Registered only with the completed central Command conversion.
ALTER TABLE runtime_terminations DROP CONSTRAINT IF EXISTS runtime_terminations_data_check;
ALTER TABLE runtime_terminations ALTER COLUMN data DROP NOT NULL;
ALTER TABLE runtime_terminations
    ADD COLUMN request_id text COLLATE "C",
    ADD COLUMN runner_id text COLLATE "C",
    ADD COLUMN ownership_epoch numeric(20,0) CHECK(ownership_epoch BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN container_id text,
    ADD COLUMN started_at text,
    ADD COLUMN previous_request text COLLATE "C",
    ADD COLUMN reason_utf8 bytea,
    ADD COLUMN summary_utf8 bytea,
    ADD COLUMN automatic_failover boolean,
    ADD COLUMN archive_may_be_incomplete boolean,
    ADD COLUMN proof_container text,
    ADD COLUMN proof_started_at text,
    ADD COLUMN proof_daemon text,
    ADD COLUMN proof_observed_ms numeric(20,0) CHECK(proof_observed_ms BETWEEN 0 AND 18446744073709551615),
    ADD CONSTRAINT runtime_termination_proof CHECK(
        num_nonnulls(proof_container,proof_started_at,proof_daemon,proof_observed_ms) IN (0,4)),
    ADD CONSTRAINT runtime_termination_state CHECK(state IN ('requested','unknown','stopped'));
CREATE TABLE runtime_termination_bindings (
    termination_command_id text COLLATE "C" PRIMARY KEY REFERENCES runtime_terminations(command_id) ON DELETE CASCADE,
    command_id text COLLATE "C" NOT NULL,
    stream_id text COLLATE "C" NOT NULL,
    runner_id text COLLATE "C" NOT NULL,
    ownership_epoch numeric(20,0) NOT NULL CHECK(ownership_epoch BETWEEN 0 AND 18446744073709551615),
    container_id text NOT NULL,
    started_at text NOT NULL,
    daemon_id text NOT NULL,
    endpoint text NOT NULL,
    workspace text NOT NULL
);
CREATE TABLE runtime_termination_results (LIKE command_results INCLUDING CONSTRAINTS);
ALTER TABLE runtime_termination_results
    ADD PRIMARY KEY(command_id),
    ADD FOREIGN KEY(command_id) REFERENCES runtime_terminations(command_id) ON DELETE CASCADE,
    ADD FOREIGN KEY(review_checkpoint) REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    ADD FOREIGN KEY(review_command) REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED;
CREATE INDEX runtime_termination_runner_state ON runtime_terminations(runner_id,state,command_id);
