CREATE TABLE history_compaction (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'Compaction' CHECK(history_kind='Compaction'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    request_id_present boolean,
    request_id_value bytea,
    CHECK(request_id_present IS TRUE OR request_id_value IS NULL),
    CHECK(request_id_present IS NOT TRUE OR request_id_value IS NOT NULL),
    command_id_present boolean,
    command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT command_id_event_source OR (event_sequence IS NOT NULL AND command_id_present IS TRUE)),
    command_id_value bytea,
    CHECK(command_id_present IS TRUE OR command_id_value IS NULL),
    CHECK((NOT command_id_event_source OR command_id_value IS NULL) AND (command_id_present IS NOT TRUE OR command_id_event_source OR command_id_value IS NOT NULL)),
    session_id_present boolean,
    session_id_value bytea,
    CHECK(session_id_present IS TRUE OR session_id_value IS NULL),
    CHECK(session_id_present IS NOT TRUE OR session_id_value IS NOT NULL),
    message_id_present boolean,
    message_id_value bytea,
    CHECK(message_id_present IS TRUE OR message_id_value IS NULL),
    CHECK(message_id_present IS NOT TRUE OR message_id_value IS NOT NULL),
    reason_present boolean,
    reason_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT reason_event_source OR (event_sequence IS NOT NULL AND reason_present IS TRUE)),
    reason_value bytea,
    CHECK(reason_present IS TRUE OR reason_value IS NULL),
    CHECK((NOT reason_event_source OR reason_value IS NULL) AND (reason_present IS NOT TRUE OR reason_event_source OR reason_value IS NOT NULL)),
    revision_present boolean,
    revision_value numeric(20,0),
    CHECK(revision_present IS TRUE OR revision_value IS NULL),
    CHECK(revision_present IS NOT TRUE OR revision_value IS NOT NULL),
    CHECK(revision_value BETWEEN 0 AND 18446744073709551615),
    state_present boolean,
    state_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT state_event_source OR (event_sequence IS NOT NULL AND state_present IS TRUE)),
    state_value bytea,
    CHECK(state_present IS TRUE OR state_value IS NULL),
    CHECK((NOT state_event_source OR state_value IS NULL) AND (state_present IS NOT TRUE OR state_event_source OR state_value IS NOT NULL)),
    summary_present boolean,
    summary_value bytea,
    CHECK(summary_present IS TRUE OR summary_value IS NULL),
    CHECK(summary_present IS NOT TRUE OR summary_value IS NOT NULL)
);
CREATE FUNCTION history_compaction_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.command_id_event_source OR NEW.reason_event_source OR NEW.state_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL) AND (NOT NEW.reason_event_source OR e.reason IS NOT NULL) AND (NOT NEW.state_event_source OR e.entity_state IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for Compaction', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_compaction
FOR EACH ROW EXECUTE FUNCTION history_compaction_sources_valid();
