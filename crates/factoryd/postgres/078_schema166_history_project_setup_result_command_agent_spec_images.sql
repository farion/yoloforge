-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_project_setup_result_command_agent_spec_images (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_project_setup_result(version_id) ON DELETE CASCADE,
    record_root_present boolean,
    name_present boolean,
    name_value bytea,
    CHECK(name_present IS TRUE OR name_value IS NULL),
    CHECK(name_present IS NOT TRUE OR name_value IS NOT NULL),
    mime_present boolean,
    mime_value bytea,
    CHECK(mime_present IS TRUE OR mime_value IS NULL),
    CHECK(mime_present IS NOT TRUE OR mime_value IS NOT NULL),
    data_present boolean,
    data_value bytea,
    CHECK(data_present IS TRUE OR data_value IS NULL),
    CHECK(data_present IS NOT TRUE OR data_value IS NOT NULL)
);
