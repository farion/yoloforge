-- Journal 19, phase 1. The old record tree remains available for the typed
-- conversion. All statements run in the same transaction as finalization.
ALTER TABLE commands ADD COLUMN ack_request TEXT;
ALTER TABLE commands ADD COLUMN result_request TEXT;
ALTER TABLE commands ADD COLUMN runtime_published INTEGER NOT NULL DEFAULT 0 CHECK(runtime_published IN (0,1));
ALTER TABLE commands ADD COLUMN draft_reset_verified TEXT;
ALTER TABLE commands ADD COLUMN publication_unix_ms TEXT;
ALTER TABLE commands ADD COLUMN publication_outcome TEXT CHECK(publication_outcome IN ('local','managed','blocked','not_published'));

DROP INDEX commands_unreported;
DROP INDEX commands_workspace;
DROP INDEX commands_backfill;
ALTER TABLE commands DROP COLUMN has_result;
ALTER TABLE commands DROP COLUMN agent_role;
ALTER TABLE commands DROP COLUMN agent_read_only;
ALTER TABLE commands DROP COLUMN agent_discussion;
ALTER TABLE commands DROP COLUMN agent_defer_publication;
ALTER TABLE commands DROP COLUMN agent_reviewed_merger;
ALTER TABLE commands DROP COLUMN agent_direct_merge;
ALTER TABLE commands DROP COLUMN agent_has_files;
ALTER TABLE commands DROP COLUMN agent_workspace_path;
ALTER TABLE commands DROP COLUMN agent_prompt_attempted;
ALTER TABLE commands DROP COLUMN agent_inputs_cleaned;
ALTER TABLE commands DROP COLUMN agent_has_input_prompt;
ALTER TABLE commands DROP COLUMN agent_has_input_batches;
ALTER TABLE commands DROP COLUMN agent_input_cleanup_after_ms;
ALTER TABLE commands DROP COLUMN result_agent_phase;
ALTER TABLE commands DROP COLUMN result_pub_blocked;
ALTER TABLE commands DROP COLUMN result_pub_conflict;
ALTER TABLE commands DROP COLUMN archive_finished;
ALTER TABLE commands DROP COLUMN archive_supplement_complete;
ALTER TABLE commands DROP COLUMN archive_has_incomplete_blobs;
ALTER TABLE commands DROP COLUMN archive_native_archived;
ALTER TABLE commands DROP COLUMN archive_retry_after_ms;
