CREATE INDEX IF NOT EXISTS commands_memory_candidates ON commands(stream_id,rowid)
    WHERE state='succeeded' AND (data::jsonb #>> ARRAY['kind'])='run_agent'
        AND COALESCE((data::jsonb #>> ARRAY['agent_spec','read_only'])::boolean::integer,0)=0;
ANALYZE commands;
UPDATE factory_schema SET version=65;
