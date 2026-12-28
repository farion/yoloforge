-- Repair demand belongs to the checkout; attempts reference ordinary commands.
ALTER TABLE project_runner_checkouts
    ADD COLUMN IF NOT EXISTS repair_required boolean NOT NULL DEFAULT false,
    ADD COLUMN IF NOT EXISTS repair_retry_ms bigint NOT NULL DEFAULT 0 CHECK(repair_retry_ms>=0),
    ADD COLUMN IF NOT EXISTS repair_generation bigint NOT NULL DEFAULT 0 CHECK(repair_generation>=0);
CREATE TABLE IF NOT EXISTS runner_checkout_repair_commands (
    command_id text PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    project_id text COLLATE "C" NOT NULL,
    runner_id text COLLATE "C" NOT NULL,
    generation bigint NOT NULL CHECK(generation>0),
    FOREIGN KEY(project_id,runner_id) REFERENCES project_runner_checkouts(project_id,runner_id)
);
CREATE INDEX IF NOT EXISTS runner_checkout_repairs_target
    ON runner_checkout_repair_commands(project_id,runner_id);
