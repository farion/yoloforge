CREATE OR REPLACE FUNCTION history_chat_admin_mutation_event_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.reason_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.reason_event_source OR e.reason IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for ChatAdminMutationEvent', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
DROP TRIGGER IF EXISTS historical_sources_present ON history_chat_admin_mutation_event;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_chat_admin_mutation_event
FOR EACH ROW EXECUTE FUNCTION history_chat_admin_mutation_event_sources_valid();
