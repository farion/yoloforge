ALTER TABLE runner_identities ADD COLUMN no_intents boolean NOT NULL DEFAULT false;

-- Only assignments already active when the startup policy changes may drain.
-- The runner identity is derived from the stream, not duplicated here.
CREATE TABLE runner_intent_drains (
    stream_id text PRIMARY KEY REFERENCES streams(id) ON DELETE CASCADE
);
