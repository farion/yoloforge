-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_legacy_workspace_continuation (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'LegacyWorkspaceContinuation' CHECK(history_kind='LegacyWorkspaceContinuation'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    previous_command_present boolean,
    previous_command_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT previous_command_event_source OR (event_sequence IS NOT NULL AND previous_command_present IS TRUE)),
    previous_command_value bytea,
    CHECK(previous_command_present IS TRUE OR previous_command_value IS NULL),
    CHECK((NOT previous_command_event_source OR previous_command_value IS NULL) AND (previous_command_present IS NOT TRUE OR previous_command_event_source OR previous_command_value IS NOT NULL)),
    previous_session_present boolean,
    previous_session_value bytea,
    CHECK(previous_session_present IS TRUE OR previous_session_value IS NULL),
    CHECK(previous_session_present IS NOT TRUE OR previous_session_value IS NOT NULL)
);
