CREATE FUNCTION factory_event_notify() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE kinds text[] := ARRAY[]::text[]; kind text;
BEGIN
    IF NEW.kind LIKE 'device.%' THEN PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':auth'); END IF;
    PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA);
    IF NEW.kind IN ('command.updated','stream.updated') THEN
        IF NEW.kind='stream.updated' OR EXISTS(
            SELECT 1 FROM commands WHERE id=NEW.aggregate_id AND state IN ('succeeded','failed')
        ) THEN kinds:=ARRAY['runtime','session','direct','draft','publication','snapshot','input-purge','release']; END IF;
    ELSIF NEW.kind='question.updated' THEN kinds:=ARRAY['runtime'];
    ELSIF NEW.kind IN ('ticket.updated','task.session_recovered','task.retried','intent.cancelled') THEN
        kinds:=ARRAY['publication','snapshot','runtime','input-purge'];
    ELSIF NEW.kind LIKE 'release.%' THEN kinds:=ARRAY['release'];
    ELSIF NEW.kind='statistics.updated' THEN kinds:=ARRAY['statistics'];
    ELSIF NEW.kind IN ('project.updated','project.deleted','project.paused') THEN
        kinds:=ARRAY['release','validation','publication','snapshot'];
    ELSIF NEW.kind LIKE 'models.%' THEN kinds:=ARRAY['release','publication','snapshot'];
    END IF;
    FOREACH kind IN ARRAY kinds LOOP PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:'||kind); END LOOP;
    RETURN NEW;
END $$;
CREATE TRIGGER factory_event_notify AFTER INSERT ON events FOR EACH ROW EXECUTE FUNCTION factory_event_notify();
CREATE FUNCTION factory_maintenance_notify() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE kinds text[]; kind text;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    kinds:=CASE TG_TABLE_NAME
        WHEN 'runtime_terminations' THEN ARRAY['runtime']
        WHEN 'project_agent_session_deletions' THEN ARRAY['session']
        WHEN 'direct_worktree_discards' THEN ARRAY['direct']
        WHEN 'draft_resets' THEN ARRAY['draft']
        WHEN 'publication_recovery_holds' THEN ARRAY['publication','snapshot']
        WHEN 'archive_status' THEN ARRAY['publication','snapshot','statistics','runtime','input-purge']
        WHEN 'input_purge_jobs' THEN ARRAY['input-purge']
        WHEN 'project_validation_runs' THEN ARRAY['validation']
        WHEN 'project_release_returns' THEN ARRAY['release']
        WHEN 'project_releases' THEN ARRAY['release']
        WHEN 'statistics_projection' THEN ARRAY['statistics']
        WHEN 'statistics_native_replay' THEN ARRAY['statistics']
        ELSE ARRAY[]::text[] END;
    FOREACH kind IN ARRAY kinds LOOP PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:'||kind); END LOOP;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER maintenance_runtime_terminations AFTER INSERT OR UPDATE OR DELETE ON runtime_terminations
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_agent_sessions AFTER INSERT OR UPDATE OR DELETE ON project_agent_session_deletions
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_direct_discards AFTER INSERT OR UPDATE OR DELETE ON direct_worktree_discards
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_draft_resets AFTER INSERT OR UPDATE OR DELETE ON draft_resets
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_publication_holds AFTER INSERT OR UPDATE OR DELETE ON publication_recovery_holds
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_archive_completion AFTER INSERT OR UPDATE OF final_scan_complete ON archive_status
    FOR EACH ROW WHEN(NEW.final_scan_complete) EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_input_purge_jobs AFTER INSERT OR UPDATE OR DELETE ON input_purge_jobs
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER validation_queue_insert AFTER INSERT ON project_validation_runs
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER validation_queue_transition AFTER UPDATE OF state ON project_validation_runs
    FOR EACH ROW WHEN(OLD.state IS DISTINCT FROM NEW.state) EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER release_return_queue AFTER INSERT OR UPDATE OR DELETE ON project_release_returns
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER release_queue_insert AFTER INSERT ON project_releases FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER release_queue_transition AFTER UPDATE OF status ON project_releases
    FOR EACH ROW WHEN(OLD.status IS DISTINCT FROM NEW.status) EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER statistics_projection_ready AFTER UPDATE OF native_after ON statistics_projection
    FOR EACH ROW WHEN(OLD.native_after IS DISTINCT FROM NEW.native_after) EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER statistics_replay_ready AFTER DELETE ON statistics_native_replay
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
