CREATE TABLE history_publication_retry_evidence (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'PublicationRetryEvidence' CHECK(history_kind='PublicationRetryEvidence'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    previous_command_present boolean,
    previous_command_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT previous_command_event_source OR (event_sequence IS NOT NULL AND previous_command_present IS TRUE)),
    previous_command_value bytea,
    CHECK(previous_command_present IS TRUE OR previous_command_value IS NULL),
    CHECK((NOT previous_command_event_source OR previous_command_value IS NULL) AND (previous_command_present IS NOT TRUE OR previous_command_event_source OR previous_command_value IS NOT NULL)),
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
    merger_present boolean,
    merger_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT merger_event_source OR (event_sequence IS NOT NULL AND merger_present IS TRUE)),
    merger_value boolean,
    CHECK(merger_present IS TRUE OR merger_value IS NULL),
    CHECK((NOT merger_event_source OR merger_value IS NULL) AND (merger_present IS NOT TRUE OR merger_event_source OR merger_value IS NOT NULL)),
    checkout_recovery_source_present boolean,
    checkout_recovery_source_value bytea,
    CHECK(checkout_recovery_source_present IS TRUE OR checkout_recovery_source_value IS NULL),
    CHECK(checkout_recovery_source_present IS NOT TRUE OR checkout_recovery_source_value IS NOT NULL)
);
CREATE FUNCTION history_publication_retry_evidence_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.previous_command_event_source OR NEW.command_id_event_source OR NEW.source_command_id_event_source OR NEW.merger_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.previous_command_event_source OR e.previous_command_id IS NOT NULL) AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL) AND (NOT NEW.source_command_id_event_source OR e.source_command_id IS NOT NULL) AND (NOT NEW.merger_event_source OR e.bool_flag IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for PublicationRetryEvidence', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_publication_retry_evidence
FOR EACH ROW EXECUTE FUNCTION history_publication_retry_evidence_sources_valid();
