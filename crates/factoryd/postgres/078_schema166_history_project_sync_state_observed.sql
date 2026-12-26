-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_project_sync_state_observed (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_project_sync_state(version_id) ON DELETE CASCADE,
    UNIQUE(version_id,member_key),
    record_root_present boolean,
    record_root_value bytea,
    CHECK(record_root_present IS TRUE OR record_root_value IS NULL),
    CHECK(record_root_present IS NOT TRUE OR record_root_value IS NOT NULL)
);
