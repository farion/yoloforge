-- Naming retries must not overwrite the routing decision used by execution.
CREATE TABLE IF NOT EXISTS task_title_runs (
    ticket_id TEXT COLLATE "C" PRIMARY KEY,
    data TEXT COLLATE "C" NOT NULL CHECK(data IS JSON)
);
INSERT INTO task_title_runs(ticket_id,data)
    SELECT ticket_id,data FROM task_routing
    WHERE ((data)::jsonb #>> ARRAY['input']) LIKE 'title-only:%'
    ON CONFLICT DO NOTHING;
DELETE FROM task_routing WHERE ((data)::jsonb #>> ARRAY['input']) LIKE 'title-only:%';
UPDATE factory_schema SET version=67;
