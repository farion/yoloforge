-- Capacity is a rebuildable read projection. Reuse the transactional outbox;
-- release logs, sync transport receipts and elapsed time are not capacity inputs.
ALTER TABLE background_work DROP CONSTRAINT background_work_kind_check;
ALTER TABLE background_work ADD CONSTRAINT background_work_kind_check CHECK
    (kind IN ('orchestration','statistics','decisions','tokens','purges','desktop','capacity'));

CREATE FUNCTION factory_capacity_stream(stream text) RETURNS void LANGUAGE sql AS $$
    SELECT factory_background_enqueue('capacity',s.project_id) FROM streams s WHERE s.id=stream
$$;
CREATE FUNCTION factory_capacity_command(command text) RETURNS void LANGUAGE sql AS $$
    SELECT factory_capacity_stream(c.stream_id) FROM commands c WHERE c.id=command
$$;

CREATE FUNCTION factory_capacity_command_source() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='commands' THEN
        IF TG_OP='UPDATE' AND (OLD.state,OLD.stream_id) IS NOT DISTINCT FROM (NEW.state,NEW.stream_id) THEN RETURN NEW; END IF;
        IF TG_OP<>'INSERT' THEN PERFORM factory_capacity_stream(OLD.stream_id); END IF;
        IF TG_OP<>'DELETE' THEN PERFORM factory_capacity_stream(NEW.stream_id); RETURN NEW; END IF;
    ELSE
        IF TG_OP='UPDATE' AND (OLD.command_id,OLD.role) IS NOT DISTINCT FROM (NEW.command_id,NEW.role) THEN RETURN NEW; END IF;
        IF TG_OP<>'INSERT' THEN PERFORM factory_capacity_command(OLD.command_id); END IF;
        IF TG_OP<>'DELETE' THEN PERFORM factory_capacity_command(NEW.command_id); RETURN NEW; END IF;
    END IF;
    RETURN OLD;
END $$;
CREATE TRIGGER capacity_commands AFTER INSERT OR UPDATE OF state,stream_id OR DELETE ON commands
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_command_source();
CREATE TRIGGER capacity_command_roles AFTER INSERT OR UPDATE OF role,command_id OR DELETE ON command_agents
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_command_source();

CREATE FUNCTION factory_capacity_project_source() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='projects' THEN
        IF TG_OP='UPDATE' AND (OLD.max_sessions,OLD.deleted) IS NOT DISTINCT FROM (NEW.max_sessions,NEW.deleted) THEN RETURN NEW; END IF;
        IF TG_OP<>'INSERT' THEN PERFORM factory_background_enqueue('capacity',OLD.id); END IF;
        IF TG_OP<>'DELETE' THEN PERFORM factory_background_enqueue('capacity',NEW.id); RETURN NEW; END IF;
    ELSIF TG_TABLE_NAME='streams' THEN
        IF TG_OP='UPDATE' AND (OLD.project_id,OLD.runner_id) IS NOT DISTINCT FROM (NEW.project_id,NEW.runner_id) THEN RETURN NEW; END IF;
        IF TG_OP<>'INSERT' THEN PERFORM factory_background_enqueue('capacity',OLD.project_id); END IF;
        IF TG_OP<>'DELETE' THEN PERFORM factory_background_enqueue('capacity',NEW.project_id); RETURN NEW; END IF;
    ELSE
        IF TG_OP='UPDATE' AND (OLD.project_id,OLD.status,OLD.draft) IS NOT DISTINCT FROM (NEW.project_id,NEW.status,NEW.draft) THEN RETURN NEW; END IF;
        IF TG_OP<>'INSERT' THEN PERFORM factory_background_enqueue('capacity',OLD.project_id); END IF;
        IF TG_OP<>'DELETE' THEN PERFORM factory_background_enqueue('capacity',NEW.project_id); RETURN NEW; END IF;
    END IF;
    RETURN OLD;
END $$;
CREATE TRIGGER capacity_projects AFTER INSERT OR UPDATE OF max_sessions,deleted OR DELETE ON projects
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_project_source();
CREATE TRIGGER capacity_streams AFTER INSERT OR UPDATE OF project_id,runner_id OR DELETE ON streams
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_project_source();
CREATE TRIGGER capacity_tickets AFTER INSERT OR UPDATE OF project_id,status,draft OR DELETE ON tickets
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_project_source();

-- These relations change stream reservations or classify a stream as a
-- controller/chat rather than an implementation. Updates with identical rows
-- do not invalidate anything.
CREATE FUNCTION factory_capacity_stream_source() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' THEN
        IF TG_TABLE_NAME='scheduler_runs' THEN
            IF (OLD.stream_id,OLD.prepare_id,OLD.agent_id) IS NOT DISTINCT FROM
                (NEW.stream_id,NEW.prepare_id,NEW.agent_id) THEN RETURN NEW; END IF;
        ELSIF TG_TABLE_NAME='stream_tickets' THEN
            IF (OLD.stream_id,OLD.ticket_id) IS NOT DISTINCT FROM (NEW.stream_id,NEW.ticket_id) THEN RETURN NEW; END IF;
        ELSIF OLD.stream_id IS NOT DISTINCT FROM NEW.stream_id THEN RETURN NEW;
        END IF;
    END IF;
    IF TG_OP<>'INSERT' THEN PERFORM factory_capacity_stream(OLD.stream_id); END IF;
    IF TG_OP<>'DELETE' THEN PERFORM factory_capacity_stream(NEW.stream_id); RETURN NEW; END IF;
    RETURN OLD;
END $$;
CREATE TRIGGER capacity_reservations AFTER INSERT OR UPDATE OR DELETE ON stream_tickets
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_stream_source();
CREATE TRIGGER capacity_scheduler_runs AFTER INSERT OR UPDATE OF stream_id,prepare_id,agent_id OR DELETE ON scheduler_runs
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_stream_source();
CREATE TRIGGER capacity_directs AFTER INSERT OR UPDATE OF stream_id OR DELETE ON directs
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_stream_source();
CREATE TRIGGER capacity_orchestrators AFTER INSERT OR UPDATE OF stream_id OR DELETE ON orchestrators
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_stream_source();
CREATE TRIGGER capacity_supervisors AFTER INSERT OR UPDATE OF stream_id OR DELETE ON supervisor_policies
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_stream_source();
CREATE TRIGGER capacity_validation_controllers AFTER INSERT OR UPDATE OF stream_id OR DELETE ON validation_controllers
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_stream_source();

CREATE FUNCTION factory_capacity_deleted_intent() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD.ticket_id IS NOT DISTINCT FROM NEW.ticket_id THEN RETURN NEW; END IF;
    IF TG_OP<>'INSERT' THEN
        PERFORM factory_background_enqueue('capacity',t.project_id) FROM tickets t WHERE t.id=OLD.ticket_id;
    END IF;
    IF TG_OP<>'DELETE' THEN
        PERFORM factory_background_enqueue('capacity',t.project_id) FROM tickets t WHERE t.id=NEW.ticket_id;
        RETURN NEW;
    END IF;
    RETURN OLD;
END $$;
CREATE TRIGGER capacity_deleted_intents AFTER INSERT OR UPDATE OF ticket_id OR DELETE ON deleted_intents
    FOR EACH ROW EXECUTE FUNCTION factory_capacity_deleted_intent();

INSERT INTO background_work(kind,project_id) SELECT 'capacity',id FROM projects
    ON CONFLICT(kind,project_id) DO UPDATE SET revision=excluded.revision,ready_ms=0;
