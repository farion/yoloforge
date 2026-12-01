-- Non-agent commands also participate in latest-command checks.
CREATE INDEX IF NOT EXISTS commands_stream_order ON commands(stream_id,rowid DESC);

CREATE FUNCTION factory_excerpt_metadata(document jsonb) RETURNS jsonb
LANGUAGE plpgsql IMMUTABLE STRICT PARALLEL SAFE AS $$
BEGIN
    RETURN jsonb_build_object(
        'session_id', document->'session_id',
        'session_title', document->'session_title',
        'captured_unix_ms', document->'captured_unix_ms');
END
$$;
-- Generated metadata follows inserts and updates transactionally and preserves
-- the original JSON. No synchronization or invalidation job is needed.
ALTER TABLE excerpts ADD COLUMN snapshot_metadata JSONB
    GENERATED ALWAYS AS (factory_excerpt_metadata(data::jsonb)) STORED;
ANALYZE excerpts;
ANALYZE commands;
UPDATE factory_schema SET version=64;
