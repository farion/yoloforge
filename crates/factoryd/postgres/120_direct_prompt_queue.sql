-- A deferred entry is tied to the Direct even as its current command changes.
-- Ordinary session queue entries remain tied to (and polled by) their command.
ALTER TABLE session_prompt_queue ADD COLUMN deferred_direct_id TEXT COLLATE "C" REFERENCES directs(id);
ALTER TABLE session_prompt_queue ADD CONSTRAINT direct_deferred_prompt_not_steered
    CHECK (deferred_direct_id IS NULL OR steering IS NULL);
CREATE INDEX direct_deferred_prompts_fifo ON session_prompt_queue(deferred_direct_id, sequence)
    WHERE deferred_direct_id IS NOT NULL;
ALTER TABLE direct_pending_turns ADD COLUMN prompt_request_id TEXT COLLATE "C";
