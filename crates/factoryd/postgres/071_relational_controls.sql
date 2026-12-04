-- Optional proof/retry attributes are typed column groups, not opaque payloads.
ALTER TABLE controls
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT controls_data_check,
    ADD COLUMN request_id text COLLATE "C",
    ADD COLUMN command_id text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN action text CHECK(action IN ('pause','resume')),
    ADD COLUMN state text CHECK(state IN ('requested','held_before_execution','interrupt_unverified',
        'session_interrupted','frozen','resume_requested','released')),
    ADD COLUMN summary text,
    ADD COLUMN previous_status text CHECK(previous_status IN ('idle','queued','running','waiting_input',
        'pausing','paused','blocked','review','completed','failed')),
    ADD COLUMN proof_container_id text,
    ADD COLUMN proof_started_at text,
    ADD COLUMN proof_frozen boolean,
    ADD COLUMN proof_observed_ms numeric(20,0) CHECK(proof_observed_ms BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN retry_previous_request text COLLATE "C",
    ADD COLUMN retry_reason text,
    ADD CONSTRAINT controls_proof_group CHECK(
        (proof_container_id IS NULL AND proof_started_at IS NULL AND proof_frozen IS NULL AND proof_observed_ms IS NULL)
        OR (proof_container_id IS NOT NULL AND proof_started_at IS NOT NULL AND proof_frozen IS NOT NULL AND proof_observed_ms IS NOT NULL)),
    ADD CONSTRAINT controls_retry_group CHECK(
        (retry_previous_request IS NULL AND retry_reason IS NULL)
        OR (retry_previous_request IS NOT NULL AND retry_reason IS NOT NULL));
CREATE INDEX controls_command ON controls(command_id) WHERE command_id IS NOT NULL;
