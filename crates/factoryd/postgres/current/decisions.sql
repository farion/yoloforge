-- Durable invalidation only; the rebuildable decision read model is instance-local.
CREATE TABLE direct_decision_work (
    command_id text PRIMARY KEY,
    revision bigserial NOT NULL
);
CREATE INDEX direct_decision_work_order ON direct_decision_work(revision,command_id);
CREATE INDEX directs_decision_current ON directs(current_command_id)
    WHERE NOT deleted AND state<>'archived' AND current_command_id IS NOT NULL;
CREATE FUNCTION factory_direct_decision_enqueue(id text) RETURNS void LANGUAGE sql AS $$
    INSERT INTO direct_decision_work(command_id) SELECT id WHERE id IS NOT NULL
    ON CONFLICT(command_id) DO UPDATE SET revision=excluded.revision
$$;
CREATE FUNCTION factory_direct_decision_source_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE source_command text;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP='DELETE' THEN source_command=OLD.command_id; ELSE source_command=NEW.command_id; END IF;
    IF EXISTS(SELECT 1 FROM directs WHERE current_command_id=source_command AND NOT deleted AND state<>'archived') THEN
        PERFORM factory_direct_decision_enqueue(source_command);
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER direct_decision_archive_dirty AFTER INSERT OR UPDATE OR DELETE ON archive_messages
    FOR EACH ROW EXECUTE FUNCTION factory_direct_decision_source_dirty();
CREATE TRIGGER direct_decision_progress_dirty AFTER INSERT OR UPDATE OF message_id,phase,summary_utf8 OR DELETE ON command_progress
    FOR EACH ROW EXECUTE FUNCTION factory_direct_decision_source_dirty();
CREATE FUNCTION factory_direct_decision_command_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS(SELECT 1 FROM directs WHERE current_command_id=NEW.id AND NOT deleted AND state<>'archived') THEN
        PERFORM factory_direct_decision_enqueue(NEW.id);
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER direct_decision_command_dirty AFTER UPDATE OF state ON commands
    FOR EACH ROW WHEN (OLD.state IS DISTINCT FROM NEW.state)
    EXECUTE FUNCTION factory_direct_decision_command_dirty();
CREATE FUNCTION factory_direct_decision_turn_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP<>'INSERT' THEN PERFORM factory_direct_decision_enqueue(OLD.current_command_id); END IF;
    IF TG_OP<>'DELETE' THEN PERFORM factory_direct_decision_enqueue(NEW.current_command_id); END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER direct_decision_turn_dirty AFTER INSERT OR UPDATE OF current_command_id,state,deleted OR DELETE ON directs
    FOR EACH ROW EXECUTE FUNCTION factory_direct_decision_turn_dirty();
