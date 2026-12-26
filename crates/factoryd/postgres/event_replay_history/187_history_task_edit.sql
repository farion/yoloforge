ALTER TABLE history_task_edit ADD COLUMN IF NOT EXISTS ticket_requested_runner_present boolean;
ALTER TABLE history_task_edit ADD COLUMN IF NOT EXISTS ticket_requested_runner_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_task_edit'::regclass AND conname='history_contract_adb4f685dba17dcf9d8f') THEN
        ALTER TABLE history_task_edit ADD CONSTRAINT history_contract_adb4f685dba17dcf9d8f CHECK(ticket_requested_runner_present IS TRUE OR ticket_requested_runner_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_task_edit'::regclass AND conname='history_contract_87203a5de69fa3956667') THEN
        ALTER TABLE history_task_edit ADD CONSTRAINT history_contract_87203a5de69fa3956667 CHECK(ticket_requested_runner_present IS NOT TRUE OR ticket_requested_runner_value IS NOT NULL);
    END IF;
END; $$;
