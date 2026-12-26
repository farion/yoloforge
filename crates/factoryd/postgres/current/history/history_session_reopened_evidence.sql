CREATE TABLE history_session_reopened_evidence (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'SessionReopenedEvidence' CHECK(history_kind='SessionReopenedEvidence'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    root_command_id_present boolean,
    root_command_id_value bytea,
    CHECK(root_command_id_present IS TRUE OR root_command_id_value IS NULL),
    CHECK(root_command_id_present IS NOT TRUE OR root_command_id_value IS NOT NULL),
    ticket_id_present boolean,
    ticket_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT ticket_id_event_source OR (event_sequence IS NOT NULL AND ticket_id_present IS TRUE)),
    ticket_id_value bytea,
    CHECK(ticket_id_present IS TRUE OR ticket_id_value IS NULL),
    CHECK((NOT ticket_id_event_source OR ticket_id_value IS NULL) AND (ticket_id_present IS NOT TRUE OR ticket_id_event_source OR ticket_id_value IS NOT NULL)),
    session_id_present boolean,
    session_id_value bytea,
    CHECK(session_id_present IS TRUE OR session_id_value IS NULL),
    CHECK(session_id_present IS NOT TRUE OR session_id_value IS NOT NULL)
);
CREATE FUNCTION history_session_reopened_evidence_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.ticket_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.ticket_id_event_source OR e.ticket_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for SessionReopenedEvidence', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_session_reopened_evidence
FOR EACH ROW EXECUTE FUNCTION history_session_reopened_evidence_sources_valid();
