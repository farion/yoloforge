-- Ordinary indexes on typed relational columns, plus removal of all legacy
-- JSON helper functions. Zero JSON/JSONB columns, views, functions or triggers.
CREATE INDEX IF NOT EXISTS commands_metadata_agents ON commands(stream_id,rowid DESC)
    WHERE kind='run_agent';
CREATE INDEX IF NOT EXISTS tickets_list_drafts ON tickets(project_id,created_ms DESC,id DESC)
    WHERE draft;
CREATE INDEX IF NOT EXISTS streams_project_id_page ON streams(project_id,id DESC);
CREATE INDEX IF NOT EXISTS commands_stream_id_page ON commands(stream_id,id DESC);
CREATE INDEX IF NOT EXISTS questions_command_id_page ON questions(command_id,id DESC);
CREATE INDEX IF NOT EXISTS tickets_project_id_page ON tickets(project_id,id DESC);
CREATE INDEX IF NOT EXISTS projects_active_id_page ON projects(id DESC) WHERE NOT deleted;

DROP FUNCTION IF EXISTS factory_command_metadata(jsonb);
DROP FUNCTION IF EXISTS factory_event_metadata(jsonb);
DROP FUNCTION IF EXISTS factory_scope_ids(jsonb);
DROP FUNCTION IF EXISTS factory_defer_inputs(jsonb);
DROP FUNCTION IF EXISTS factory_input_hashes(jsonb);
DROP FUNCTION IF EXISTS factory_safe_jsonb(text);
DROP FUNCTION IF EXISTS factory_archive_metadata(jsonb);
DROP FUNCTION IF EXISTS factory_excerpt_metadata(jsonb);
DROP FUNCTION IF EXISTS factory_archive_excerpt(text);

UPDATE factory_schema SET version=71;
