-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_discussion_evidence_turns_answers_for_c54fe2e5dd09 (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    ordinal_1 bigint NOT NULL CHECK(ordinal_1>=0),
    ordinal_2 bigint NOT NULL CHECK(ordinal_2>=0),
    ordinal_3 bigint NOT NULL CHECK(ordinal_3>=0),
    PRIMARY KEY(version_id,ordinal_0,ordinal_1,ordinal_2,ordinal_3),
    FOREIGN KEY(version_id,ordinal_0,ordinal_1,ordinal_2) REFERENCES history_discussion_evidence_turns_answers_form_state_answer(version_id,ordinal_0,ordinal_1,ordinal_2) ON DELETE CASCADE,
    record_root_present boolean,
    record_root_value bytea,
    CHECK(record_root_present IS TRUE OR record_root_value IS NULL),
    CHECK(record_root_present IS NOT TRUE OR record_root_value IS NOT NULL)
);
