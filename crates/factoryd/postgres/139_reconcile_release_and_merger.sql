-- Version 138 existed independently for release receipts and merger blockers.
-- Preserve an existing receipt column and add it for blocker-only databases.
ALTER TABLE project_releases ADD COLUMN IF NOT EXISTS last_report_id text COLLATE "C";
