CREATE TABLE history_release (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'Release' CHECK(history_kind='Release'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    id_present boolean,
    id_value bytea,
    CHECK(id_present IS TRUE OR id_value IS NULL),
    CHECK(id_present IS NOT TRUE OR id_value IS NOT NULL),
    project_present boolean,
    project_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT project_event_source OR (event_sequence IS NOT NULL AND project_present IS TRUE)),
    project_value bytea,
    CHECK(project_present IS TRUE OR project_value IS NULL),
    CHECK((NOT project_event_source OR project_value IS NULL) AND (project_present IS NOT TRUE OR project_event_source OR project_value IS NOT NULL)),
    runner_present boolean,
    runner_value bytea,
    CHECK(runner_present IS TRUE OR runner_value IS NULL),
    CHECK(runner_present IS NOT TRUE OR runner_value IS NOT NULL),
    status_present boolean,
    status_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT status_event_source OR (event_sequence IS NOT NULL AND status_present IS TRUE)),
    status_value bytea,
    CHECK(status_present IS TRUE OR status_value IS NULL),
    CHECK((NOT status_event_source OR status_value IS NULL) AND (status_present IS NOT TRUE OR status_event_source OR status_value IS NOT NULL)),
    cancel_requested_present boolean,
    cancel_requested_value boolean,
    CHECK(cancel_requested_present IS TRUE OR cancel_requested_value IS NULL),
    CHECK(cancel_requested_present IS NOT TRUE OR cancel_requested_value IS NOT NULL),
    started_unix_ms_present boolean,
    started_unix_ms_value numeric(20,0),
    CHECK(started_unix_ms_present IS TRUE OR started_unix_ms_value IS NULL),
    CHECK(started_unix_ms_present IS NOT TRUE OR started_unix_ms_value IS NOT NULL),
    CHECK(started_unix_ms_value BETWEEN 0 AND 18446744073709551615),
    finished_unix_ms_present boolean,
    finished_unix_ms_value numeric(20,0),
    CHECK(finished_unix_ms_present IS TRUE OR finished_unix_ms_value IS NULL),
    CHECK(finished_unix_ms_present IS NOT TRUE OR finished_unix_ms_value IS NOT NULL),
    CHECK(finished_unix_ms_value BETWEEN 0 AND 18446744073709551615),
    script_present boolean,
    script_value bytea,
    CHECK(script_present IS TRUE OR script_value IS NULL),
    CHECK(script_present IS NOT TRUE OR script_value IS NOT NULL),
    checkout_commit_present boolean,
    checkout_commit_value bytea,
    CHECK(checkout_commit_present IS TRUE OR checkout_commit_value IS NULL),
    CHECK(checkout_commit_present IS NOT TRUE OR checkout_commit_value IS NOT NULL),
    checkout_dirty_present boolean,
    checkout_dirty_value boolean,
    CHECK(checkout_dirty_present IS TRUE OR checkout_dirty_value IS NULL),
    CHECK(checkout_dirty_present IS NOT TRUE OR checkout_dirty_value IS NOT NULL),
    tag_present boolean,
    tag_value bytea,
    CHECK(tag_present IS TRUE OR tag_value IS NULL),
    CHECK(tag_present IS NOT TRUE OR tag_value IS NOT NULL),
    attributes_present boolean
);
CREATE FUNCTION history_release_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.project_event_source OR NEW.status_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.project_event_source OR e.project_id IS NOT NULL) AND (NOT NEW.status_event_source OR e.entity_state IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for Release', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_release
FOR EACH ROW EXECUTE FUNCTION history_release_sources_valid();
