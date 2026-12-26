CREATE TABLE history_supervisor_policy (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'SupervisorPolicy' CHECK(history_kind='SupervisorPolicy'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    project_id_present boolean,
    project_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT project_id_event_source OR (event_sequence IS NOT NULL AND project_id_present IS TRUE)),
    project_id_value bytea,
    CHECK(project_id_present IS TRUE OR project_id_value IS NULL),
    CHECK((NOT project_id_event_source OR project_id_value IS NULL) AND (project_id_present IS NOT TRUE OR project_id_event_source OR project_id_value IS NOT NULL)),
    stream_id_present boolean,
    stream_id_value bytea,
    CHECK(stream_id_present IS TRUE OR stream_id_value IS NULL),
    CHECK(stream_id_present IS NOT TRUE OR stream_id_value IS NOT NULL),
    revision_present boolean,
    revision_value numeric(20,0),
    CHECK(revision_present IS TRUE OR revision_value IS NULL),
    CHECK(revision_present IS NOT TRUE OR revision_value IS NOT NULL),
    CHECK(revision_value BETWEEN 0 AND 18446744073709551615),
    enabled_present boolean,
    enabled_value boolean,
    CHECK(enabled_present IS TRUE OR enabled_value IS NULL),
    CHECK(enabled_present IS NOT TRUE OR enabled_value IS NOT NULL),
    remaining_evaluations_present boolean,
    remaining_evaluations_value numeric(20,0),
    CHECK(remaining_evaluations_present IS TRUE OR remaining_evaluations_value IS NULL),
    CHECK(remaining_evaluations_present IS NOT TRUE OR remaining_evaluations_value IS NOT NULL),
    CHECK(remaining_evaluations_value BETWEEN 0 AND 18446744073709551615),
    interval_seconds_present boolean,
    interval_seconds_value numeric(20,0),
    CHECK(interval_seconds_present IS TRUE OR interval_seconds_value IS NULL),
    CHECK(interval_seconds_present IS NOT TRUE OR interval_seconds_value IS NOT NULL),
    CHECK(interval_seconds_value BETWEEN 0 AND 18446744073709551615),
    next_unix_ms_present boolean,
    next_unix_ms_value numeric(20,0),
    CHECK(next_unix_ms_present IS TRUE OR next_unix_ms_value IS NULL),
    CHECK(next_unix_ms_present IS NOT TRUE OR next_unix_ms_value IS NOT NULL),
    CHECK(next_unix_ms_value BETWEEN 0 AND 18446744073709551615)
);
CREATE FUNCTION history_supervisor_policy_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.project_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.project_id_event_source OR e.project_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for SupervisorPolicy', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_supervisor_policy
FOR EACH ROW EXECUTE FUNCTION history_supervisor_policy_sources_valid();
