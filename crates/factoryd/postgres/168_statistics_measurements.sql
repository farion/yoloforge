ALTER TABLE statistics_native_events ADD COLUMN part integer NOT NULL DEFAULT 0 CHECK(part>=0);
ALTER TABLE statistics_native_events ADD COLUMN metric_version integer NOT NULL DEFAULT 0;
ALTER TABLE statistics_native_events DROP CONSTRAINT statistics_native_events_session_id_sequence_kind_origin_key;
ALTER TABLE statistics_native_events ADD UNIQUE(session_id,sequence,kind,origin,part);
ALTER TABLE statistics_native_files ADD COLUMN before_hash text;
ALTER TABLE statistics_native_files ADD COLUMN after_hash text;
ALTER TABLE statistics_native_files ADD COLUMN added bigint;
ALTER TABLE statistics_native_files ADD COLUMN removed bigint;
ALTER TABLE statistics_native_files ADD COLUMN "binary" boolean;
CREATE TABLE statistics_native_replay(
    event_id bigint PRIMARY KEY REFERENCES statistics_native_events(id) ON DELETE CASCADE
);
CREATE TABLE statistics_local_file_summaries(
    scope_kind text NOT NULL CHECK(scope_kind IN ('intent','chat')),
    scope_id text NOT NULL,
    runner_id text NOT NULL REFERENCES runner_identities(id),
    path text NOT NULL,
    revision numeric(20,0) NOT NULL,
    before_hash text NOT NULL,
    after_hash text NOT NULL,
    "binary" boolean NOT NULL,
    added bigint NOT NULL CHECK(added>=0),
    removed bigint NOT NULL CHECK(removed>=0),
    PRIMARY KEY(scope_kind,scope_id,runner_id,path)
);
