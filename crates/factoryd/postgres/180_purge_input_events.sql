-- checked_ms=0 already means that preparation must inspect new inputs. Once a
-- prerequisite has been checked, only a change to those inputs makes it dirty.
CREATE FUNCTION factory_purge_dirty(project text) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS(SELECT 1 FROM input_purges p JOIN tickets t ON t.id=p.ticket_id
        WHERE t.project_id=project AND p.complete=0 AND p.prepared=0) THEN RETURN; END IF;
    UPDATE input_purges p SET checked_ms=0 FROM tickets t
    WHERE t.id=p.ticket_id AND t.project_id=project AND p.complete=0 AND p.prepared=0
        AND p.checked_ms<>0;
    -- Row triggers already enqueue changed markers. Fence even a change
    -- arriving while every pending preparation is already dirty.
    IF NOT FOUND THEN PERFORM factory_background_enqueue('purges',project); END IF;
END;
$$;

CREATE OR REPLACE FUNCTION factory_background_purge() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' THEN
        IF TG_TABLE_NAME='input_purges' THEN
            IF (OLD.prepared,OLD.complete) IS NOT DISTINCT FROM (NEW.prepared,NEW.complete)
                AND NOT (NEW.checked_ms=0 AND OLD.checked_ms<>0) THEN RETURN NEW; END IF;
        ELSIF OLD.complete IS NOT DISTINCT FROM NEW.complete THEN RETURN NEW;
        END IF;
    END IF;
    PERFORM factory_background_enqueue('purges',t.project_id) FROM tickets t WHERE t.id=NEW.ticket_id;
    RETURN NEW;
END $$;

CREATE FUNCTION factory_purge_source() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE old_project text; new_project text;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_TABLE_NAME IN ('tickets','directs','streams') THEN
        IF TG_OP<>'INSERT' THEN old_project:=OLD.project_id; END IF;
        IF TG_OP<>'DELETE' THEN new_project:=NEW.project_id; END IF;
    ELSIF TG_TABLE_NAME IN ('intent_input_commands','deleted_intents','ticket_attachments','input_purge_commands') THEN
        IF TG_OP<>'INSERT' THEN SELECT project_id INTO old_project FROM tickets WHERE id=OLD.ticket_id; END IF;
        IF TG_OP<>'DELETE' THEN SELECT project_id INTO new_project FROM tickets WHERE id=NEW.ticket_id; END IF;
    ELSIF TG_TABLE_NAME='commands' THEN
        IF TG_OP<>'INSERT' THEN SELECT project_id INTO old_project FROM streams WHERE id=OLD.stream_id; END IF;
        IF TG_OP<>'DELETE' THEN SELECT project_id INTO new_project FROM streams WHERE id=NEW.stream_id; END IF;
    ELSE
        IF TG_OP<>'INSERT' THEN
            SELECT s.project_id INTO old_project FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=OLD.command_id;
        END IF;
        IF TG_OP<>'DELETE' THEN
            SELECT s.project_id INTO new_project FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=NEW.command_id;
        END IF;
    END IF;
    PERFORM factory_purge_dirty(old_project);
    IF new_project IS DISTINCT FROM old_project THEN PERFORM factory_purge_dirty(new_project); END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;

CREATE TRIGGER purge_input_commands AFTER INSERT OR UPDATE OF state,stream_id,runner_id,ownership_epoch,intent_key OR DELETE ON commands
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_agents AFTER INSERT OR UPDATE OF continuation_root,continuation_previous OR DELETE ON command_agents
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_command_attachments AFTER INSERT OR UPDATE OR DELETE ON command_attachments
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_runtime_terminations AFTER INSERT OR UPDATE OF state OR DELETE ON runtime_terminations
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_runtime_bindings AFTER INSERT OR UPDATE OR DELETE ON runtime_bindings
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_tickets AFTER INSERT OR UPDATE OF project_id,key,execution_command,requested_session OR DELETE ON tickets
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_directs AFTER INSERT OR UPDATE OF project_id,root_command_id OR DELETE ON directs
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_streams AFTER UPDATE OF project_id OR DELETE ON streams
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_owners AFTER INSERT OR UPDATE OR DELETE ON intent_input_commands
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_deleted_intents AFTER INSERT OR UPDATE OR DELETE ON deleted_intents
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_ticket_attachments AFTER INSERT OR UPDATE OR DELETE ON ticket_attachments
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_scope AFTER INSERT OR UPDATE OR DELETE ON input_purge_commands
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();
CREATE TRIGGER purge_input_supervisor_links AFTER INSERT OR UPDATE OR DELETE ON supervisor_evaluations
    FOR EACH ROW EXECUTE FUNCTION factory_purge_source();

-- Journal ownership/provenance changes also cover historical input-hash links.
-- Projection output, presence and the preparation result itself are not inputs.
CREATE FUNCTION factory_purge_event() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text;
BEGIN
    IF NEW.kind IN ('statistics.updated','desktop.aggregates','attachments.purge_blocked')
        OR NEW.kind LIKE 'runner.%' OR NEW.kind LIKE 'models.%' OR NEW.kind='project.sync'
        THEN RETURN NEW; END IF;
    project:=NEW.project_id;
    IF project IS NULL THEN
        SELECT t.project_id INTO project FROM tickets t WHERE t.id=COALESCE(NEW.ticket_id,NEW.aggregate_id);
    END IF;
    IF project IS NULL THEN
        SELECT s.project_id INTO project FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.id=COALESCE(NEW.command_id,NEW.aggregate_id);
    END IF;
    PERFORM factory_purge_dirty(project);
    RETURN NEW;
END $$;
CREATE TRIGGER purge_input_events AFTER INSERT ON events
    FOR EACH ROW EXECUTE FUNCTION factory_purge_event();

-- One initial reconciliation, preserving all jobs, receipts and blockers.
UPDATE input_purges SET checked_ms=0 WHERE complete=0 AND prepared=0;
