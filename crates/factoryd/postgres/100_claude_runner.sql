ALTER TABLE factory_model_settings ADD COLUMN claude_runner_id text REFERENCES runner_identities(id);
-- Preserve the access and its role selections; stop offering manually entered IDs.
DELETE FROM factory_model_access_models WHERE access_id = 'claude-agent';

CREATE TABLE claude_runner_catalogs (
    runner_id text PRIMARY KEY REFERENCES runner_identities(id),
    verified_ms bigint NOT NULL CHECK (verified_ms >= 0)
);

CREATE TABLE claude_runner_models (
    runner_id text NOT NULL REFERENCES claude_runner_catalogs(runner_id) ON DELETE CASCADE,
    model_id text NOT NULL CHECK (char_length(model_id) BETWEEN 1 AND 200),
    PRIMARY KEY (runner_id, model_id)
);
