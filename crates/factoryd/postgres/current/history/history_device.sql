CREATE TABLE history_device (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'Device' CHECK(history_kind='Device'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    id_present boolean,
    id_value bytea,
    CHECK(id_present IS TRUE OR id_value IS NULL),
    CHECK(id_present IS NOT TRUE OR id_value IS NOT NULL),
    name_present boolean,
    name_value bytea,
    CHECK(name_present IS TRUE OR name_value IS NULL),
    CHECK(name_present IS NOT TRUE OR name_value IS NOT NULL),
    role_present boolean,
    role_value bytea,
    CHECK(role_present IS TRUE OR role_value IS NULL),
    CHECK(role_present IS NOT TRUE OR role_value IS NOT NULL),
    runner_id_present boolean,
    runner_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT runner_id_event_source OR (event_sequence IS NOT NULL AND runner_id_present IS TRUE)),
    runner_id_value bytea,
    CHECK(runner_id_present IS TRUE OR runner_id_value IS NULL),
    CHECK((NOT runner_id_event_source OR runner_id_value IS NULL) AND (runner_id_present IS NOT TRUE OR runner_id_event_source OR runner_id_value IS NOT NULL)),
    created_unix_ms_present boolean,
    created_unix_ms_value numeric(20,0),
    CHECK(created_unix_ms_present IS TRUE OR created_unix_ms_value IS NULL),
    CHECK(created_unix_ms_present IS NOT TRUE OR created_unix_ms_value IS NOT NULL),
    CHECK(created_unix_ms_value BETWEEN 0 AND 18446744073709551615),
    revoked_present boolean,
    revoked_value boolean,
    CHECK(revoked_present IS TRUE OR revoked_value IS NULL),
    CHECK(revoked_present IS NOT TRUE OR revoked_value IS NOT NULL)
);
CREATE FUNCTION history_device_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.runner_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.runner_id_event_source OR e.runner_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for Device', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_device
FOR EACH ROW EXECUTE FUNCTION history_device_sources_valid();
