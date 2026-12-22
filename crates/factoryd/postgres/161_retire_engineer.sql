-- Historical sessions, archives, releases and repository files remain intact.
-- Revoke the retired role instead of silently granting its privileges to Chats.
DELETE FROM settings_value_consumers WHERE consumer_type='agent' AND consumer='release-agent';
DELETE FROM settings_value_run_grants WHERE command_id IN (
    SELECT command_id FROM command_agents WHERE role='release-agent'
);
DELETE FROM session_prompt_queue WHERE command_id IN (
    SELECT command_id FROM command_agents WHERE role='release-agent'
);
DELETE FROM session_prompt_queue WHERE deferred_direct_id IN (
    SELECT id FROM directs WHERE release_agent
);
DELETE FROM direct_pending_turns WHERE direct_id IN (SELECT id FROM directs WHERE release_agent);
DELETE FROM direct_queue_retries WHERE command_id IN (
    SELECT command_id FROM command_agents WHERE role='release-agent'
);
DELETE FROM project_engineer_release_requests;
DELETE FROM project_agent_session_deletions WHERE NOT complete AND root_id IN (
    SELECT command_id FROM command_agents WHERE role='release-agent'
);
UPDATE directs SET state='archived' WHERE release_agent;
