CREATE TABLE history_legacy_validation_approval (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'LegacyValidationApproval' CHECK(history_kind='LegacyValidationApproval'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    source_command_id_present boolean,
    source_command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT source_command_id_event_source OR (event_sequence IS NOT NULL AND source_command_id_present IS TRUE)),
    source_command_id_value bytea,
    CHECK(source_command_id_present IS TRUE OR source_command_id_value IS NULL),
    CHECK((NOT source_command_id_event_source OR source_command_id_value IS NULL) AND (source_command_id_present IS NOT TRUE OR source_command_id_event_source OR source_command_id_value IS NOT NULL)),
    reviewer_id_present boolean,
    reviewer_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT reviewer_id_event_source OR (event_sequence IS NOT NULL AND reviewer_id_present IS TRUE)),
    reviewer_id_value bytea,
    CHECK(reviewer_id_present IS TRUE OR reviewer_id_value IS NULL),
    CHECK((NOT reviewer_id_event_source OR reviewer_id_value IS NULL) AND (reviewer_id_present IS NOT TRUE OR reviewer_id_event_source OR reviewer_id_value IS NOT NULL)),
    limit_present boolean,
    limit_value numeric(20,0),
    CHECK(limit_present IS TRUE OR limit_value IS NULL),
    CHECK(limit_present IS NOT TRUE OR limit_value IS NOT NULL),
    CHECK(limit_value BETWEEN 0 AND 18446744073709551615)
);
CREATE FUNCTION history_legacy_validation_approval_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.source_command_id_event_source OR NEW.reviewer_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.source_command_id_event_source OR e.source_command_id IS NOT NULL) AND (NOT NEW.reviewer_id_event_source OR e.reviewer_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for LegacyValidationApproval', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_legacy_validation_approval
FOR EACH ROW EXECUTE FUNCTION history_legacy_validation_approval_sources_valid();
