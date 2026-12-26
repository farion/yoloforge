CREATE TABLE history_publication_approval_evidence (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'PublicationApprovalEvidence' CHECK(history_kind='PublicationApprovalEvidence'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    command_id_present boolean,
    command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT command_id_event_source OR (event_sequence IS NOT NULL AND command_id_present IS TRUE)),
    command_id_value bytea,
    CHECK(command_id_present IS TRUE OR command_id_value IS NULL),
    CHECK((NOT command_id_event_source OR command_id_value IS NULL) AND (command_id_present IS NOT TRUE OR command_id_event_source OR command_id_value IS NOT NULL)),
    source_command_id_present boolean,
    source_command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT source_command_id_event_source OR (event_sequence IS NOT NULL AND source_command_id_present IS TRUE)),
    source_command_id_value bytea,
    CHECK(source_command_id_present IS TRUE OR source_command_id_value IS NULL),
    CHECK((NOT source_command_id_event_source OR source_command_id_value IS NULL) AND (source_command_id_present IS NOT TRUE OR source_command_id_event_source OR source_command_id_value IS NOT NULL)),
    device_id_present boolean,
    device_id_value bytea,
    CHECK(device_id_present IS TRUE OR device_id_value IS NULL),
    CHECK(device_id_present IS NOT TRUE OR device_id_value IS NOT NULL),
    request_id_present boolean,
    request_id_value bytea,
    CHECK(request_id_present IS TRUE OR request_id_value IS NULL),
    CHECK(request_id_present IS NOT TRUE OR request_id_value IS NOT NULL),
    retry_of_present boolean,
    retry_of_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT retry_of_event_source OR (event_sequence IS NOT NULL AND retry_of_present IS TRUE)),
    retry_of_value bytea,
    CHECK(retry_of_present IS TRUE OR retry_of_value IS NULL),
    CHECK((NOT retry_of_event_source OR retry_of_value IS NULL) AND (retry_of_present IS NOT TRUE OR retry_of_event_source OR retry_of_value IS NOT NULL))
);
CREATE FUNCTION history_publication_approval_evidence_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.command_id_event_source OR NEW.source_command_id_event_source OR NEW.retry_of_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL) AND (NOT NEW.source_command_id_event_source OR e.source_command_id IS NOT NULL) AND (NOT NEW.retry_of_event_source OR e.retry_of_command_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for PublicationApprovalEvidence', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_publication_approval_evidence
FOR EACH ROW EXECUTE FUNCTION history_publication_approval_evidence_sources_valid();
