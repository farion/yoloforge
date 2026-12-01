-- Avoid correlated full scans while the scheduler holds the writer lease.
-- IF NOT EXISTS also accepts the online indexes installed on rs9tm.
CREATE INDEX IF NOT EXISTS commands_agent_stream_order
    ON commands(stream_id,rowid DESC)
    WHERE (data::jsonb #>> ARRAY['kind'])='run_agent';
CREATE INDEX IF NOT EXISTS supervisor_target_order
    ON supervisor_evaluations(target_command_id,rowid DESC);
UPDATE factory_schema SET version=62;
