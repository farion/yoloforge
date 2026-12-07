-- Point to the saved input already persisted in the event stream. Do not copy
-- prompts or attachment bytes into another title-specific store.
ALTER TABLE tickets ADD COLUMN title_input_event bigint REFERENCES events(sequence) ON DELETE SET NULL;
