-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_legacy_session_worktree (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'LegacySessionWorktree' CHECK(history_kind='LegacySessionWorktree'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    previous_present boolean,
    previous_value bytea,
    CHECK(previous_present IS TRUE OR previous_value IS NULL),
    CHECK(previous_present IS NOT TRUE OR previous_value IS NOT NULL),
    root_present boolean,
    root_value bytea,
    CHECK(root_present IS TRUE OR root_value IS NULL),
    CHECK(root_present IS NOT TRUE OR root_value IS NOT NULL),
    stream_id_present boolean,
    stream_id_value bytea,
    CHECK(stream_id_present IS TRUE OR stream_id_value IS NULL),
    CHECK(stream_id_present IS NOT TRUE OR stream_id_value IS NOT NULL)
);
