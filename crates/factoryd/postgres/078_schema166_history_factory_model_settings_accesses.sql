-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_factory_model_settings_accesses (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_factory_model_settings(version_id) ON DELETE CASCADE,
    record_root_present boolean,
    id_present boolean,
    id_value bytea,
    CHECK(id_present IS TRUE OR id_value IS NULL),
    CHECK(id_present IS NOT TRUE OR id_value IS NOT NULL),
    name_present boolean,
    name_value bytea,
    CHECK(name_present IS TRUE OR name_value IS NULL),
    CHECK(name_present IS NOT TRUE OR name_value IS NOT NULL),
    models_present boolean,
    transports_present boolean
);
