-- Unrepairable provenance failures remain durable errors, not runnable work.
-- Existing jobs are classified by the Runner on their next delivery; never
-- infer identity or successful deletion from old human-readable error strings.
ALTER TABLE input_purge_jobs ADD COLUMN retryable boolean NOT NULL DEFAULT true;
