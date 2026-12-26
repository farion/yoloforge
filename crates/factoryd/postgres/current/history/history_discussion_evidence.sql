CREATE TABLE history_discussion_evidence (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'DiscussionEvidence' CHECK(history_kind='DiscussionEvidence'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    previous_root_present boolean,
    previous_root_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT previous_root_event_source OR (event_sequence IS NOT NULL AND previous_root_present IS TRUE)),
    previous_root_value bytea,
    CHECK(previous_root_present IS TRUE OR previous_root_value IS NULL),
    CHECK((NOT previous_root_event_source OR previous_root_value IS NULL) AND (previous_root_present IS NOT TRUE OR previous_root_event_source OR previous_root_value IS NOT NULL)),
    previous_command_present boolean,
    previous_command_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT previous_command_event_source OR (event_sequence IS NOT NULL AND previous_command_present IS TRUE)),
    previous_command_value bytea,
    CHECK(previous_command_present IS TRUE OR previous_command_value IS NULL),
    CHECK((NOT previous_command_event_source OR previous_command_value IS NULL) AND (previous_command_present IS NOT TRUE OR previous_command_event_source OR previous_command_value IS NOT NULL)),
    turns_present boolean,
    followup_present boolean,
    followup_request_id_present boolean,
    followup_request_id_value bytea,
    CHECK(followup_request_id_present IS TRUE OR followup_request_id_value IS NULL),
    CHECK(followup_request_id_present IS NOT TRUE OR followup_request_id_value IS NOT NULL),
    followup_prompt_present boolean,
    followup_prompt_value bytea,
    CHECK(followup_prompt_present IS TRUE OR followup_prompt_value IS NULL),
    CHECK(followup_prompt_present IS NOT TRUE OR followup_prompt_value IS NOT NULL),
    followup_images_present boolean,
    followup_files_present boolean,
    followup___yoloforge_deleted_inputs_v1_present boolean
);
CREATE FUNCTION history_discussion_evidence_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.previous_root_event_source OR NEW.previous_command_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.previous_root_event_source OR e.previous_root_id IS NOT NULL) AND (NOT NEW.previous_command_event_source OR e.previous_command_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for DiscussionEvidence', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_discussion_evidence
FOR EACH ROW EXECUTE FUNCTION history_discussion_evidence_sources_valid();
