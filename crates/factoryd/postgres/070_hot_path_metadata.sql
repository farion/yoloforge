-- Parse large bodies once on writes, never on every presence/scheduler tick.
-- Original TEXT records remain byte-for-byte unchanged, including native NULs.
CREATE OR REPLACE FUNCTION factory_safe_jsonb(value text) RETURNS jsonb
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT regexp_replace(value, '(?<!\\)((?:\\\\)*)\\u0000', '\1\\ufffd', 'g')::jsonb
$$;

CREATE OR REPLACE FUNCTION factory_input_hashes(doc jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT COALESCE(jsonb_agg(DISTINCT encode(sha256(convert_to(item->>'data','UTF8')),'hex')), '[]'::jsonb)
    FROM jsonb_array_elements(
        COALESCE(doc->'files','[]'::jsonb) || COALESCE(doc->'images','[]'::jsonb)
        || COALESCE(doc#>'{agent_spec,files}','[]'::jsonb)
        || COALESCE(doc#>'{agent_spec,images}','[]'::jsonb)) item
    WHERE jsonb_typeof(item->'data')='string'
$$;

CREATE OR REPLACE FUNCTION factory_defer_inputs(doc jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT jsonb_set(jsonb_set(doc, '{images}', COALESCE((
        SELECT jsonb_agg(item || '{"data":""}'::jsonb ORDER BY pos)
        FROM jsonb_array_elements(doc->'images') WITH ORDINALITY a(item,pos)), '[]'::jsonb)),
        '{files}', COALESCE((
        SELECT jsonb_agg(item || '{"data":""}'::jsonb ORDER BY pos)
        FROM jsonb_array_elements(doc->'files') WITH ORDINALITY a(item,pos)), '[]'::jsonb))
$$;

CREATE OR REPLACE FUNCTION factory_command_metadata(doc jsonb) RETURNS jsonb
LANGUAGE plpgsql IMMUTABLE STRICT PARALLEL SAFE AS $$
DECLARE spec jsonb;
BEGIN
    IF jsonb_typeof(doc->'agent_spec')='object' THEN
        spec := doc->'agent_spec';
        IF jsonb_typeof(spec->'prompt')='string' THEN
            spec := jsonb_set(spec, '{prompt}', to_jsonb(factory_archive_excerpt(spec->>'prompt')));
        END IF;
        spec := factory_defer_inputs(spec);
        doc := jsonb_set(doc,'{agent_spec}',spec);
    END IF;
    RETURN doc;
END
$$;

CREATE OR REPLACE FUNCTION factory_event_metadata(doc jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT jsonb_build_object(
        'id',doc->'id','project_id',doc->'project_id','key',doc->'key',
        'execution_command',doc->'execution_command','requested_session',doc->'requested_session',
        'state',doc->'state','_input_hashes',factory_input_hashes(doc))
$$;

CREATE OR REPLACE FUNCTION factory_scope_ids(doc jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT COALESCE(jsonb_agg(DISTINCT value),'[]'::jsonb)
    FROM jsonb_path_query(doc,
        '$.**.keyvalue() ? (@.key == "id" || @.key == "ticket_id" || @.key == "command_id" || @.key == "root_command_id").value',
        '{}'::jsonb,true) value
    WHERE jsonb_typeof(value)='string'
$$;

ALTER TABLE commands ADD COLUMN IF NOT EXISTS desktop_metadata jsonb
    GENERATED ALWAYS AS (factory_command_metadata(factory_safe_jsonb(data))) STORED,
    ADD COLUMN IF NOT EXISTS input_hashes jsonb
    GENERATED ALWAYS AS (factory_input_hashes(factory_safe_jsonb(data))) STORED;
ALTER TABLE tickets ADD COLUMN IF NOT EXISTS desktop_metadata jsonb
    GENERATED ALWAYS AS (factory_defer_inputs(factory_safe_jsonb(data))) STORED,
    ADD COLUMN IF NOT EXISTS input_hashes jsonb
    GENERATED ALWAYS AS (factory_input_hashes(factory_safe_jsonb(data))) STORED;
ALTER TABLE events ADD COLUMN IF NOT EXISTS snapshot_metadata jsonb
    GENERATED ALWAYS AS (factory_event_metadata(factory_safe_jsonb(payload))) STORED;
ALTER TABLE requests ADD COLUMN IF NOT EXISTS scope_ids jsonb
    GENERATED ALWAYS AS (factory_scope_ids(factory_safe_jsonb(response))) STORED;
CREATE INDEX IF NOT EXISTS commands_input_hashes ON commands USING gin(input_hashes);
CREATE INDEX IF NOT EXISTS requests_scope_ids ON requests USING gin(scope_ids);
CREATE INDEX IF NOT EXISTS events_failed_command_metadata ON events(aggregate_id,created_unix_ms)
    WHERE kind='command.updated' AND snapshot_metadata->>'state'='failed';
ALTER TABLE input_purges ADD COLUMN IF NOT EXISTS cleanup_cursor text;

CREATE OR REPLACE VIEW archived_intents AS
SELECT t.id, t.project_id, t.revision,
       (execution.id IS NOT NULL OR link.ticket_id IS NOT NULL
           OR t.archive_metadata->>'execution_command' IS NOT NULL
           OR t.archive_metadata->>'requested_session' IS NOT NULL) AS has_context
FROM tickets t
LEFT JOIN stream_tickets link ON link.ticket_id=t.id
LEFT JOIN commands execution ON execution.id=COALESCE(
    (SELECT id FROM commands WHERE id=t.archive_metadata->>'execution_command'),
    (SELECT c.id FROM streams s JOIN commands c ON c.stream_id=s.id
     WHERE (s.data::jsonb->'ticket_ids') ? t.id ORDER BY c.rowid DESC LIMIT 1))
CROSS JOIN LATERAL (SELECT execution.desktop_metadata AS doc OFFSET 0) run
CROSS JOIN LATERAL (SELECT COALESCE(run.doc#>>'{result,agent,summary}', '') AS summary OFFSET 0) result
WHERE NOT EXISTS (SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
AND CASE
    WHEN t.archive_metadata->>'status'='cancelled' THEN true
    WHEN COALESCE((t.archive_metadata->>'draft')::boolean,false) THEN false
    WHEN t.archive_metadata->>'status'='done' AND execution.state='failed'
         AND run.doc#>>'{agent_spec,role}'='merger' THEN true
    WHEN t.archive_metadata->>'status' IN ('blocked','validating','rework_queued') THEN false
    WHEN execution.id IS NULL THEN t.archive_metadata->>'status'='done'
    WHEN starts_with(result.summary,'[yoloforge:publication-conflict]')
      OR starts_with(result.summary,'[yoloforge:publication-blocked]')
      OR result.summary ~ '(?n)^Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:' THEN false
    WHEN execution.state<>'succeeded' THEN false
    WHEN run.doc->>'kind'='target_git' THEN run.doc#>>'{result,git_succeeded}'='true'
         AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=execution.id
                        AND q.data::jsonb->>'state'<>'answered')
    WHEN run.doc->>'kind'<>'run_agent' OR COALESCE((run.doc#>>'{agent_spec,read_only}')::boolean,false)
         OR COALESCE(run.doc#>>'{agent_progress,phase}',run.doc#>>'{result,agent,phase}') IS DISTINCT FROM 'succeeded' THEN false
    WHEN jsonb_typeof(run.doc#>'{workspace_spec,setup}')='object'
         AND run.doc#>>'{workspace_spec,target_git}' IS NULL
         AND jsonb_typeof(run.doc->'agent_spec')='object' AND run.doc#>>'{agent_spec,role}'<>'direct'
         AND run.doc#>>'{result,agent,summary}' IS NOT NULL
         AND NOT (starts_with(result.summary,'[yoloforge:publication-confirmed]')
             OR (strpos(result.summary,E'\n\n')>0 AND starts_with(regexp_replace(result.summary,E'^.*\n\n','','s'),
                 'Ergebnis automatisch im Projektordner bereitgestellt: '))
             OR (t.archive_metadata->>'status'='done' AND starts_with(result.summary,'[yoloforge:publication-prepared]'))) THEN false
    ELSE NOT EXISTS (SELECT 1 FROM questions q WHERE q.command_id=execution.id
                     AND q.data::jsonb->>'state'<>'answered')
END;
ANALYZE commands;
ANALYZE events;
ANALYZE requests;
UPDATE factory_schema SET version=70;
