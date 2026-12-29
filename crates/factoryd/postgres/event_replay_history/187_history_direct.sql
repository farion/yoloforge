ALTER TABLE history_direct ADD COLUMN IF NOT EXISTS deferred_release_command_id_present boolean;
ALTER TABLE history_direct ADD COLUMN IF NOT EXISTS deferred_release_command_id_value bytea;
ALTER TABLE history_direct ADD COLUMN IF NOT EXISTS selection_reasoning_present boolean;
ALTER TABLE history_direct ADD COLUMN IF NOT EXISTS selection_reasoning_id_present boolean;
ALTER TABLE history_direct ADD COLUMN IF NOT EXISTS selection_reasoning_id_value bytea;
ALTER TABLE history_direct ADD COLUMN IF NOT EXISTS selection_reasoning_mode_present boolean;
ALTER TABLE history_direct ADD COLUMN IF NOT EXISTS selection_reasoning_mode_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_direct'::regclass AND conname='history_contract_9f8bf4756bb7b861d424') THEN
        ALTER TABLE history_direct ADD CONSTRAINT history_contract_9f8bf4756bb7b861d424 CHECK(deferred_release_command_id_present IS TRUE OR deferred_release_command_id_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_direct'::regclass AND conname='history_contract_f4ba8e841fbab545ec11') THEN
        ALTER TABLE history_direct ADD CONSTRAINT history_contract_f4ba8e841fbab545ec11 CHECK(deferred_release_command_id_present IS NOT TRUE OR deferred_release_command_id_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_direct'::regclass AND conname='history_contract_71a63f8bd1aa42eb6123') THEN
        ALTER TABLE history_direct ADD CONSTRAINT history_contract_71a63f8bd1aa42eb6123 CHECK(selection_reasoning_id_present IS TRUE OR selection_reasoning_id_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_direct'::regclass AND conname='history_contract_a825c8ba3ab04563bcfd') THEN
        ALTER TABLE history_direct ADD CONSTRAINT history_contract_a825c8ba3ab04563bcfd CHECK(selection_reasoning_id_present IS NOT TRUE OR selection_reasoning_id_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_direct'::regclass AND conname='history_contract_1c2957f7d20dafd3443d') THEN
        ALTER TABLE history_direct ADD CONSTRAINT history_contract_1c2957f7d20dafd3443d CHECK(selection_reasoning_mode_present IS TRUE OR selection_reasoning_mode_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_direct'::regclass AND conname='history_contract_77cf6af5c37ae231c0fd') THEN
        ALTER TABLE history_direct ADD CONSTRAINT history_contract_77cf6af5c37ae231c0fd CHECK(selection_reasoning_mode_present IS NOT TRUE OR selection_reasoning_mode_value IS NOT NULL);
    END IF;
END; $$;
