ALTER TABLE history_checkpoint_spec ADD COLUMN IF NOT EXISTS context_profile_reasoning_variant_present boolean;
ALTER TABLE history_checkpoint_spec ADD COLUMN IF NOT EXISTS context_profile_reasoning_variant_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_checkpoint_spec'::regclass AND conname='history_contract_fa45c40e7f636f17d262') THEN
        ALTER TABLE history_checkpoint_spec ADD CONSTRAINT history_contract_fa45c40e7f636f17d262 CHECK(context_profile_reasoning_variant_present IS TRUE OR context_profile_reasoning_variant_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_checkpoint_spec'::regclass AND conname='history_contract_1ba7c164f396dda687c6') THEN
        ALTER TABLE history_checkpoint_spec ADD CONSTRAINT history_contract_1ba7c164f396dda687c6 CHECK(context_profile_reasoning_variant_present IS NOT TRUE OR context_profile_reasoning_variant_value IS NOT NULL);
    END IF;
END; $$;
