-- Update the existing archive view to use relational stream membership. Its
-- ticket/command/question document paths are still pending their own conversion.
CREATE OR REPLACE VIEW archived_intents AS
SELECT t.id, t.project_id, t.revision,
       (execution.id IS NOT NULL OR link.ticket_id IS NOT NULL
            OR t.archive_metadata->>'execution_command' IS NOT NULL
            OR t.archive_metadata->>'requested_session' IS NOT NULL) AS has_context
FROM tickets t
LEFT JOIN stream_tickets link ON link.ticket_id=t.id
LEFT JOIN commands execution ON execution.id=COALESCE(
    (SELECT id FROM commands WHERE id=t.archive_metadata->>'execution_command'),
    (SELECT c.id FROM stream_memberships m JOIN commands c ON c.stream_id=m.stream_id
     WHERE m.ticket_id=t.id ORDER BY c.rowid DESC LIMIT 1))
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
