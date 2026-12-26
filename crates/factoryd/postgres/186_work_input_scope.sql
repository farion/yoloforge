-- Display/receipt observations have their own projections. They are not new
-- workflow or token inputs; the project_sync row trigger handles head changes.
CREATE OR REPLACE FUNCTION factory_background_event() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE project text;
BEGIN
    IF NEW.kind IN ('statistics.updated','desktop.aggregates','project.sync','archive.subagents') THEN RETURN NEW; END IF;
    project:=NEW.project_id;
    IF project IS NULL THEN
        SELECT s.project_id INTO project FROM commands c JOIN streams s ON s.id=c.stream_id
            WHERE c.id=COALESCE(NEW.command_id,NEW.aggregate_id);
    END IF;
    IF project IS NULL THEN SELECT t.project_id INTO project FROM tickets t WHERE t.id=NEW.aggregate_id; END IF;
    IF project IS NULL THEN SELECT s.project_id INTO project FROM streams s WHERE s.id=NEW.aggregate_id; END IF;
    IF project IS NULL THEN SELECT d.project_id INTO project FROM directs d WHERE d.id=NEW.aggregate_id; END IF;
    IF project IS NULL THEN
        SELECT s.project_id INTO project FROM questions q JOIN commands c ON c.id=q.command_id
            JOIN streams s ON s.id=c.stream_id WHERE q.id=NEW.aggregate_id;
    END IF;
    IF project IS NULL THEN SELECT p.id INTO project FROM projects p WHERE p.id=NEW.aggregate_id; END IF;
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
