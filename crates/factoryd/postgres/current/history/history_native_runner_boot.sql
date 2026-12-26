CREATE TABLE history_native_runner_boot (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'NativeRunnerBoot' CHECK(history_kind='NativeRunnerBoot'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    machine_present boolean,
    machine_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT machine_event_source OR (event_sequence IS NOT NULL AND machine_present IS TRUE)),
    machine_value bytea,
    CHECK(machine_present IS TRUE OR machine_value IS NULL),
    CHECK((NOT machine_event_source OR machine_value IS NULL) AND (machine_present IS NOT TRUE OR machine_event_source OR machine_value IS NOT NULL)),
    boot_present boolean,
    boot_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT boot_event_source OR (event_sequence IS NOT NULL AND boot_present IS TRUE)),
    boot_value bytea,
    CHECK(boot_present IS TRUE OR boot_value IS NULL),
    CHECK((NOT boot_event_source OR boot_value IS NULL) AND (boot_present IS NOT TRUE OR boot_event_source OR boot_value IS NOT NULL))
);
CREATE FUNCTION history_native_runner_boot_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.machine_event_source OR NEW.boot_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.machine_event_source OR e.boot_machine IS NOT NULL) AND (NOT NEW.boot_event_source OR e.boot_id IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for NativeRunnerBoot', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_native_runner_boot
FOR EACH ROW EXECUTE FUNCTION history_native_runner_boot_sources_valid();
