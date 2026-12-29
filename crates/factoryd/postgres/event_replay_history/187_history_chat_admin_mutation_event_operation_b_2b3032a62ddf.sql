CREATE TABLE IF NOT EXISTS history_chat_admin_mutation_event_operation_b_2b3032a62ddf (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    ordinal_1 bigint NOT NULL CHECK(ordinal_1>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0,ordinal_1),
    FOREIGN KEY(version_id,ordinal_0) REFERENCES history_chat_admin_mutation_event_operation_b_0213ddcd748c(version_id,ordinal_0) ON DELETE CASCADE,
    UNIQUE(version_id,ordinal_0,member_key),
    record_root_present boolean,
    name_present boolean,
    name_value bytea,
    CHECK(name_present IS TRUE OR name_value IS NULL),
    CHECK(name_present IS NOT TRUE OR name_value IS NOT NULL),
    variants_present boolean
);
