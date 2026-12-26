CREATE TABLE IF NOT EXISTS history_chat_admin_mutation_event_operation_b_dd36768d811b (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    ordinal_1 bigint NOT NULL CHECK(ordinal_1>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0,ordinal_1),
    FOREIGN KEY(version_id,ordinal_0) REFERENCES history_chat_admin_mutation_event_operation_b_0213ddcd748c(version_id,ordinal_0) ON DELETE CASCADE,
    UNIQUE(version_id,ordinal_0,member_key),
    record_root_present boolean,
    record_root_value bytea,
    CHECK(record_root_present IS TRUE OR record_root_value IS NULL),
    CHECK(record_root_present IS NOT TRUE OR record_root_value IS NOT NULL)
);
