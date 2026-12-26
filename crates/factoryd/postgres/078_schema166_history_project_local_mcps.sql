-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_project_local_mcps (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'ProjectLocalMcps' CHECK(history_kind='ProjectLocalMcps'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    revision_present boolean,
    revision_value numeric(20,0),
    CHECK(revision_present IS TRUE OR revision_value IS NULL),
    CHECK(revision_present IS NOT TRUE OR revision_value IS NOT NULL),
    CHECK(revision_value BETWEEN 0 AND 18446744073709551615),
    required_present boolean,
    optional_present boolean
);
