-- One sequential reporter per release; remember its latest acknowledged update.
-- Receipt and release/log changes commit in the same transaction.
ALTER TABLE project_releases ADD COLUMN last_report_id text COLLATE "C";
