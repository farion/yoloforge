use factory_core::{CommandId, CommandKind, CommandState, RunnerCommand, RunnerId, StreamId};

pub(super) fn command(kind: CommandKind, state: CommandState) -> RunnerCommand {
    RunnerCommand {
        id: CommandId::new(),
        stream_id: StreamId::new(),
        runner_id: RunnerId::new(),
        ownership_epoch: 1,
        intent_key: None,
        kind,
        state,
        result: None,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
        created_unix_ms: 1,
    }
}
