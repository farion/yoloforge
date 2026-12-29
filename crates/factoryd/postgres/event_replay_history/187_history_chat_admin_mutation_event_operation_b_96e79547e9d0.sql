CREATE TABLE IF NOT EXISTS history_chat_admin_mutation_event_operation_b_96e79547e9d0 (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_chat_admin_mutation_event(version_id) ON DELETE CASCADE,
    UNIQUE(version_id,member_key),
    record_root_present boolean,
    id_present boolean,
    id_value bytea,
    CHECK(id_present IS TRUE OR id_value IS NULL),
    CHECK(id_present IS NOT TRUE OR id_value IS NOT NULL),
    mode_present boolean,
    mode_value bytea,
    CHECK(mode_present IS TRUE OR mode_value IS NULL),
    CHECK(mode_present IS NOT TRUE OR mode_value IS NOT NULL)
);
