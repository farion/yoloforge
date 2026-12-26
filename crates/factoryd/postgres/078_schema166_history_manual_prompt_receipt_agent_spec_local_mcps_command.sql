-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_manual_prompt_receipt_agent_spec_local_mcps_command (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    ordinal_1 bigint NOT NULL CHECK(ordinal_1>=0),
    PRIMARY KEY(version_id,ordinal_0,ordinal_1),
    FOREIGN KEY(version_id,ordinal_0) REFERENCES history_manual_prompt_receipt_agent_spec_local_mcps(version_id,ordinal_0) ON DELETE CASCADE,
    record_root_present boolean,
    record_root_value bytea,
    CHECK(record_root_present IS TRUE OR record_root_value IS NULL),
    CHECK(record_root_present IS NOT TRUE OR record_root_value IS NOT NULL)
);
