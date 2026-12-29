CREATE TABLE IF NOT EXISTS history_factory_model_settings_accesses_details_variants (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    ordinal_1 bigint NOT NULL CHECK(ordinal_1>=0),
    ordinal_2 bigint NOT NULL CHECK(ordinal_2>=0),
    PRIMARY KEY(version_id,ordinal_0,ordinal_1,ordinal_2),
    FOREIGN KEY(version_id,ordinal_0,ordinal_1) REFERENCES history_factory_model_settings_accesses_details(version_id,ordinal_0,ordinal_1) ON DELETE CASCADE,
    record_root_present boolean,
    record_root_value bytea,
    CHECK(record_root_present IS TRUE OR record_root_value IS NULL),
    CHECK(record_root_present IS NOT TRUE OR record_root_value IS NOT NULL)
);
