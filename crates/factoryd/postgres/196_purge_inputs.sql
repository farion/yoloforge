-- The outbox revision only acknowledges a notification. A preparation
-- snapshot competes with changes to its own sources, never with that outbox.
ALTER TABLE input_purges ADD COLUMN input_version bigint NOT NULL DEFAULT 0;
CREATE INDEX purge_preparations ON input_purges(ticket_id) WHERE complete=0 AND prepared=0;
CREATE INDEX purge_hash_owners ON event_input_hashes(digest,sequence);
CREATE INDEX purge_attachment_owners ON ticket_attachments(encoded_sha256,ticket_id);
CREATE INDEX purge_pending_jobs ON input_purge_jobs(ticket_id) WHERE complete=0;

CREATE OR REPLACE FUNCTION factory_background_purge() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='input_purge_jobs' THEN
        IF TG_OP='INSERT' OR OLD.complete=NEW.complete OR NEW.complete=0 THEN RETURN NEW; END IF;
    ELSIF NEW.complete<>0 OR (NEW.prepared=0 AND NEW.checked_ms<>0) THEN
        RETURN NEW;
    ELSIF TG_OP='UPDATE' AND NEW.prepared=OLD.prepared AND OLD.checked_ms=NEW.checked_ms THEN
        RETURN NEW;
    END IF;
    IF NOT EXISTS(SELECT 1 FROM input_purge_jobs WHERE ticket_id=NEW.ticket_id AND complete=0) THEN
        PERFORM factory_background_enqueue('purges',t.project_id) FROM tickets t WHERE t.id=NEW.ticket_id;
    END IF;
    RETURN NEW;
END $$;

-- Follow the inverse of expand_scope, including continuation siblings and
-- supervisor targets. Start at the changed endpoint, not all project history.
CREATE FUNCTION factory_purge_touch(owner_id text, endpoints text[], hashes text[] DEFAULT '{}',
    old_key text DEFAULT NULL, old_project text DEFAULT NULL) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS(SELECT 1 FROM input_purges WHERE complete=0 AND prepared=0) THEN RETURN; END IF;
    WITH RECURSIVE related(id) AS (
        SELECT unnest(array_remove(endpoints,NULL)) COLLATE "C"
        UNION
        SELECT edge.id FROM related r CROSS JOIN LATERAL (
            SELECT continuation_root AS id FROM command_agents WHERE command_id=r.id AND continuation_root IS NOT NULL
            UNION ALL SELECT command_id FROM command_agents WHERE continuation_root=r.id
            UNION ALL SELECT target_command_id FROM supervisor_evaluations WHERE command_id=r.id
        ) edge
    ), keys(project_id,key) AS (
        SELECT old_project,old_key WHERE old_key IS NOT NULL
        UNION SELECT s.project_id,c.intent_key FROM related r JOIN commands c ON c.id=r.id
            JOIN streams s ON s.id=c.stream_id WHERE NULLIF(c.intent_key,'') IS NOT NULL
    ), digests(digest,project_id) AS (
        SELECT unnest(hashes),old_project
        UNION SELECT a.encoded_sha256,s.project_id FROM related r JOIN command_attachments a ON a.command_id=r.id
            JOIN commands c ON c.id=r.id JOIN streams s ON s.id=c.stream_id
    ), affected(ticket_id) AS (
        SELECT owner_id
        UNION SELECT ticket_id FROM input_purge_commands p JOIN related r ON r.id=p.command_id
        UNION SELECT ticket_id FROM intent_input_commands p JOIN related r ON r.id=p.command_id
        UNION SELECT t.id FROM tickets t JOIN related r ON t.execution_command=r.id OR t.requested_session=r.id
        UNION SELECT t.id FROM tickets t JOIN keys k ON k.project_id=t.project_id AND k.key=t.key
        UNION SELECT e.ticket_id FROM events e JOIN related r ON e.command_id=r.id OR e.requested_session_id=r.id
            WHERE e.ticket_id=e.aggregate_id
        UNION SELECT e.ticket_id FROM keys k JOIN events e ON e.project_id=k.project_id AND e.entity_key=k.key
            WHERE e.ticket_id=e.aggregate_id
        UNION SELECT a.ticket_id FROM digests d JOIN ticket_attachments a ON a.encoded_sha256=d.digest
            JOIN tickets t ON t.id=a.ticket_id AND t.project_id=d.project_id
        UNION SELECT e.aggregate_id FROM digests d JOIN event_input_hashes h ON h.digest=d.digest
            JOIN events e ON e.sequence=h.sequence JOIN tickets t ON t.id=e.aggregate_id AND t.project_id=d.project_id
    )
    UPDATE input_purges p SET input_version=input_version+1,checked_ms=0
        WHERE p.complete=0 AND p.prepared=0 AND p.ticket_id IN (SELECT ticket_id FROM affected);
END $$;
CREATE INDEX purge_historical_keys ON events(project_id,entity_key,ticket_id)
    WHERE ticket_id=aggregate_id AND entity_key IS NOT NULL;

CREATE OR REPLACE FUNCTION factory_purge_source() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE owner_id text; endpoints text[]:='{}'; hashes text[]:='{}'; project text; previous_key text;
BEGIN
    IF NOT EXISTS(SELECT 1 FROM input_purges WHERE complete=0 AND prepared=0) THEN RETURN NULL; END IF;
    CASE TG_TABLE_NAME
    WHEN 'tickets' THEN
        IF TG_OP='UPDATE' AND (OLD.key,OLD.project_id,OLD.execution_command,OLD.requested_session)
            IS NOT DISTINCT FROM (NEW.key,NEW.project_id,NEW.execution_command,NEW.requested_session) THEN RETURN NULL; END IF;
        owner_id:=COALESCE(NEW.id,OLD.id);
        endpoints:=ARRAY[NEW.execution_command,OLD.execution_command,NEW.requested_session,OLD.requested_session];
    WHEN 'commands' THEN
        IF TG_OP='UPDATE' AND (OLD.state,OLD.stream_id,OLD.runner_id,OLD.ownership_epoch,OLD.intent_key)
            IS NOT DISTINCT FROM (NEW.state,NEW.stream_id,NEW.runner_id,NEW.ownership_epoch,NEW.intent_key) THEN RETURN NULL; END IF;
        endpoints:=ARRAY[NEW.id,OLD.id];
        previous_key:=NULLIF(OLD.intent_key,'');
        SELECT project_id INTO project FROM streams WHERE id=OLD.stream_id;
    WHEN 'directs' THEN
        IF TG_OP='UPDATE' AND (OLD.project_id,OLD.root_command_id)
            IS NOT DISTINCT FROM (NEW.project_id,NEW.root_command_id) THEN RETURN NULL; END IF;
        endpoints:=ARRAY[OLD.root_command_id,NEW.root_command_id];
    WHEN 'streams' THEN
        IF TG_OP='UPDATE' AND OLD.project_id=NEW.project_id THEN RETURN NULL; END IF;
        SELECT array_agg(id) INTO endpoints FROM commands WHERE stream_id=OLD.id;
    WHEN 'deleted_intents' THEN
        owner_id:=COALESCE(OLD.ticket_id,NEW.ticket_id);
        endpoints:=ARRAY(SELECT command_id FROM intent_input_commands WHERE ticket_id=owner_id
            UNION SELECT execution_command FROM tickets WHERE id=owner_id
            UNION SELECT requested_session FROM tickets WHERE id=owner_id
            UNION SELECT command_id FROM events WHERE aggregate_id=owner_id AND ticket_id=owner_id
            UNION SELECT requested_session_id FROM events WHERE aggregate_id=owner_id AND ticket_id=owner_id);
    WHEN 'ticket_attachments' THEN owner_id:=COALESCE(NEW.ticket_id,OLD.ticket_id);
    WHEN 'command_attachments' THEN
        endpoints:=ARRAY[NEW.command_id,OLD.command_id];
        hashes:=ARRAY[OLD.encoded_sha256,NEW.encoded_sha256];
        SELECT s.project_id INTO project FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.id=COALESCE(NEW.command_id,OLD.command_id);
    WHEN 'command_agents' THEN
        IF TG_OP='UPDATE' AND (OLD.continuation_root,OLD.continuation_previous)
            IS NOT DISTINCT FROM (NEW.continuation_root,NEW.continuation_previous) THEN RETURN NULL; END IF;
        endpoints:=ARRAY[OLD.command_id,NEW.command_id,OLD.continuation_root,NEW.continuation_root];
    WHEN 'supervisor_evaluations' THEN
        IF TG_OP='UPDATE' AND (OLD.command_id,OLD.target_command_id)
            IS NOT DISTINCT FROM (NEW.command_id,NEW.target_command_id) THEN RETURN NULL; END IF;
        endpoints:=ARRAY[OLD.command_id,NEW.command_id,OLD.target_command_id,NEW.target_command_id];
    WHEN 'input_purge_commands' THEN
        -- These rows define only the deleting ticket's scope. Adding a page
        -- of them cannot create a retained owner in another ticket.
        UPDATE input_purges SET input_version=input_version+1,checked_ms=0
            WHERE ticket_id=COALESCE(NEW.ticket_id,OLD.ticket_id) AND complete=0 AND prepared=0;
        RETURN NULL;
    WHEN 'intent_input_commands' THEN
        owner_id:=COALESCE(NEW.ticket_id,OLD.ticket_id);
        endpoints:=ARRAY[OLD.command_id,NEW.command_id];
    WHEN 'session_prompt_queue_attachments' THEN
        endpoints:=ARRAY(SELECT command_id FROM session_prompt_queue WHERE sequence IN (OLD.sequence,NEW.sequence));
    WHEN 'event_input_hashes' THEN
        SELECT e.aggregate_id INTO owner_id FROM events e WHERE e.sequence=COALESCE(OLD.sequence,NEW.sequence);
    WHEN 'events' THEN
        IF NEW.ticket_id=NEW.aggregate_id AND EXISTS(SELECT 1 FROM tickets WHERE id=NEW.ticket_id) THEN
            owner_id:=NEW.ticket_id;
        ELSIF NEW.source_command_id IS NULL AND NOT NEW.has_attachment AND NOT OLD.has_attachment THEN RETURN NULL;
        END IF;
        endpoints:=ARRAY[OLD.command_id,NEW.command_id,OLD.requested_session_id,NEW.requested_session_id,
            OLD.source_command_id,NEW.source_command_id];
    ELSE endpoints:=ARRAY[OLD.command_id,NEW.command_id];
    END CASE;
    PERFORM factory_purge_touch(owner_id,endpoints,hashes,previous_key,project);
    RETURN NULL;
END $$;
DROP TRIGGER purge_input_events ON events;
CREATE TRIGGER purge_input_events AFTER UPDATE OF ticket_id,command_id,source_command_id,
    requested_session_id,entity_key,has_attachment ON events
    FOR EACH ROW WHEN (NEW.ticket_id=NEW.aggregate_id OR NEW.source_command_id IS NOT NULL
        OR NEW.has_attachment OR OLD.has_attachment) EXECUTE FUNCTION factory_purge_source();
DROP FUNCTION IF EXISTS factory_purge_event();
DROP FUNCTION IF EXISTS factory_purge_dirty(text);
CREATE TRIGGER purge_queue_attachment AFTER INSERT OR UPDATE OR DELETE ON session_prompt_queue_attachments
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE FUNCTION factory_purge_queue_owner() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS(SELECT 1 FROM session_prompt_queue_attachments WHERE sequence=OLD.sequence) THEN
        PERFORM factory_purge_touch(NULL,ARRAY[OLD.command_id,NEW.command_id]);
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER purge_queue_owner BEFORE DELETE OR UPDATE OF command_id ON session_prompt_queue
    FOR EACH ROW EXECUTE FUNCTION factory_purge_queue_owner();
CREATE TRIGGER purge_hash_source AFTER INSERT OR DELETE ON event_input_hashes
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_archive_evidence AFTER INSERT OR DELETE ON archive_status
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
