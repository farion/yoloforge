-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_discussion_evidence_turns_answers_for_bd8d2a92d13d (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    ordinal_1 bigint NOT NULL CHECK(ordinal_1>=0),
    ordinal_2 bigint NOT NULL CHECK(ordinal_2>=0),
    ordinal_3 bigint NOT NULL CHECK(ordinal_3>=0),
    PRIMARY KEY(version_id,ordinal_0,ordinal_1,ordinal_2,ordinal_3),
    FOREIGN KEY(version_id,ordinal_0,ordinal_1,ordinal_2) REFERENCES history_discussion_evidence_turns_answers_form_fields(version_id,ordinal_0,ordinal_1,ordinal_2) ON DELETE CASCADE,
    record_root_present boolean,
    value_present boolean,
    value_value bytea,
    CHECK(value_present IS TRUE OR value_value IS NULL),
    CHECK(value_present IS NOT TRUE OR value_value IS NOT NULL),
    label_present boolean,
    label_value bytea,
    CHECK(label_present IS TRUE OR label_value IS NULL),
    CHECK(label_present IS NOT TRUE OR label_value IS NOT NULL),
    description_present boolean,
    description_value bytea,
    CHECK(description_present IS TRUE OR description_value IS NULL),
    CHECK(description_present IS NOT TRUE OR description_value IS NOT NULL)
);
