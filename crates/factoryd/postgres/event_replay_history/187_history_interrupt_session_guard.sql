CREATE OR REPLACE FUNCTION history_interrupt_session_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.command_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for InterruptSession', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
DROP TRIGGER IF EXISTS historical_sources_present ON history_interrupt_session;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_interrupt_session
FOR EACH ROW EXECUTE FUNCTION history_interrupt_session_sources_valid();
