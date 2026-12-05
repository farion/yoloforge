CREATE OR REPLACE VIEW archived_intents AS
SELECT t.id,t.project_id,t.revision,
       (execution.id IS NOT NULL OR link.ticket_id IS NOT NULL
            OR t.execution_command IS NOT NULL OR t.requested_session IS NOT NULL) AS has_context
FROM tickets t
LEFT JOIN stream_tickets link ON link.ticket_id=t.id
LEFT JOIN commands execution ON execution.id=COALESCE(
    (SELECT id FROM commands WHERE id=t.execution_command),
    (SELECT c.id FROM stream_memberships m JOIN commands c ON c.stream_id=m.stream_id
     WHERE m.ticket_id=t.id ORDER BY c.rowid DESC LIMIT 1))
LEFT JOIN command_agents ea ON ea.command_id=execution.id
LEFT JOIN command_progress ep ON ep.command_id=execution.id
LEFT JOIN command_results er ON er.command_id=execution.id
LEFT JOIN command_workspaces cw ON cw.command_id=execution.id
WHERE NOT EXISTS (SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
AND CASE
    WHEN t.status='cancelled' THEN true
    WHEN t.draft THEN false
    WHEN t.status='done' AND t.routing_note='Ergebnis im Factory-Stand bestätigt.' THEN false
    WHEN t.status='done' AND t.routing_note='Ergebnis im Ziel-main bestätigt.' THEN true
    WHEN t.status='done' AND execution.state='failed'
         AND ea.role='merger' THEN true
    WHEN t.status IN ('in_progress','blocked','validating','rework_queued') THEN false
    WHEN execution.id IS NULL THEN t.status='done'
    WHEN COALESCE(er.publication_conflict,false)
      OR COALESCE(er.publication_blocked,false) THEN false
    WHEN execution.state<>'succeeded' THEN false
    WHEN execution.kind='target_git' THEN COALESCE(er.git_succeeded,false)
         AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=execution.id
                        AND q.state<>'answered')
    WHEN execution.kind<>'run_agent' OR COALESCE(ea.read_only,false)
         OR COALESCE(ep.phase,er.agent_phase) IS DISTINCT FROM 'succeeded' THEN false
    WHEN cw.setup_runner IS NOT NULL
         AND NOT cw.git_present
         AND ea.command_id IS NOT NULL AND ea.role<>'direct'
         AND er.agent_summary_utf8 IS NOT NULL
         AND NOT (COALESCE(er.publication_confirmed,false)
             OR (t.status='done' AND COALESCE(er.publication_prepared,false))) THEN false
    ELSE NOT EXISTS (SELECT 1 FROM questions q WHERE q.command_id=execution.id
                     AND q.state<>'answered')
END;
