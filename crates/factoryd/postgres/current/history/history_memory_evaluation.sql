CREATE TABLE history_memory_evaluation (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'MemoryEvaluation' CHECK(history_kind='MemoryEvaluation'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    source_command_id_present boolean,
    source_command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT source_command_id_event_source OR (event_sequence IS NOT NULL AND source_command_id_present IS TRUE)),
    source_command_id_value bytea,
    CHECK(source_command_id_present IS TRUE OR source_command_id_value IS NULL),
    CHECK((NOT source_command_id_event_source OR source_command_id_value IS NULL) AND (source_command_id_present IS NOT TRUE OR source_command_id_event_source OR source_command_id_value IS NOT NULL)),
    command_id_present boolean,
    command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT command_id_event_source OR (event_sequence IS NOT NULL AND command_id_present IS TRUE)),
    command_id_value bytea,
    CHECK(command_id_present IS TRUE OR command_id_value IS NULL),
    CHECK((NOT command_id_event_source OR command_id_value IS NULL) AND (command_id_present IS NOT TRUE OR command_id_event_source OR command_id_value IS NOT NULL)),
    outcome_present boolean,
    outcome_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT outcome_event_source OR (event_sequence IS NOT NULL AND outcome_present IS TRUE)),
    outcome_value bytea,
    CHECK(outcome_present IS TRUE OR outcome_value IS NULL),
    CHECK((NOT outcome_event_source OR outcome_value IS NULL) AND (outcome_present IS NOT TRUE OR outcome_event_source OR outcome_value IS NOT NULL)),
    knowledge_id_present boolean,
    knowledge_id_value bytea,
    CHECK(knowledge_id_present IS TRUE OR knowledge_id_value IS NULL),
    CHECK(knowledge_id_present IS NOT TRUE OR knowledge_id_value IS NOT NULL),
    candidates_present boolean
);
CREATE FUNCTION history_memory_evaluation_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.source_command_id_event_source OR NEW.command_id_event_source OR NEW.outcome_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.source_command_id_event_source OR e.source_command_id IS NOT NULL) AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL) AND (NOT NEW.outcome_event_source OR e.outcome IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for MemoryEvaluation', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_memory_evaluation
FOR EACH ROW EXECUTE FUNCTION history_memory_evaluation_sources_valid();
