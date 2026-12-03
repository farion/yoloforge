CREATE FUNCTION factory_archive_excerpt(value text) RETURNS text
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT CASE WHEN char_length(value)>480 THEN left(value,479)||'…' ELSE value END
$$;

-- Embedded clusters are initialized with locale C. Prefer Unicode casing
-- without changing the database collation (IDs and cursor order stay bytewise).
DO $$ BEGIN
    IF EXISTS (SELECT 1 FROM pg_catalog.pg_collation WHERE collname='und-x-icu' AND collprovider='i') THEN
        CREATE FUNCTION factory_archive_lower(text) RETURNS text
            LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
            AS 'SELECT lower($1 COLLATE pg_catalog."und-x-icu")';
    ELSE
        CREATE FUNCTION factory_archive_lower(text) RETURNS text
            LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE
            AS 'SELECT lower(translate($1, ''ÄÖÜẞ'', ''äöüß'') COLLATE "default")';
    END IF;
END $$;

-- Keep the hot snapshot path from repeatedly detoasting archived prompts and
-- attachments just to read status, identity and the session/inbox caption.
CREATE FUNCTION factory_archive_metadata(doc jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT jsonb_strip_nulls(jsonb_build_object(
        'id', doc->'id', 'project_id', doc->'project_id', 'revision', doc->'revision',
        'key', doc->'key', 'draft', doc->'draft', 'status', doc->'status',
        'title', factory_archive_excerpt(doc->>'title'),
        'intent_title', factory_archive_excerpt(doc->>'intent_title'),
        'prompt', factory_archive_excerpt(doc->>'prompt'),
        'description', factory_archive_excerpt(doc->>'description'),
        'execution_command', doc->'execution_command', 'requested_session', doc->'requested_session',
        'session_prompt_request', doc->'session_prompt_request',
        'routing_note', factory_archive_excerpt(doc->>'routing_note'),
        'created_unix_ms', doc->'created_unix_ms', 'updated_unix_ms', doc->'updated_unix_ms',
        'priority', doc->'priority', 'acceptance_criteria', '',
        'attachment_count', COALESCE(jsonb_array_length(doc->'images'),0)
                          + COALESCE(jsonb_array_length(doc->'files'),0)))
$$;
ALTER TABLE tickets ADD COLUMN archive_metadata jsonb
    GENERATED ALWAYS AS (factory_archive_metadata(data::jsonb)) STORED;
CREATE INDEX tickets_archive_order ON tickets
    (project_id, ((archive_metadata->>'created_unix_ms')::bigint) DESC, id DESC);
CREATE INDEX streams_archive_ticket_ids ON streams USING gin ((data::jsonb->'ticket_ids'));

-- Match the desktop task bucket. In particular, agent success is not enough
-- when publication is unresolved or a question is still open.
CREATE VIEW archived_intents AS
SELECT t.id, t.project_id, t.revision,
       (execution.id IS NOT NULL OR link.ticket_id IS NOT NULL
           OR t.archive_metadata->>'execution_command' IS NOT NULL
           OR t.archive_metadata->>'requested_session' IS NOT NULL) AS has_context
FROM tickets t
LEFT JOIN stream_tickets link ON link.ticket_id=t.id
LEFT JOIN commands execution ON execution.id=COALESCE(
    (SELECT id FROM commands WHERE id=t.archive_metadata->>'execution_command'),
    -- Older assignments and reallocated Intents can still be recorded in
    -- historical streams after the current stream_tickets link was removed.
    (SELECT c.id FROM streams s JOIN commands c ON c.stream_id=s.id
     WHERE (s.data::jsonb->'ticket_ids') ? t.id ORDER BY c.rowid DESC LIMIT 1))
CROSS JOIN LATERAL (SELECT execution.data::jsonb AS doc OFFSET 0) run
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
         AND NOT EXISTS (SELECT 1 FROM questions q WHERE q.command_id=execution.id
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

UPDATE factory_schema SET version=68;
