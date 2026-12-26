-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_project_setup_result_command_agent_sp_1dc8302c3a69 (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    ordinal_1 bigint NOT NULL CHECK(ordinal_1>=0),
    PRIMARY KEY(version_id,ordinal_0,ordinal_1),
    FOREIGN KEY(version_id,ordinal_0) REFERENCES history_project_setup_result_command_agent_spec_local_mcps(version_id,ordinal_0) ON DELETE CASCADE,
    record_root_present boolean,
    record_root_value bytea,
    CHECK(record_root_present IS TRUE OR record_root_value IS NULL),
    CHECK(record_root_present IS NOT TRUE OR record_root_value IS NOT NULL)
);
