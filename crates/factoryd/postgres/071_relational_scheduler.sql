-- Preparation only. The Rust migrator decodes each legacy policy, verifies
-- identity and a complete relational round-trip before removing source data.
ALTER TABLE scheduler_policies
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT scheduler_policies_data_check,
    ADD COLUMN revision bigint CHECK(revision>=0),
    ADD COLUMN enabled boolean,
    ADD COLUMN max_parallel smallint CHECK(max_parallel BETWEEN 0 AND 255);
CREATE TABLE scheduler_policy_runners (
    project_id text COLLATE "C" NOT NULL REFERENCES scheduler_policies(project_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    runner_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(project_id,position)
);
CREATE INDEX scheduler_policy_runners_runner ON scheduler_policy_runners(runner_id,project_id);
