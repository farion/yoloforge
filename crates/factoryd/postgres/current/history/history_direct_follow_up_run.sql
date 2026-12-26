CREATE TABLE history_direct_follow_up_run (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'DirectFollowUpRun' CHECK(history_kind='DirectFollowUpRun'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    command_id_present boolean,
    command_id_value bytea,
    CHECK(command_id_present IS TRUE OR command_id_value IS NULL),
    CHECK(command_id_present IS NOT TRUE OR command_id_value IS NOT NULL)
);

