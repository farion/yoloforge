-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_project_setup_result_command_agent_sp_6d78e93d166d (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_project_setup_result(version_id) ON DELETE CASCADE,
    record_root_present boolean,
    id_present boolean,
    id_value bytea,
    CHECK(id_present IS TRUE OR id_value IS NULL),
    CHECK(id_present IS NOT TRUE OR id_value IS NOT NULL),
    version_present boolean,
    version_value numeric(20,0),
    CHECK(version_present IS TRUE OR version_value IS NULL),
    CHECK(version_present IS NOT TRUE OR version_value IS NOT NULL),
    CHECK(version_value BETWEEN 0 AND 18446744073709551615)
);
