-- Archive/progress notifications are not new ownership relationships. Keep
-- historical owners, attachment hashes and the first accepted-session evidence
-- as inputs, without fencing every deletion on every streamed character.
CREATE OR REPLACE FUNCTION factory_purge_event() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text; attachment_input boolean;
BEGIN
    IF NEW.kind IN ('statistics.updated','desktop.aggregates','attachments.purge_blocked')
        OR NEW.kind LIKE 'runner.%' OR NEW.kind LIKE 'models.%' OR NEW.kind='project.sync'
        THEN RETURN NEW; END IF;
    attachment_input:=NEW.has_attachment OR OLD.has_attachment
        OR EXISTS(SELECT 1 FROM event_input_hashes WHERE sequence=NEW.sequence);
    IF NOT attachment_input
        AND (OLD.project_id,OLD.ticket_id,OLD.command_id,OLD.source_command_id,
        OLD.requested_session_id,OLD.entity_key,OLD.entity_state,OLD.has_attachment)
        IS NOT DISTINCT FROM
        (NEW.project_id,NEW.ticket_id,NEW.command_id,NEW.source_command_id,
        NEW.requested_session_id,NEW.entity_key,NEW.entity_state,NEW.has_attachment)
        THEN RETURN NEW; END IF;
    IF (attachment_input
        OR (NEW.ticket_id=NEW.aggregate_id AND NEW.project_id IS NOT NULL
            AND EXISTS(SELECT 1 FROM tickets WHERE id=NEW.ticket_id))
        OR (OLD.ticket_id=OLD.aggregate_id AND OLD.project_id IS NOT NULL
            AND EXISTS(SELECT 1 FROM tickets WHERE id=OLD.ticket_id))
        OR COALESCE(NEW.source_command_id,OLD.source_command_id) IS NOT NULL
        OR (NEW.entity_state='accepted' AND NOT EXISTS(
            SELECT 1 FROM events e WHERE e.aggregate_id=NEW.aggregate_id
                AND e.entity_state='accepted' AND e.sequence<NEW.sequence))) IS NOT TRUE
        THEN RETURN NEW; END IF;
    project:=COALESCE(NEW.project_id,OLD.project_id);
    IF project IS NULL THEN
        SELECT t.project_id INTO project FROM tickets t WHERE t.id=COALESCE(NEW.ticket_id,OLD.ticket_id,NEW.aggregate_id);
    END IF;
    IF project IS NULL THEN
        SELECT s.project_id INTO project FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.id=COALESCE(NEW.command_id,OLD.command_id,NEW.aggregate_id);
    END IF;
    PERFORM factory_purge_dirty(project);
    RETURN NEW;
END $$;

-- Event metadata is populated by write_event_metadata after the header INSERT
-- and attachment hashes. Observe that complete relational write, not its empty
-- placeholder header; archive notifications leave these columns unchanged.
DROP TRIGGER IF EXISTS purge_input_events ON events;
CREATE TRIGGER purge_input_events AFTER UPDATE OF project_id,ticket_id,command_id,
    source_command_id,requested_session_id,entity_key,entity_state,has_attachment ON events
    FOR EACH ROW EXECUTE FUNCTION factory_purge_event();
