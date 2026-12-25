-- Commit admission and additive tag delivery have independent receipts/errors.
-- Retry deadlines are not changes to the deployment or its source state.
ALTER TABLE project_release_returns ADD COLUMN tag_error text;
