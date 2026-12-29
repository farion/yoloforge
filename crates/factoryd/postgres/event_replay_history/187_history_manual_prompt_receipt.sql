ALTER TABLE history_manual_prompt_receipt ADD COLUMN IF NOT EXISTS agent_spec_profile_reasoning_variant_present boolean;
ALTER TABLE history_manual_prompt_receipt ADD COLUMN IF NOT EXISTS agent_spec_profile_reasoning_variant_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_manual_prompt_receipt'::regclass AND conname='history_contract_94137edb2e8b5a8467a6') THEN
        ALTER TABLE history_manual_prompt_receipt ADD CONSTRAINT history_contract_94137edb2e8b5a8467a6 CHECK(agent_spec_profile_reasoning_variant_present IS TRUE OR agent_spec_profile_reasoning_variant_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_manual_prompt_receipt'::regclass AND conname='history_contract_513fe6051fe8db5cf685') THEN
        ALTER TABLE history_manual_prompt_receipt ADD CONSTRAINT history_contract_513fe6051fe8db5cf685 CHECK(agent_spec_profile_reasoning_variant_present IS NOT TRUE OR agent_spec_profile_reasoning_variant_value IS NOT NULL);
    END IF;
END; $$;
