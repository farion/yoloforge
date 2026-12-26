-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_project_setup_result_project_runner_bindings (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_project_setup_result(version_id) ON DELETE CASCADE,
    UNIQUE(version_id,member_key),
    record_root_present boolean,
    repository_path_present boolean,
    repository_path_value bytea,
    CHECK(repository_path_present IS TRUE OR repository_path_value IS NULL),
    CHECK(repository_path_present IS NOT TRUE OR repository_path_value IS NOT NULL),
    service_registration_present boolean,
    service_registration_value bytea,
    CHECK(service_registration_present IS TRUE OR service_registration_value IS NULL),
    CHECK(service_registration_present IS NOT TRUE OR service_registration_value IS NOT NULL)
);
