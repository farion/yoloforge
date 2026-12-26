CREATE TABLE IF NOT EXISTS history_chat_admin_mutation_event_operation_body_permissions (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_chat_admin_mutation_event(version_id) ON DELETE CASCADE,
    record_root_present boolean,
    capability_present boolean,
    capability_value bytea,
    CHECK(capability_present IS TRUE OR capability_value IS NULL),
    CHECK(capability_present IS NOT TRUE OR capability_value IS NOT NULL),
    resource_present boolean,
    resource_value bytea,
    CHECK(resource_present IS TRUE OR resource_value IS NULL),
    CHECK(resource_present IS NOT TRUE OR resource_value IS NOT NULL)
);
