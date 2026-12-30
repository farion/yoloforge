-- Allocate immutable history keys independently. Only publication of the
-- ordered feed contends for its cursor, at COMMIT, after all workflow writes.
-- A plain sequence used as a live cursor could skip a late committing writer.
CREATE SEQUENCE factory_history_id OWNED BY events.sequence;
INSERT INTO factory_event_cursor(singleton,value)
    SELECT true,COALESCE(max(sequence),0) FROM events
    ON CONFLICT(singleton) DO UPDATE SET value=greatest(factory_event_cursor.value,excluded.value);
SELECT setval('factory_history_id',value+1,false) FROM factory_event_cursor;
ALTER TABLE events ALTER COLUMN sequence SET DEFAULT nextval('factory_history_id');
DROP FUNCTION IF EXISTS factory_next_event();
ALTER TABLE events ADD COLUMN delivery bigint;
CREATE INDEX events_delivery ON events((COALESCE(delivery,sequence)));
CREATE INDEX events_activity_delivery ON events((COALESCE(delivery,sequence)))
    WHERE kind IN ('command.created','command.updated','validation.pending','validation.approved',
        'validation.rework_queued','validation.retry_queued');
CREATE VIEW factory_event_feed AS
    SELECT COALESCE(delivery,sequence) AS sequence,sequence AS history_id,kind,aggregate_id,
        created_unix_ms,project_id,entity_state,command_kind,agent_phase,runner_id,command_id,source_command_id
    FROM events;
CREATE FUNCTION factory_publish_event() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE position bigint;
BEGIN
    UPDATE factory_event_cursor SET value=value+1 WHERE singleton RETURNING value INTO STRICT position;
    UPDATE events SET delivery=position WHERE sequence=NEW.sequence;
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER publish_event AFTER INSERT ON events DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION factory_publish_event();

ALTER TABLE background_work DROP CONSTRAINT background_work_kind_check;
ALTER TABLE background_work ADD CHECK(kind IN ('orchestration','scheduler','supervisor',
    'statistics','decisions','tokens','purges','desktop','capacity'));
-- A unique (kind,project) upsert itself acted as a project-wide lock until
-- commit. Coalesce only inside the producer transaction; consumers group the
-- committed rows and acknowledge precisely their observed PostgreSQL snapshot.
ALTER TABLE background_work DROP CONSTRAINT background_work_pkey;
ALTER TABLE background_work DROP COLUMN revision;
ALTER TABLE background_work ADD COLUMN producer xid8 NOT NULL DEFAULT pg_current_xact_id();
ALTER TABLE background_work ADD PRIMARY KEY(kind,project_id,producer);
CREATE OR REPLACE FUNCTION factory_background_enqueue(work_kind text, project text, ready bigint DEFAULT 0)
RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF project IS NULL THEN RETURN; END IF;
    INSERT INTO background_work(kind,project_id,ready_ms)
        SELECT work_kind,id,ready FROM projects WHERE id=project
    ON CONFLICT(kind,project_id,producer) DO UPDATE SET ready_ms=excluded.ready_ms
        WHERE background_work.ready_ms>excluded.ready_ms;
END $$;

-- A journal append is a live notification, not a workflow transition.
-- Domain tables below are authoritative; these are the journal-only inputs.
CREATE OR REPLACE FUNCTION factory_background_event() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text;
BEGIN
    IF NEW.kind NOT IN ('validation.pending','validation.approved','validation.rework_queued',
        'validation.retry_queued','direct.attention','session.closed','session.reopened',
        'session.followup_pending','session.compaction','stream.control','stream.control.retry',
        'models.factory_changed','models.project_changed','models.access_bound',
        'task.deleted','intent.input_accepted','intent.solution_accepted','intent.attention_required',
        'task.delete_stop_requested','task.edit_started','task.saved','task.retried',
        'task.session_recovered','task.workspace_requeued','intent.action','discussion.implement',
        'discussion.restart','implementation.restart','task.routing_run','task.title_run')
        THEN RETURN NEW; END IF;
    project:=NEW.project_id;
    IF project IS NULL THEN SELECT t.project_id INTO project FROM tickets t WHERE t.id=NEW.aggregate_id; END IF;
    IF project IS NULL THEN
        SELECT s.project_id INTO project FROM streams s WHERE s.id=NEW.aggregate_id OR
            s.id=(SELECT stream_id FROM commands WHERE id=COALESCE(NEW.command_id,NEW.aggregate_id)) LIMIT 1;
    END IF;
    IF project IS NULL THEN SELECT id INTO project FROM projects WHERE id=NEW.aggregate_id; END IF;
    IF NEW.kind LIKE 'validation.%' THEN
        PERFORM factory_background_enqueue('statistics',project);
    ELSIF NEW.kind LIKE 'models.%' THEN
        PERFORM factory_background_enqueue('scheduler',p.id) FROM projects p
            WHERE NOT p.deleted AND (p.id=project OR (project IS NULL AND NEW.kind='models.factory_changed'));
    ELSIF NEW.kind='direct.attention' THEN
        PERFORM factory_background_enqueue('desktop',project);
    ELSE
        PERFORM factory_background_enqueue('scheduler',project);
        IF NEW.kind IN ('session.closed','session.reopened','stream.control','stream.control.retry',
            'task.deleted','intent.solution_accepted','intent.attention_required') THEN
            PERFORM factory_background_enqueue('desktop',project);
        END IF;
    END IF;
    RETURN NEW;
END $$;

CREATE OR REPLACE FUNCTION factory_event_notify() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA);
    IF NEW.kind LIKE 'device.%' THEN PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':auth');
    ELSIF NEW.kind='statistics.updated' THEN PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:statistics');
    ELSIF NEW.kind LIKE 'release.%' THEN PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:release');
    ELSIF NEW.kind IN ('project.paused','project.updated','project.deleted') THEN
        PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:validation');
        PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:release');
    END IF;
    RETURN NEW;
END $$;

-- Direct completion advances its own queue in the same transaction. Only
-- changes to the current attention/working bucket invalidate navigation.
DROP TRIGGER IF EXISTS background_command_progress ON command_progress;
DROP TRIGGER IF EXISTS background_command_results ON command_results;
DROP TRIGGER IF EXISTS background_runtime_bindings ON runtime_bindings;
DROP TRIGGER IF EXISTS background_streams ON streams;
DROP TRIGGER IF EXISTS background_archive_completion ON archive_status;
DROP TRIGGER IF EXISTS maintenance_archive_completion ON archive_status;
CREATE OR REPLACE FUNCTION factory_background_command_row() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text; chat boolean; owner text;
BEGIN
    IF TG_OP='UPDATE' AND (OLD.state,OLD.runner_id,OLD.stream_id,OLD.ownership_epoch)
        IS NOT DISTINCT FROM (NEW.state,NEW.runner_id,NEW.stream_id,NEW.ownership_epoch) THEN RETURN NEW; END IF;
    SELECT s.project_id,d.id IS NOT NULL,a.role INTO project,chat,owner
        FROM streams s LEFT JOIN directs d ON d.stream_id=s.id
        LEFT JOIN command_agents a ON a.command_id=COALESCE(NEW.id,OLD.id)
        WHERE s.id=COALESCE(NEW.stream_id,OLD.stream_id);
    PERFORM factory_background_enqueue('desktop',project);
    IF TG_OP='DELETE' THEN RETURN OLD; END IF;
    IF NEW.state='accepted' THEN RETURN NEW; END IF;
    IF NEW.state IN ('failed','succeeded') THEN
        IF EXISTS(SELECT 1 FROM runtime_terminations WHERE command_id=NEW.id AND state<>'stopped') THEN
            PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:runtime');
        END IF;
        IF EXISTS(SELECT 1 FROM project_agent_session_deletions WHERE execution_id=NEW.id AND NOT complete) THEN
            PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:session');
        END IF;
        IF EXISTS(SELECT 1 FROM direct_worktree_discards WHERE last_command_id=NEW.id OR prepare_id=NEW.id) THEN
            PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:direct');
        END IF;
        IF EXISTS(SELECT 1 FROM draft_resets WHERE stream_id=NEW.stream_id AND completed=0) THEN
            PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:draft');
        END IF;
        IF EXISTS(SELECT 1 FROM publication_recovery_holds WHERE command_id=NEW.id)
            OR EXISTS(SELECT 1 FROM tickets WHERE execution_command=NEW.id) THEN
            PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:publication');
            PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:snapshot');
        END IF;
    END IF;
    IF owner='supervisor' OR EXISTS(SELECT 1 FROM supervisor_policies WHERE stream_id=NEW.stream_id) THEN
        PERFORM factory_background_enqueue('supervisor',project);
    ELSIF NOT chat THEN
        PERFORM factory_background_enqueue('scheduler',project);
        IF EXISTS(SELECT 1 FROM supervisor_policies WHERE project_id=project AND enabled
            AND remaining_evaluations>0) THEN PERFORM factory_background_enqueue('supervisor',project); END IF;
        IF EXISTS(SELECT 1 FROM project_integrations WHERE command_id=NEW.id OR merger_command=NEW.id OR merger_prepare=NEW.id)
            OR EXISTS(SELECT 1 FROM factory_merger_executions WHERE command_id=NEW.id)
            OR (NEW.state IN ('succeeded','failed') AND EXISTS(SELECT 1 FROM tickets WHERE execution_command=NEW.id))
        THEN PERFORM factory_background_enqueue('orchestration',project); END IF;
    END IF;
    RETURN NEW;
END $$;
CREATE OR REPLACE FUNCTION factory_background_command(id text) RETURNS void LANGUAGE sql AS $$
    SELECT factory_background_enqueue('scheduler',s.project_id)
        FROM commands c JOIN streams s ON s.id=c.stream_id WHERE c.id=$1
$$;
CREATE OR REPLACE FUNCTION factory_background_command_source() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text; chat boolean;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    SELECT s.project_id,d.id IS NOT NULL INTO project,chat
        FROM commands c JOIN streams s ON s.id=c.stream_id LEFT JOIN directs d ON d.stream_id=s.id
        WHERE c.id=COALESCE(NEW.command_id,OLD.command_id);
    IF TG_TABLE_NAME IN ('questions','command_progress','runtime_terminations') THEN
        PERFORM factory_background_enqueue('desktop',project);
    END IF;
    IF TG_TABLE_NAME<>'command_progress' AND (NOT chat OR TG_TABLE_NAME='direct_queue_retries') THEN
        PERFORM factory_background_enqueue('scheduler',project);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER background_progress_start AFTER INSERT ON command_progress
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_source();
CREATE TRIGGER background_progress_bucket AFTER UPDATE OF phase ON command_progress
    FOR EACH ROW WHEN ((OLD.phase IN ('starting','running','finalizing','succeeded')) IS DISTINCT FROM
        (NEW.phase IN ('starting','running','finalizing','succeeded')) OR
        (OLD.phase='waiting_input') IS DISTINCT FROM (NEW.phase='waiting_input') OR
        (OLD.phase='succeeded') IS DISTINCT FROM (NEW.phase='succeeded'))
    EXECUTE FUNCTION factory_background_command_source();
CREATE TRIGGER background_termination AFTER INSERT OR UPDATE OF state OR DELETE ON runtime_terminations
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_source();
CREATE OR REPLACE FUNCTION factory_background_project_source() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    project:=COALESCE(NEW.project_id,OLD.project_id);
    IF TG_TABLE_NAME='supervisor_policies' THEN
        PERFORM factory_background_enqueue('supervisor',project);
    ELSIF TG_TABLE_NAME IN ('project_integrations','project_releases','factory_merger_executions','project_engineer_requests') THEN
        PERFORM factory_background_enqueue('orchestration',project);
        PERFORM factory_background_enqueue('desktop',project);
        IF TG_TABLE_NAME IN ('project_integrations','project_releases') THEN
            PERFORM factory_background_enqueue('scheduler',project);
        END IF;
    ELSIF TG_TABLE_NAME='directs' THEN
        PERFORM factory_background_enqueue('desktop',project);
    ELSIF TG_TABLE_NAME='tickets' THEN
        PERFORM factory_background_enqueue('desktop',project);
        IF TG_OP='UPDATE' AND (OLD.status,OLD.execution_command,OLD.priority,OLD.requested_runner,
            OLD.requested_session,OLD.session_prompt_request,OLD.draft,OLD.title_input_event,OLD.intent_title)
            IS NOT DISTINCT FROM (NEW.status,NEW.execution_command,NEW.priority,NEW.requested_runner,
            NEW.requested_session,NEW.session_prompt_request,NEW.draft,NEW.title_input_event,NEW.intent_title)
            THEN RETURN NULL; END IF;
        PERFORM factory_background_enqueue('scheduler',project);
        IF TG_OP<>'DELETE' AND factory_intent_lifecycle(NEW.status) IN ('in_progress','recovery_queued')
            AND EXISTS(SELECT 1 FROM commands WHERE id=NEW.execution_command AND state IN ('succeeded','failed'))
            THEN PERFORM factory_background_enqueue('orchestration',project); END IF;
    ELSE
        PERFORM factory_background_enqueue('scheduler',project);
        PERFORM factory_background_enqueue('desktop',project);
    END IF;
    RETURN NULL;
END $$;
CREATE OR REPLACE FUNCTION factory_background_project(project text) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    PERFORM factory_background_enqueue('scheduler',project);
    PERFORM factory_background_enqueue('orchestration',project);
    PERFORM factory_background_enqueue('desktop',project);
END $$;

-- No chat or controller attribution can be inferred from a journal update.
-- Capacity depends on membership of the live set, not pending -> accepted.
CREATE OR REPLACE FUNCTION factory_capacity_stream(stream text) RETURNS void LANGUAGE sql AS $$
    SELECT factory_background_enqueue('capacity',s.project_id) FROM streams s WHERE s.id=stream
        AND NOT EXISTS(SELECT 1 FROM directs d WHERE d.stream_id=s.id)
$$;
CREATE OR REPLACE FUNCTION factory_capacity_command_source() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME='commands' THEN
        IF TG_OP='UPDATE' AND (OLD.stream_id,OLD.state IN ('pending','accepted'))
            IS NOT DISTINCT FROM (NEW.stream_id,NEW.state IN ('pending','accepted')) THEN RETURN NEW; END IF;
        IF TG_OP<>'INSERT' THEN PERFORM factory_capacity_stream(OLD.stream_id); END IF;
        IF TG_OP='INSERT' OR NEW.stream_id IS DISTINCT FROM OLD.stream_id THEN
            PERFORM factory_capacity_stream(NEW.stream_id);
        END IF;
    ELSIF TG_OP='UPDATE' AND OLD.role IS DISTINCT FROM NEW.role THEN
        PERFORM factory_capacity_command(NEW.command_id);
    END IF;
    RETURN NULL;
END $$;

-- Archive headers precede the native rows. Dispatch from the typed write
-- instead, once we know whether the message actually contains measurements.
DROP TRIGGER IF EXISTS statistics_archive_dirty ON archive_messages;
DROP TRIGGER IF EXISTS token_projection_dirty ON archive_messages;
ALTER TABLE token_projection_work ADD COLUMN assignment_dirty boolean NOT NULL DEFAULT false;
CREATE INDEX token_projection_revision ON token_projection_work(revision);
-- New commands obtain their ownership with their first sample. Relabel an
-- existing sample only if a real assignment edge was added, removed or moved.
CREATE FUNCTION factory_token_assignment() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE field text; previous text; current_id text;
BEGIN
    FOREACH field IN ARRAY TG_ARGV LOOP
        previous:=NULL;
        current_id:=NULL;
        IF TG_OP<>'INSERT' THEN EXECUTE format('SELECT ($1).%I',field) INTO previous USING OLD; END IF;
        IF TG_OP<>'DELETE' THEN EXECUTE format('SELECT ($1).%I',field) INTO current_id USING NEW; END IF;
        IF previous IS NOT DISTINCT FROM current_id THEN CONTINUE; END IF;
        INSERT INTO token_projection_work(command_id,assignment_dirty)
            SELECT c.id,true FROM commands c WHERE c.id IN (previous,current_id) AND c.kind='run_agent'
            AND EXISTS(SELECT 1 FROM archive_messages m JOIN archive_native n USING(sequence)
                WHERE m.command_id=c.id AND n.tokens_input_state=2)
            ON CONFLICT(command_id) DO UPDATE SET revision=excluded.revision,assignment_dirty=true;
    END LOOP;
    RETURN NULL;
END $$;
CREATE TRIGGER token_ticket AFTER UPDATE OF execution_command ON tickets
    FOR EACH ROW WHEN(OLD.execution_command IS DISTINCT FROM NEW.execution_command)
    EXECUTE FUNCTION factory_token_assignment('execution_command');
CREATE TRIGGER token_run AFTER INSERT OR UPDATE OF agent_id OR DELETE ON scheduler_runs
    FOR EACH ROW EXECUTE FUNCTION factory_token_assignment('agent_id');
CREATE TRIGGER token_validation AFTER INSERT OR UPDATE OF source_id,reviewer_id OR DELETE ON validations
    FOR EACH ROW EXECUTE FUNCTION factory_token_assignment('source_id','reviewer_id');
CREATE TRIGGER token_routing AFTER INSERT OR UPDATE OF command_id OR DELETE ON task_routing
    FOR EACH ROW EXECUTE FUNCTION factory_token_assignment('command_id');
CREATE TRIGGER token_title AFTER INSERT OR UPDATE OF command_id OR DELETE ON task_title_runs
    FOR EACH ROW EXECUTE FUNCTION factory_token_assignment('command_id');
CREATE TRIGGER token_recovery AFTER INSERT OR UPDATE OF command_id,controller_id OR DELETE ON workspace_recoveries
    FOR EACH ROW EXECUTE FUNCTION factory_token_assignment('command_id','controller_id');
CREATE TRIGGER token_manual AFTER INSERT OR UPDATE OF root_id OR DELETE ON manual_sessions
    FOR EACH ROW EXECUTE FUNCTION factory_token_assignment('root_id');
CREATE TRIGGER token_merger AFTER INSERT OR UPDATE OF merger_command OR DELETE ON project_integrations
    FOR EACH ROW EXECUTE FUNCTION factory_token_assignment('merger_command');
CREATE TRIGGER token_integration AFTER INSERT OR UPDATE OF command_id OR DELETE ON integration_merger_commands
    FOR EACH ROW EXECUTE FUNCTION factory_token_assignment('command_id');
CREATE TRIGGER token_projection_deleted AFTER DELETE ON archive_messages
    FOR EACH ROW EXECUTE FUNCTION factory_token_projection_dirty();
DROP TRIGGER IF EXISTS direct_decision_archive_dirty ON archive_messages;
DROP TRIGGER IF EXISTS direct_decision_progress_dirty ON command_progress;
DROP TRIGGER IF EXISTS direct_decision_turn_dirty ON directs;
DROP TRIGGER IF EXISTS direct_decision_command_dirty ON commands;
DROP TRIGGER IF EXISTS background_statistics_observation ON statistics_native_sessions;
CREATE TRIGGER background_statistics_observation AFTER UPDATE OF active_ms ON statistics_native_sessions
    FOR EACH ROW WHEN(NEW.active_ms IS DISTINCT FROM OLD.active_ms)
    EXECUTE FUNCTION factory_background_statistics_observation();
DROP TRIGGER IF EXISTS statistics_command_dirty ON commands;
CREATE TRIGGER statistics_command_dirty AFTER UPDATE OF state ON commands
    FOR EACH ROW WHEN(OLD.state IS DISTINCT FROM NEW.state AND NEW.kind='run_agent')
    EXECUTE FUNCTION factory_statistics_command_dirty();
CREATE OR REPLACE FUNCTION factory_statistics_command_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS(SELECT 1 FROM directs WHERE stream_id=NEW.stream_id) THEN
        INSERT INTO statistics_work(kind,source) VALUES('command',NEW.id)
            ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision;
    END IF;
    RETURN NEW;
END $$;

-- A signal may arrive before command completion, or in a late archive page.
-- Missing signals already have conservative attention semantics in the reader.
CREATE INDEX decision_signal_parts ON archive_native_content(sequence)
    WHERE name_utf8='factory_turn_signal'::bytea;
CREATE OR REPLACE FUNCTION factory_direct_decision_command_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS(SELECT 1 FROM directs WHERE current_command_id=NEW.id AND NOT deleted AND state<>'archived')
        AND EXISTS(SELECT 1 FROM archive_messages m JOIN archive_native_content p ON p.sequence=m.sequence
            WHERE m.command_id=NEW.id AND m.child_session_id IS NULL
            AND p.name_utf8='factory_turn_signal'::bytea)
    THEN PERFORM factory_direct_decision_enqueue(NEW.id); END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER direct_decision_command_dirty AFTER UPDATE OF state ON commands
    FOR EACH ROW WHEN (OLD.state IS DISTINCT FROM NEW.state AND NEW.state='succeeded')
    EXECUTE FUNCTION factory_direct_decision_command_dirty();

-- Completion of a final archive is actionable only for an outstanding
-- recovery, queued follow-up or termination. Job tables notify their owners.
CREATE FUNCTION factory_archive_ready() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text;
BEGIN
    IF TG_OP='UPDATE' AND OLD.final_scan_complete THEN RETURN NEW; END IF;
    SELECT t.project_id INTO project FROM tickets t WHERE t.execution_command=NEW.command_id
        AND factory_intent_lifecycle(t.status) IN ('in_progress','recovery_queued','validating') LIMIT 1;
    IF project IS NOT NULL THEN
        PERFORM factory_background_enqueue('scheduler',project);
        PERFORM factory_background_enqueue('orchestration',project);
        PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:publication');
        PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:snapshot');
    ELSIF EXISTS(SELECT 1 FROM session_prompt_queue WHERE command_id=NEW.command_id AND deferred_direct_id IS NOT NULL)
        OR EXISTS(SELECT 1 FROM deferred_manual_turns WHERE command_id=NEW.command_id) THEN
        PERFORM factory_background_command(NEW.command_id);
    END IF;
    PERFORM factory_background_enqueue('orchestration',s.project_id)
        FROM command_results r JOIN commands c ON c.id=r.command_id JOIN streams s ON s.id=c.stream_id
        WHERE r.command_id=NEW.command_id AND (r.publication_conflict OR r.merger_uncommitted);
    IF EXISTS(SELECT 1 FROM runtime_terminations WHERE command_id=NEW.command_id AND state<>'stopped') THEN
        PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA||':queue:runtime');
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER targeted_archive_completion AFTER INSERT OR UPDATE OF final_scan_complete ON archive_status
    FOR EACH ROW WHEN(NEW.final_scan_complete) EXECUTE FUNCTION factory_archive_ready();
