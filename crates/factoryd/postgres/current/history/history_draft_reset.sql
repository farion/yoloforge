CREATE TABLE history_draft_reset (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'DraftReset' CHECK(history_kind='DraftReset'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    request_id_present boolean,
    request_id_value bytea,
    CHECK(request_id_present IS TRUE OR request_id_value IS NULL),
    CHECK(request_id_present IS NOT TRUE OR request_id_value IS NOT NULL),
    ticket_id_present boolean,
    ticket_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT ticket_id_event_source OR (event_sequence IS NOT NULL AND ticket_id_present IS TRUE)),
    ticket_id_value bytea,
    CHECK(ticket_id_present IS TRUE OR ticket_id_value IS NULL),
    CHECK((NOT ticket_id_event_source OR ticket_id_value IS NULL) AND (ticket_id_present IS NOT TRUE OR ticket_id_event_source OR ticket_id_value IS NOT NULL)),
    command_id_present boolean,
    command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT command_id_event_source OR (event_sequence IS NOT NULL AND command_id_present IS TRUE)),
    command_id_value bytea,
    CHECK(command_id_present IS TRUE OR command_id_value IS NULL),
    CHECK((NOT command_id_event_source OR command_id_value IS NULL) AND (command_id_present IS NOT TRUE OR command_id_event_source OR command_id_value IS NOT NULL)),
    root_id_present boolean,
    root_id_value bytea,
    CHECK(root_id_present IS TRUE OR root_id_value IS NULL),
    CHECK(root_id_present IS NOT TRUE OR root_id_value IS NOT NULL),
    stream_id_present boolean,
    stream_id_value bytea,
    CHECK(stream_id_present IS TRUE OR stream_id_value IS NULL),
    CHECK(stream_id_present IS NOT TRUE OR stream_id_value IS NOT NULL),
    ownership_epoch_present boolean,
    ownership_epoch_value numeric(20,0),
    CHECK(ownership_epoch_present IS TRUE OR ownership_epoch_value IS NULL),
    CHECK(ownership_epoch_present IS NOT TRUE OR ownership_epoch_value IS NOT NULL),
    CHECK(ownership_epoch_value BETWEEN 0 AND 18446744073709551615),
    merger_commands_present boolean
);
CREATE FUNCTION history_draft_reset_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.ticket_id_event_source OR NEW.command_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.ticket_id_event_source OR e.ticket_id IS NOT NULL) AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for DraftReset', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_draft_reset
FOR EACH ROW EXECUTE FUNCTION history_draft_reset_sources_valid();
