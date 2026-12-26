CREATE TABLE history_runtime_binding (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'RuntimeBinding' CHECK(history_kind='RuntimeBinding'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    command_id_present boolean,
    command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT command_id_event_source OR (event_sequence IS NOT NULL AND command_id_present IS TRUE)),
    command_id_value bytea,
    CHECK(command_id_present IS TRUE OR command_id_value IS NULL),
    CHECK((NOT command_id_event_source OR command_id_value IS NULL) AND (command_id_present IS NOT TRUE OR command_id_event_source OR command_id_value IS NOT NULL)),
    stream_id_present boolean,
    stream_id_value bytea,
    CHECK(stream_id_present IS TRUE OR stream_id_value IS NULL),
    CHECK(stream_id_present IS NOT TRUE OR stream_id_value IS NOT NULL),
    runner_id_present boolean,
    runner_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT runner_id_event_source OR (event_sequence IS NOT NULL AND runner_id_present IS TRUE)),
    runner_id_value bytea,
    CHECK(runner_id_present IS TRUE OR runner_id_value IS NULL),
    CHECK((NOT runner_id_event_source OR runner_id_value IS NULL) AND (runner_id_present IS NOT TRUE OR runner_id_event_source OR runner_id_value IS NOT NULL)),
    ownership_epoch_present boolean,
    ownership_epoch_value numeric(20,0),
    CHECK(ownership_epoch_present IS TRUE OR ownership_epoch_value IS NULL),
    CHECK(ownership_epoch_present IS NOT TRUE OR ownership_epoch_value IS NOT NULL),
    CHECK(ownership_epoch_value BETWEEN 0 AND 18446744073709551615),
    runtime_present boolean,
    runtime_container_id_present boolean,
    runtime_container_id_value bytea,
    CHECK(runtime_container_id_present IS TRUE OR runtime_container_id_value IS NULL),
    CHECK(runtime_container_id_present IS NOT TRUE OR runtime_container_id_value IS NOT NULL),
    runtime_started_at_present boolean,
    runtime_started_at_value bytea,
    CHECK(runtime_started_at_present IS TRUE OR runtime_started_at_value IS NULL),
    CHECK(runtime_started_at_present IS NOT TRUE OR runtime_started_at_value IS NOT NULL),
    daemon_id_present boolean,
    daemon_id_value bytea,
    CHECK(daemon_id_present IS TRUE OR daemon_id_value IS NULL),
    CHECK(daemon_id_present IS NOT TRUE OR daemon_id_value IS NOT NULL),
    endpoint_present boolean,
    endpoint_value bytea,
    CHECK(endpoint_present IS TRUE OR endpoint_value IS NULL),
    CHECK(endpoint_present IS NOT TRUE OR endpoint_value IS NOT NULL),
    workspace_present boolean,
    workspace_value bytea,
    CHECK(workspace_present IS TRUE OR workspace_value IS NULL),
    CHECK(workspace_present IS NOT TRUE OR workspace_value IS NOT NULL)
);
CREATE FUNCTION history_runtime_binding_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.command_id_event_source OR NEW.runner_id_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL) AND (NOT NEW.runner_id_event_source OR e.runner_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for RuntimeBinding', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_runtime_binding
FOR EACH ROW EXECUTE FUNCTION history_runtime_binding_sources_valid();
