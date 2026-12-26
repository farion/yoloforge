CREATE TABLE history_purge_blocked_evidence (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'PurgeBlockedEvidence' CHECK(history_kind='PurgeBlockedEvidence'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    ticket_id_present boolean,
    ticket_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT ticket_id_event_source OR (event_sequence IS NOT NULL AND ticket_id_present IS TRUE)),
    ticket_id_value bytea,
    CHECK(ticket_id_present IS TRUE OR ticket_id_value IS NULL),
    CHECK((NOT ticket_id_event_source OR ticket_id_value IS NULL) AND (ticket_id_present IS NOT TRUE OR ticket_id_event_source OR ticket_id_value IS NOT NULL)),
    blocker_present boolean,
    blocker_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT blocker_event_source OR (event_sequence IS NOT NULL AND blocker_present IS TRUE)),
    blocker_value bytea,
    CHECK(blocker_present IS TRUE OR blocker_value IS NULL),
    CHECK((NOT blocker_event_source OR blocker_value IS NULL) AND (blocker_present IS NOT TRUE OR blocker_event_source OR blocker_value IS NOT NULL)),
    solution_present boolean,
    solution_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT solution_event_source OR (event_sequence IS NOT NULL AND solution_present IS TRUE)),
    solution_value bytea,
    CHECK(solution_present IS TRUE OR solution_value IS NULL),
    CHECK((NOT solution_event_source OR solution_value IS NULL) AND (solution_present IS NOT TRUE OR solution_event_source OR solution_value IS NOT NULL))
);
CREATE FUNCTION history_purge_blocked_evidence_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.ticket_id_event_source OR NEW.blocker_event_source OR NEW.solution_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.ticket_id_event_source OR e.ticket_id IS NOT NULL) AND (NOT NEW.blocker_event_source OR e.reason IS NOT NULL) AND (NOT NEW.solution_event_source OR e.solution IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for PurgeBlockedEvidence', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_purge_blocked_evidence
FOR EACH ROW EXECUTE FUNCTION history_purge_blocked_evidence_sources_valid();
