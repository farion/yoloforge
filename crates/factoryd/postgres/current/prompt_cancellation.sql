-- A stop may reach the Factory before the corresponding prompt admission.
-- Keep that request identity under its chat owner, without inventing a command.
CREATE TABLE direct_prompt_cancellations (
    direct_id TEXT NOT NULL REFERENCES directs(id) ON DELETE CASCADE,
    prompt_request_id TEXT NOT NULL,
    PRIMARY KEY (direct_id, prompt_request_id)
);

CREATE TABLE session_cancelled_initial_prompts (
    command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE
);

CREATE TABLE cancelled_prompts_without_session (
    command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE
);
