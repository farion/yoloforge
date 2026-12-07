ALTER TABLE tickets ADD COLUMN IF NOT EXISTS requested_runner text COLLATE "C";
