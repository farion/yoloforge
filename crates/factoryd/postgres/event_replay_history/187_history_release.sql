ALTER TABLE history_release ADD COLUMN IF NOT EXISTS tag_present boolean;
ALTER TABLE history_release ADD COLUMN IF NOT EXISTS tag_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_release'::regclass AND conname='history_contract_abe266837ff791e7c3ee') THEN
        ALTER TABLE history_release ADD CONSTRAINT history_contract_abe266837ff791e7c3ee CHECK(tag_present IS TRUE OR tag_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_release'::regclass AND conname='history_contract_878ec43053ac21b2181a') THEN
        ALTER TABLE history_release ADD CONSTRAINT history_contract_878ec43053ac21b2181a CHECK(tag_present IS NOT TRUE OR tag_value IS NOT NULL);
    END IF;
END; $$;
