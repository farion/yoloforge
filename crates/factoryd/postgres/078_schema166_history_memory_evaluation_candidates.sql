-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_memory_evaluation_candidates (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_memory_evaluation(version_id) ON DELETE CASCADE,
    record_root_present boolean,
    id_present boolean,
    id_value bytea,
    CHECK(id_present IS TRUE OR id_value IS NULL),
    CHECK(id_present IS NOT TRUE OR id_value IS NOT NULL),
    expected_revision_present boolean,
    expected_revision_value numeric(20,0),
    CHECK(expected_revision_present IS TRUE OR expected_revision_value IS NULL),
    CHECK(expected_revision_present IS NOT TRUE OR expected_revision_value IS NOT NULL),
    CHECK(expected_revision_value BETWEEN 0 AND 18446744073709551615)
);
