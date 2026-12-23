-- Input bytes live only in the existing durable inbox. This table owns Intent
-- provenance and execution receipts, never a second copy of the requirement.
ALTER TABLE session_prompt_queue ALTER COLUMN command_id DROP NOT NULL;
CREATE TABLE intent_inputs (
    sequence bigint PRIMARY KEY REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE,
    ticket_id text COLLATE "C" NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    accepted_ms bigint NOT NULL,
    delivered_ms bigint,
    processed_ms bigint,
    CHECK(processed_ms IS NULL OR delivered_ms IS NOT NULL)
);
CREATE INDEX intent_inputs_ticket ON intent_inputs(ticket_id,sequence);
-- Recovery can consume an input originally assigned to an interrupted command.
-- Preserve its original inbox/provenance, and record the actual consuming run.
CREATE TABLE intent_input_runs (
    sequence bigint NOT NULL REFERENCES intent_inputs(sequence) ON DELETE CASCADE,
    command_id text COLLATE "C" NOT NULL REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    initial_input boolean NOT NULL,
    PRIMARY KEY(sequence,command_id)
);
CREATE INDEX intent_input_runs_command ON intent_input_runs(command_id,sequence);
