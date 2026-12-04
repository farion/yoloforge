-- Historical event source is immutable: never infer it from today's command owner.
ALTER TABLE events ADD COLUMN IF NOT EXISTS runner_id text COLLATE "C";
-- One-time migration of the exact top-level scalar, without loading event bodies.
UPDATE events e SET runner_id=convert_from(n.text_utf8,'UTF8')
FROM event_nodes n WHERE n.sequence=e.sequence AND n.parent_id=0
    AND n.key_utf8=convert_to('runner_id','UTF8') AND n.value_kind='text';

CREATE INDEX input_purges_ready ON input_purges(checked_ms,rowid) WHERE complete=0;
CREATE INDEX input_purge_jobs_unfinished ON input_purge_jobs(ticket_id) WHERE complete=0;
CREATE INDEX tickets_execution_owner ON tickets(project_id,execution_command)
    WHERE execution_command IS NOT NULL;
CREATE INDEX tickets_requested_session_owner ON tickets(project_id,requested_session)
    WHERE requested_session IS NOT NULL;
CREATE INDEX events_ticket_command_owner ON events(command_id,ticket_id)
    WHERE ticket_id=aggregate_id;
CREATE INDEX events_ticket_session_owner ON events(requested_session_id,ticket_id)
    WHERE ticket_id=aggregate_id;
CREATE INDEX events_attachment_cleanup ON events(aggregate_id,sequence) WHERE has_attachment;
CREATE INDEX questions_attachment_cleanup ON questions(command_id,rowid) WHERE has_attachment;
CREATE INDEX archive_attachment_cleanup ON archive_messages(command_id,sequence) WHERE has_inline_attachment;

UPDATE factory_schema SET version=72;
