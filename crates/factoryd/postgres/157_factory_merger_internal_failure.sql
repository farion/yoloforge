-- Internal execution/storage errors are not OpenCode connection failures.
ALTER TABLE factory_merger_executions
    DROP CONSTRAINT factory_merger_executions_blocker_check,
    ADD CONSTRAINT factory_merger_executions_blocker_check CHECK(blocker IN (
        'opencode_unavailable','prompt_unconfirmed','execution_idle','workspace_failed',
        'archive_failed','git_failed','agent_failed','claude_agent_unconfigured','internal_failure'));
