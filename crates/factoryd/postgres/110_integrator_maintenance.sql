-- The original conversations/commands remain readable. Validation runs now
-- drive Integrator repair directly, while release repair keeps its queue row.
DELETE FROM project_engineer_requests WHERE validation_run IS NOT NULL OR reason_utf8 IS NOT NULL;
UPDATE project_engineer_requests SET command_id=NULL, requested_ms=0
WHERE release_id IS NOT NULL;
UPDATE project_merger_prompts SET blocker='direct_prompts_disabled'
WHERE command_id IS NULL;
