CREATE TABLE scheduler_policy_runners(
    project_id text COLLATE "C" NOT NULL REFERENCES scheduler_policies(project_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0), runner_id text COLLATE "C" NOT NULL, PRIMARY KEY(project_id,position)
);
CREATE INDEX scheduler_policy_runners_runner ON scheduler_policy_runners(runner_id,project_id);
CREATE TABLE excerpt_messages(
    command_id text COLLATE "C" NOT NULL REFERENCES excerpts(command_id) ON DELETE CASCADE,
    position smallint NOT NULL CHECK(position BETWEEN 0 AND 31), message_id text COLLATE "C" NOT NULL,
    kind text NOT NULL, content_utf8 bytea NOT NULL CHECK(octet_length(content_utf8)<=8192),
    truncated boolean NOT NULL, PRIMARY KEY(command_id,position), UNIQUE(command_id,message_id)
);
CREATE TABLE intent_inputs(
    sequence bigint PRIMARY KEY REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE,
    ticket_id text COLLATE "C" NOT NULL REFERENCES tickets(id) ON DELETE CASCADE, accepted_ms bigint NOT NULL,
    delivered_ms bigint, processed_ms bigint, CHECK(processed_ms IS NULL OR delivered_ms IS NOT NULL)
);
CREATE INDEX intent_inputs_ticket ON intent_inputs(ticket_id,sequence);
CREATE TABLE intent_input_runs(
    sequence bigint NOT NULL REFERENCES intent_inputs(sequence) ON DELETE CASCADE,
    command_id text COLLATE "C" NOT NULL REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    initial_input boolean NOT NULL, PRIMARY KEY(sequence,command_id)
);
CREATE INDEX intent_input_runs_command ON intent_input_runs(command_id,sequence);
