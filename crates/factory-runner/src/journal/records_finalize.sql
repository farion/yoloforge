-- Journal 19, final phase. Execute only after lossless conversion and
-- Workspace/Git spec-reference migration have succeeded in this transaction.
DROP TABLE command_nodes;
CREATE INDEX commands_reporting ON commands(reported,inputs_purged,id);
DROP INDEX commands_stream_git;
CREATE INDEX commands_stream_git ON commands(stream_id,ownership_epoch,kind,id);
CREATE INDEX command_agent_result_recovery
    ON command_agent_results(source,phase,runner_publication_blocked(summary),command_id);
CREATE INDEX command_inputs_merger_policy
    ON command_inputs(runner_merger_publication_eligible(agent_role,agent_prompt),command_id);
PRAGMA user_version=19;
