CREATE OR REPLACE VIEW archived_intents AS
SELECT t.id,t.project_id,t.revision,
  (t.execution_command IS NOT NULL OR t.requested_session IS NOT NULL
   OR EXISTS(SELECT 1 FROM stream_tickets link WHERE link.ticket_id=t.id)) AS has_context
FROM tickets t
WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
  AND t.status IN ('cancelled','done','accepted','discussion_closed');

DROP INDEX IF EXISTS tickets_completion_recent;
