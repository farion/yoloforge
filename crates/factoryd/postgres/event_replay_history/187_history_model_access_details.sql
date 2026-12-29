CREATE TABLE IF NOT EXISTS history_model_access_details (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_model_access(version_id) ON DELETE CASCADE,
    UNIQUE(version_id,member_key),
    record_root_present boolean,
    name_present boolean,
    name_value bytea,
    CHECK(name_present IS TRUE OR name_value IS NULL),
    CHECK(name_present IS NOT TRUE OR name_value IS NOT NULL),
    variants_present boolean
);
