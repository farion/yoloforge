-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_discussion_evidence_turns_answers_form_state_answer (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    ordinal_1 bigint NOT NULL CHECK(ordinal_1>=0),
    ordinal_2 bigint NOT NULL CHECK(ordinal_2>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0,ordinal_1,ordinal_2),
    FOREIGN KEY(version_id,ordinal_0,ordinal_1) REFERENCES history_discussion_evidence_turns_answers(version_id,ordinal_0,ordinal_1) ON DELETE CASCADE,
    UNIQUE(version_id,ordinal_0,ordinal_1,member_key),
    record_root_present boolean,
    record_root_text bytea,
    record_root_boolean boolean,
    record_root_signed bigint,
    record_root_unsigned numeric(20,0),
    record_root_real double precision,
    record_root_selections boolean,
    CHECK(num_nonnulls(record_root_text,record_root_boolean,record_root_signed,record_root_unsigned,record_root_real,record_root_selections)=CASE WHEN record_root_present IS TRUE THEN 1 ELSE 0 END),
    CHECK(record_root_unsigned BETWEEN 0 AND 18446744073709551615),
    CHECK(record_root_selections IS NULL OR record_root_selections)
);
