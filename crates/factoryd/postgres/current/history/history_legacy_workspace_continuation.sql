CREATE TABLE history_legacy_workspace_continuation (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'LegacyWorkspaceContinuation' CHECK(history_kind='LegacyWorkspaceContinuation'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    previous_command_present boolean,
    previous_command_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT previous_command_event_source OR (event_sequence IS NOT NULL AND previous_command_present IS TRUE)),
    previous_command_value bytea,
    CHECK(previous_command_present IS TRUE OR previous_command_value IS NULL),
    CHECK((NOT previous_command_event_source OR previous_command_value IS NULL) AND (previous_command_present IS NOT TRUE OR previous_command_event_source OR previous_command_value IS NOT NULL)),
    previous_session_present boolean,
    previous_session_value bytea,
    CHECK(previous_session_present IS TRUE OR previous_session_value IS NULL),
    CHECK(previous_session_present IS NOT TRUE OR previous_session_value IS NOT NULL)
);
CREATE FUNCTION history_legacy_workspace_continuation_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.previous_command_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.previous_command_event_source OR e.previous_command_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for LegacyWorkspaceContinuation', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_legacy_workspace_continuation
FOR EACH ROW EXECUTE FUNCTION history_legacy_workspace_continuation_sources_valid();
