use factory_core::{CommandKind, CommandState, RunnerCommand, StreamState, Workstream};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum NextPrompt { Wait, RetryPreparation, StartFirst, StartFollowup }

pub(super) fn terminal_stream_state(command: &RunnerCommand, owner: &Workstream, active: bool) -> Option<StreamState> {
    if active || owner.id != command.stream_id || owner.runner_id != command.runner_id
        || owner.ownership_epoch != command.ownership_epoch
        || !matches!(owner.status, StreamState::Queued | StreamState::Running | StreamState::WaitingInput) {
        return None;
    }
    match command.state {
        CommandState::Succeeded => Some(if command.kind == CommandKind::PrepareWorkspace {
            StreamState::Idle
        } else { StreamState::Review }),
        CommandState::Failed => Some(StreamState::Blocked),
        CommandState::Pending | CommandState::Accepted => None,
    }
}

pub(super) fn next_prompt(kind: CommandKind, state: CommandState, retry: bool, awaiting_publication: bool) -> NextPrompt {
    match (kind, state) {
        (_, CommandState::Pending | CommandState::Accepted) => NextPrompt::Wait,
        (CommandKind::PrepareWorkspace, CommandState::Succeeded) => NextPrompt::StartFirst,
        (CommandKind::PrepareWorkspace, CommandState::Failed) if retry => NextPrompt::RetryPreparation,
        (CommandKind::RunAgent, CommandState::Succeeded) if awaiting_publication => NextPrompt::Wait,
        (CommandKind::RunAgent, _) => NextPrompt::StartFollowup,
        _ => NextPrompt::Wait,
    }
}

#[test]
fn stateless_direct_queue_only_admits_after_the_current_turn() {
    use CommandKind::*;
    use CommandState::*;
    use NextPrompt::*;
    for kind in [PrepareWorkspace, RunAgent] {
        for state in [Pending, Accepted] {
            assert_eq!(next_prompt(kind, state, true, false), Wait);
        }
    }
    assert_eq!(next_prompt(PrepareWorkspace, Succeeded, true, false), StartFirst);
    assert_eq!(next_prompt(PrepareWorkspace, Failed, false, false), Wait);
    assert_eq!(next_prompt(PrepareWorkspace, Failed, true, false), RetryPreparation);
    assert_eq!(next_prompt(RunAgent, Succeeded, false, true), Wait);
    assert_eq!(next_prompt(RunAgent, Succeeded, false, false), StartFollowup);
    assert_eq!(next_prompt(RunAgent, Failed, false, false), StartFollowup);
}

#[test]
fn stateless_direct_terminal_stream_reconciliation_preserves_active_turns_and_ownership() {
    use factory_core::{agent_message_id, AgentPhase, AgentProgress, CommandId, ProjectId, RunnerId, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"succeeded", "created_unix_ms":1
    })).unwrap();
    let mut owner: Workstream = serde_json::from_value(serde_json::json!({
        "id":command.stream_id, "project_id":ProjectId::new(), "runner_id":command.runner_id,
        "ownership_epoch":1, "revision":1, "goal":"Chat", "branch":"chat",
        "status":"running", "created_unix_ms":1, "ticket_ids":[]
    })).unwrap();
    command.agent_progress = Some(AgentProgress { session_id: command.session_id(),
        message_id: agent_message_id(command.id), phase: AgentPhase::Succeeded,
        summary: "Visible final answer is not a command-result receipt".into() });
    for kind in [CommandKind::PrepareWorkspace, CommandKind::RunAgent] {
        command.kind = kind;
        for state in [CommandState::Pending, CommandState::Accepted, CommandState::Succeeded, CommandState::Failed] {
            command.state = state;
            for status in [StreamState::Queued, StreamState::Running, StreamState::WaitingInput,
                StreamState::Pausing, StreamState::Paused, StreamState::Blocked, StreamState::Review,
                StreamState::Idle, StreamState::Completed, StreamState::Failed] {
                owner.status = status;
                let expected = if matches!(status, StreamState::Queued | StreamState::Running | StreamState::WaitingInput) {
                    match state {
                        CommandState::Succeeded => Some(if kind == CommandKind::PrepareWorkspace {
                            StreamState::Idle
                        } else { StreamState::Review }),
                        CommandState::Failed => Some(StreamState::Blocked),
                        _ => None,
                    }
                } else { None };
                assert_eq!(terminal_stream_state(&command, &owner, false), expected);
                if let Some(reconciled) = expected {
                    let mut settled = owner.clone();
                    settled.status = reconciled;
                    assert_eq!(terminal_stream_state(&command, &settled, false), None,
                        "A second scheduler pass must not emit another correction");
                }
                assert_eq!(terminal_stream_state(&command, &owner, true), None,
                    "A newer pending/accepted command protects the stream");
                owner.ownership_epoch += 1;
                assert_eq!(terminal_stream_state(&command, &owner, false), None);
                owner.ownership_epoch -= 1;
                let runner = owner.runner_id;
                owner.runner_id = RunnerId::new();
                assert_eq!(terminal_stream_state(&command, &owner, false), None);
                owner.runner_id = runner;
            }
        }
    }
    command.state = CommandState::Succeeded;
    owner.status = StreamState::Running;
    owner.id = StreamId::new();
    assert_eq!(terminal_stream_state(&command, &owner, false), None);
}
