CREATE TABLE history_intent_action_evidence (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'IntentActionEvidence' CHECK(history_kind='IntentActionEvidence'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    action_present boolean,
    action_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT action_event_source OR (event_sequence IS NOT NULL AND action_present IS TRUE)),
    action_value bytea,
    CHECK(action_present IS TRUE OR action_value IS NULL),
    CHECK((NOT action_event_source OR action_value IS NULL) AND (action_present IS NOT TRUE OR action_event_source OR action_value IS NOT NULL)),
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
    request_id_present boolean,
    request_id_value bytea,
    CHECK(request_id_present IS TRUE OR request_id_value IS NULL),
    CHECK(request_id_present IS NOT TRUE OR request_id_value IS NOT NULL),
    device_id_present boolean,
    device_id_value bytea,
    CHECK(device_id_present IS TRUE OR device_id_value IS NULL),
    CHECK(device_id_present IS NOT TRUE OR device_id_value IS NOT NULL)
);
CREATE FUNCTION history_intent_action_evidence_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.action_event_source OR NEW.previous_command_event_source OR NEW.command_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.action_event_source OR e.action IS NOT NULL) AND (NOT NEW.previous_command_event_source OR e.previous_command_id IS NOT NULL) AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for IntentActionEvidence', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_intent_action_evidence
FOR EACH ROW EXECUTE FUNCTION history_intent_action_evidence_sources_valid();
