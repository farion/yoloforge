-- Transactional invalidations, not a second store of workflow state. A worker
-- acknowledges only the revision it processed; concurrent changes survive.
CREATE TABLE background_work (
    kind text NOT NULL CHECK(kind IN ('orchestration','statistics','decisions','tokens','purges','desktop')),
    project_id text NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    revision bigserial NOT NULL,
    ready_ms bigint NOT NULL DEFAULT 0,
    PRIMARY KEY(kind,project_id)
);
CREATE INDEX background_work_ready ON background_work(kind,ready_ms,project_id);

CREATE FUNCTION factory_background_enqueue(work_kind text, project text, ready bigint DEFAULT 0)
RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF project IS NULL THEN RETURN; END IF;
    INSERT INTO background_work(kind,project_id,ready_ms)
        SELECT work_kind,id,ready FROM projects WHERE id=project
    ON CONFLICT(kind,project_id) DO UPDATE
        SET revision=excluded.revision,ready_ms=LEAST(background_work.ready_ms,excluded.ready_ms);
END $$;

CREATE FUNCTION factory_background_notify() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('factory_background',TG_TABLE_SCHEMA||':'||NEW.kind);
    RETURN NEW;
END $$;
CREATE TRIGGER background_work_notify AFTER INSERT OR UPDATE ON background_work
    FOR EACH ROW EXECUTE FUNCTION factory_background_notify();

CREATE FUNCTION factory_background_project(project text) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    PERFORM factory_background_enqueue('orchestration',project);
    PERFORM factory_background_enqueue('desktop',project);
END $$;
CREATE FUNCTION factory_background_command(id text) RETURNS void LANGUAGE sql AS $$
    SELECT factory_background_project(s.project_id)
    FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=$1
$$;
CREATE FUNCTION factory_background_command_source() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP='DELETE' THEN PERFORM factory_background_command(OLD.command_id); RETURN OLD; END IF;
    PERFORM factory_background_command(NEW.command_id);
    RETURN NEW;
END $$;
CREATE FUNCTION factory_background_command_row() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP='DELETE' THEN PERFORM factory_background_command(OLD.id); RETURN OLD; END IF;
    PERFORM factory_background_command(NEW.id);
    RETURN NEW;
END $$;
CREATE TRIGGER background_commands AFTER INSERT OR UPDATE OR DELETE ON commands
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_row();
CREATE TRIGGER background_command_progress AFTER INSERT OR UPDATE OR DELETE ON command_progress
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_source();
CREATE TRIGGER background_command_results AFTER INSERT OR UPDATE OR DELETE ON command_results
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_source();
CREATE TRIGGER background_runtime_bindings AFTER INSERT OR UPDATE OR DELETE ON runtime_bindings
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_source();
CREATE TRIGGER background_archive_completion AFTER INSERT OR UPDATE OF final_scan_complete ON archive_status
    FOR EACH ROW WHEN (NEW.final_scan_complete) EXECUTE FUNCTION factory_background_command_source();
CREATE TRIGGER background_questions AFTER INSERT OR UPDATE OR DELETE ON questions
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_source();

CREATE FUNCTION factory_background_project_source() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP='DELETE' THEN PERFORM factory_background_project(OLD.project_id); RETURN OLD; END IF;
    PERFORM factory_background_project(NEW.project_id);
    RETURN NEW;
END $$;
CREATE TRIGGER background_streams AFTER INSERT OR UPDATE OR DELETE ON streams
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_tickets AFTER INSERT OR UPDATE OR DELETE ON tickets
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_directs AFTER INSERT OR UPDATE OR DELETE ON directs
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_integrations AFTER INSERT OR UPDATE OR DELETE ON project_integrations
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_supervisor_policies AFTER INSERT OR UPDATE OR DELETE ON supervisor_policies
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_scheduler_policies AFTER INSERT OR UPDATE OR DELETE ON scheduler_policies
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_releases AFTER INSERT OR UPDATE OR DELETE ON project_releases
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_engineer_requests AFTER INSERT OR UPDATE OR DELETE ON project_engineer_requests
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_project_sync AFTER INSERT OR UPDATE OR DELETE ON project_sync
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_factory_executions AFTER INSERT OR UPDATE OR DELETE ON factory_merger_executions
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_direct_retries AFTER INSERT OR UPDATE OR DELETE ON direct_queue_retries
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_source();
CREATE FUNCTION factory_background_session_deletion() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    PERFORM factory_background_command(NEW.execution_id);
    RETURN NEW;
END $$;
CREATE TRIGGER background_session_deletions AFTER INSERT OR UPDATE ON project_agent_session_deletions
    FOR EACH ROW EXECUTE FUNCTION factory_background_session_deletion();
CREATE FUNCTION factory_background_runner_policy() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.no_intents IS NOT DISTINCT FROM NEW.no_intents THEN RETURN NEW; END IF;
    PERFORM factory_background_project(p.id) FROM projects p WHERE NOT p.deleted;
    RETURN NEW;
END $$;
CREATE TRIGGER background_runner_policy AFTER UPDATE OF no_intents ON runner_identities
    FOR EACH ROW EXECUTE FUNCTION factory_background_runner_policy();
CREATE FUNCTION factory_background_validation() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE integration_id bigint;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP='DELETE' THEN integration_id:=OLD.integration; ELSE integration_id:=NEW.integration; END IF;
    PERFORM factory_background_project(i.project_id) FROM project_integrations i WHERE i.sequence=integration_id;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER background_validation AFTER INSERT OR UPDATE OR DELETE ON project_validation_runs
    FOR EACH ROW EXECUTE FUNCTION factory_background_validation();

CREATE FUNCTION factory_background_project_row() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; END IF;
    PERFORM factory_background_project(NEW.id);
    RETURN NEW;
END $$;
CREATE TRIGGER background_projects AFTER INSERT OR UPDATE ON projects
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_row();

-- Existing outboxes remain authoritative. Their triggers wake the consumer,
-- rather than a timer repeatedly checking an empty queue.
CREATE FUNCTION factory_background_decision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM factory_background_enqueue('decisions',s.project_id)
        FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=NEW.command_id;
    RETURN NEW;
END $$;
CREATE TRIGGER background_decisions AFTER INSERT OR UPDATE ON direct_decision_work
    FOR EACH ROW EXECUTE FUNCTION factory_background_decision();
CREATE FUNCTION factory_background_statistics() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.kind='command' THEN
        PERFORM factory_background_enqueue('statistics',s.project_id)
            FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=NEW.source;
    ELSIF NEW.kind='archive' THEN
        PERFORM factory_background_enqueue('statistics',s.project_id)
            FROM archive_messages a JOIN commands c ON c.id=a.command_id
            JOIN streams s ON s.id=c.stream_id WHERE a.sequence=NEW.source::bigint;
    ELSIF NEW.kind='intent_prompt' THEN
        PERFORM factory_background_enqueue('statistics',t.project_id)
            FROM statistics_intent_prompts p JOIN tickets t ON t.id=p.ticket_id WHERE p.request_id=NEW.source;
    ELSIF NEW.kind='chat_prompt' THEN
        PERFORM factory_background_enqueue('statistics',d.project_id)
            FROM statistics_chat_prompts p JOIN directs d ON d.id=p.direct_id WHERE p.request_id=NEW.source;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER background_statistics AFTER INSERT OR UPDATE ON statistics_work
    FOR EACH ROW EXECUTE FUNCTION factory_background_statistics();
CREATE FUNCTION factory_background_native_statistics() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM factory_background_enqueue('statistics',s.project_id)
        FROM statistics_native_sessions n JOIN commands c ON c.id=n.command_id
        JOIN streams s ON s.id=c.stream_id WHERE n.session_id=NEW.session_id;
    RETURN NEW;
END $$;
CREATE TRIGGER background_native_statistics AFTER INSERT OR UPDATE ON statistics_native_events
    FOR EACH ROW EXECUTE FUNCTION factory_background_native_statistics();
CREATE FUNCTION factory_background_statistics_observation() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    INSERT INTO statistics_work(kind,source) VALUES('command',NEW.command_id)
        ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision;
    RETURN NEW;
END $$;
CREATE TRIGGER background_statistics_observation AFTER INSERT OR UPDATE ON statistics_native_sessions
    FOR EACH ROW EXECUTE FUNCTION factory_background_statistics_observation();
CREATE FUNCTION factory_background_token() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM factory_background_enqueue('tokens',s.project_id)
        FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=NEW.command_id;
    RETURN NEW;
END $$;
CREATE TRIGGER background_tokens AFTER INSERT OR UPDATE ON token_projection_work
    FOR EACH ROW EXECUTE FUNCTION factory_background_token();

CREATE FUNCTION factory_background_purge() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    PERFORM factory_background_enqueue('purges',t.project_id) FROM tickets t WHERE t.id=NEW.ticket_id;
    RETURN NEW;
END $$;
CREATE TRIGGER background_purges AFTER INSERT OR UPDATE ON input_purges
    FOR EACH ROW EXECUTE FUNCTION factory_background_purge();
CREATE TRIGGER background_purge_jobs AFTER INSERT OR UPDATE ON input_purge_jobs
    FOR EACH ROW EXECUTE FUNCTION factory_background_purge();

-- Token projections already have their own incremental event cursor/cache.
-- UI/projection output events must not wake orchestration or feed themselves.
CREATE FUNCTION factory_background_event() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text;
BEGIN
    IF NEW.kind IN ('statistics.updated','desktop.aggregates') THEN RETURN NEW; END IF;
    project:=NEW.project_id;
    IF project IS NULL THEN
        SELECT s.project_id INTO project FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.id=COALESCE(NEW.command_id,NEW.aggregate_id);
    END IF;
    IF project IS NULL THEN
        SELECT t.project_id INTO project FROM tickets t WHERE t.id=NEW.aggregate_id;
    END IF;
    IF project IS NULL THEN
        SELECT s.project_id INTO project FROM streams s WHERE s.id=NEW.aggregate_id;
    END IF;
    IF project IS NULL THEN
        SELECT d.project_id INTO project FROM directs d WHERE d.id=NEW.aggregate_id;
    END IF;
    IF project IS NULL THEN
        SELECT s.project_id INTO project FROM questions q JOIN commands c ON c.id=q.command_id
            JOIN streams s ON s.id=c.stream_id WHERE q.id=NEW.aggregate_id;
    END IF;
    IF project IS NULL THEN
        SELECT p.id INTO project FROM projects p WHERE p.id=NEW.aggregate_id;
    END IF;
    IF project IS NULL AND (NEW.kind LIKE 'models.%' OR NEW.kind LIKE 'runner.%') THEN
        PERFORM factory_background_project(p.id) FROM projects p WHERE NOT p.deleted;
    END IF;
    PERFORM factory_background_project(project);
    PERFORM factory_background_enqueue('tokens',project);
    IF NEW.kind IN ('validation.pending','validation.approved','validation.rework_queued','validation.retry_queued') THEN
        PERFORM factory_background_enqueue('statistics',project);
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER background_events AFTER INSERT ON events
    FOR EACH ROW EXECUTE FUNCTION factory_background_event();

-- A repeated identical observation is not new work.
CREATE OR REPLACE FUNCTION factory_statistics_command_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    INSERT INTO statistics_work(kind,source) VALUES('command',NEW.id)
        ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision;
    RETURN NEW;
END $$;
CREATE OR REPLACE FUNCTION factory_direct_decision_source_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE source_command text;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP='DELETE' THEN source_command=OLD.command_id; ELSE source_command=NEW.command_id; END IF;
    IF EXISTS(SELECT 1 FROM directs WHERE current_command_id=source_command AND NOT deleted AND state<>'archived') THEN
        PERFORM factory_direct_decision_enqueue(source_command);
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;

-- Rebuild caches once after installation/restart, then consume only changes.
INSERT INTO background_work(kind,project_id)
    SELECT kind,id FROM projects CROSS JOIN
    (VALUES('orchestration'),('statistics'),('decisions'),('tokens'),('purges'),('desktop')) work(kind);
