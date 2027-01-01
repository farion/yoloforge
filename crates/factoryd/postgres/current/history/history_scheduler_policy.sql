CREATE TABLE history_scheduler_policy (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'SchedulerPolicy' CHECK(history_kind='SchedulerPolicy'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    project_id_present boolean,
    project_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT project_id_event_source OR (event_sequence IS NOT NULL AND project_id_present IS TRUE)),
    project_id_value bytea,
    CHECK(project_id_present IS TRUE OR project_id_value IS NULL),
    CHECK((NOT project_id_event_source OR project_id_value IS NULL) AND (project_id_present IS NOT TRUE OR project_id_event_source OR project_id_value IS NOT NULL)),
    revision_present boolean,
    revision_value numeric(20,0),
    CHECK(revision_present IS TRUE OR revision_value IS NULL),
    CHECK(revision_present IS NOT TRUE OR revision_value IS NOT NULL),
    CHECK(revision_value BETWEEN 0 AND 18446744073709551615),
    enabled_present boolean,
    enabled_value boolean,
    CHECK(enabled_present IS TRUE OR enabled_value IS NULL),
    CHECK(enabled_present IS NOT TRUE OR enabled_value IS NOT NULL),
    runner_ids_present boolean,
    max_parallel_present boolean,
    max_parallel_value numeric(20,0),
    CHECK(max_parallel_present IS TRUE OR max_parallel_value IS NULL),
    CHECK(max_parallel_present IS NOT TRUE OR max_parallel_value IS NOT NULL),
    CHECK(max_parallel_value BETWEEN 0 AND 18446744073709551615),
    intent_order_present boolean
);
CREATE FUNCTION history_scheduler_policy_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.project_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.project_id_event_source OR e.project_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for SchedulerPolicy', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_scheduler_policy
FOR EACH ROW EXECUTE FUNCTION history_scheduler_policy_sources_valid();
