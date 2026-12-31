use factory_core::{
    CommandKind, CommandOutput, ProjectId, RequestId, RunnerCommand, RunnerId, TicketId, Workspace,
    Workstream,
};
use factory_protocol::{AckCommand, CommandResult, CreateStream, EnqueueCommand};
use factoryd::store::Store;

pub fn stream_request(
    project_id: ProjectId,
    runner_id: RunnerId,
    goal: &str,
    ticket_ids: Vec<TicketId>,
) -> CreateStream {
    CreateStream {
        request_id: RequestId::new(),
        project_id,
        runner_id,
        goal: goal.into(),
        ticket_ids,
    }
}

pub fn acknowledge(store: &Store, command: &RunnerCommand) -> RunnerCommand {
    store
        .acknowledge(
            command.runner_id,
            command.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: command.ownership_epoch,
            },
        )
        .unwrap()
}

pub fn prepare_workspace(store: &Store, stream: &Workstream, path: &str) -> RunnerCommand {
    let command = store
        .enqueue(
            stream.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: stream.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
        )
        .unwrap();
    let command = acknowledge(store, &command);
    store
        .complete(
            command.runner_id,
            command.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: command.ownership_epoch,
                result: CommandOutput::Workspace {
                    workspace: Workspace {
                        path: path.into(),
                        branch: stream.branch.clone(),
                        base_commit: "a".repeat(40),
                    },
                },
            },
        )
        .unwrap()
}
