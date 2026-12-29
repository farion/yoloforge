ALTER TABLE history_runner_command ADD COLUMN IF NOT EXISTS agent_spec_profile_reasoning_variant_present boolean;
ALTER TABLE history_runner_command ADD COLUMN IF NOT EXISTS agent_spec_profile_reasoning_variant_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_runner_command'::regclass AND conname='history_contract_5b07f9ae9de8c765f971') THEN
        ALTER TABLE history_runner_command ADD CONSTRAINT history_contract_5b07f9ae9de8c765f971 CHECK(agent_spec_profile_reasoning_variant_present IS TRUE OR agent_spec_profile_reasoning_variant_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_runner_command'::regclass AND conname='history_contract_bc1e7bd626c7b7f2f41b') THEN
        ALTER TABLE history_runner_command ADD CONSTRAINT history_contract_bc1e7bd626c7b7f2f41b CHECK(agent_spec_profile_reasoning_variant_present IS NOT TRUE OR agent_spec_profile_reasoning_variant_value IS NOT NULL);
    END IF;
END; $$;
