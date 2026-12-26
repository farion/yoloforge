-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_discussion_evidence_turns (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_discussion_evidence(version_id) ON DELETE CASCADE,
    record_root_present boolean,
    user_present boolean,
    user_value bytea,
    CHECK(user_present IS TRUE OR user_value IS NULL),
    CHECK(user_present IS NOT TRUE OR user_value IS NOT NULL),
    assistant_present boolean,
    assistant_value bytea,
    CHECK(assistant_present IS TRUE OR assistant_value IS NULL),
    CHECK(assistant_present IS NOT TRUE OR assistant_value IS NOT NULL),
    followup_prompts_present boolean,
    answers_present boolean
);
