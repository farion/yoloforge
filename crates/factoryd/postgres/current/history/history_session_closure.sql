CREATE TABLE history_session_closure (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'SessionClosure' CHECK(history_kind='SessionClosure'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    request_id_present boolean,
    request_id_value bytea,
    CHECK(request_id_present IS TRUE OR request_id_value IS NULL),
    CHECK(request_id_present IS NOT TRUE OR request_id_value IS NOT NULL),
    root_command_id_present boolean,
    root_command_id_value bytea,
    CHECK(root_command_id_present IS TRUE OR root_command_id_value IS NULL),
    CHECK(root_command_id_present IS NOT TRUE OR root_command_id_value IS NOT NULL),
    last_command_id_present boolean,
    last_command_id_value bytea,
    CHECK(last_command_id_present IS TRUE OR last_command_id_value IS NULL),
    CHECK(last_command_id_present IS NOT TRUE OR last_command_id_value IS NOT NULL),
    session_id_present boolean,
    session_id_value bytea,
    CHECK(session_id_present IS TRUE OR session_id_value IS NULL),
    CHECK(session_id_present IS NOT TRUE OR session_id_value IS NOT NULL),
    reason_present boolean,
    reason_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT reason_event_source OR (event_sequence IS NOT NULL AND reason_present IS TRUE)),
    reason_value bytea,
    CHECK(reason_present IS TRUE OR reason_value IS NULL),
    CHECK((NOT reason_event_source OR reason_value IS NULL) AND (reason_present IS NOT TRUE OR reason_event_source OR reason_value IS NOT NULL)),
    closed_unix_ms_present boolean,
    closed_unix_ms_value numeric(20,0),
    CHECK(closed_unix_ms_present IS TRUE OR closed_unix_ms_value IS NULL),
    CHECK(closed_unix_ms_present IS NOT TRUE OR closed_unix_ms_value IS NOT NULL),
    CHECK(closed_unix_ms_value BETWEEN 0 AND 18446744073709551615)
);
CREATE FUNCTION history_session_closure_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.reason_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.reason_event_source OR e.reason IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for SessionClosure', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_session_closure
FOR EACH ROW EXECUTE FUNCTION history_session_closure_sources_valid();
