-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_project_setup_result_project_mirrors (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_project_setup_result(version_id) ON DELETE CASCADE,
    UNIQUE(version_id,member_key),
    record_root_present boolean,
    path_present boolean,
    path_value bytea,
    CHECK(path_present IS TRUE OR path_value IS NULL),
    CHECK(path_present IS NOT TRUE OR path_value IS NOT NULL)
);
