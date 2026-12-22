use factory_core::{direct_recovery::{next_prompt, NextPrompt}, CommandKind, CommandState, RunnerCommand};
#[cfg(test)]
use factory_core::{direct_recovery::terminal_stream_state, StreamState, Workstream};
use factory_protocol::directs::DirectQueueWait;

pub(in crate::store) fn validate_follow_up(with_changes: bool) -> Result<(), &'static str> {
    if with_changes { Err("Ein Folge-Intent übernimmt nur den Auftragstext, keinen Git-Snapshot aus dem Chat.") }
    else { Ok(()) }
}

pub(in crate::store) fn chat_workspace(project: &factory_core::Project,
    runner: factory_core::RunnerId) -> Option<factory_core::WorkspaceSpec> {
    // A Chat uses the configured project directory on this host, not a copy
    // derived from Runner storage. Never borrow another Runner's local paths.
    let setup = project.setup.as_ref().filter(|setup| setup.runner_id == runner);
    let binding = project.runner_bindings.get(&runner);
    let path = binding.map(|binding| binding.repository_path.as_str()).filter(|path| !path.is_empty())
        .or_else(|| project.mirrors.get(&runner).map(|mirror| mirror.path.as_str()))
        .or_else(|| setup.map(|setup| setup.repository_path.as_str()).filter(|path| !path.is_empty()))
        .or_else(|| setup.map(|setup| setup.repository_source.as_str())
            .filter(|path| super::super::work::absolute_runner_path(path)))
        .or_else(|| setup.map(|_| project.repository.as_str()))?;
    if !super::super::work::absolute_runner_path(path) { return None; }
    Some(factory_core::WorkspaceSpec {
        project_id: project.id,
        branch: factory_protocol::directs::CHECKOUT_WORKSPACE.into(),
        base_branch: project.base_branch.clone(),
        checkpoint: None,
        target_git: None,
        setup: Some(factory_core::ProjectSetup {
            runner_id: runner, repository_source: String::new(),
            repository_path: path.into(),
            service_registration: String::new(),
            harness: None,
        }),
    })
}

pub(in crate::store) fn chat_can_continue(previous: &RunnerCommand, current: &factory_core::WorkspaceSpec) -> bool {
    factory_protocol::directs::is_chat(previous)
        && factory_protocol::directs::uses_checkout(previous)
        && previous.workspace_spec.as_ref().is_some_and(|prior|
            prior.project_id == current.project_id
                && prior.setup.as_ref().zip(current.setup.as_ref()).is_some_and(|(prior, current)|
                    prior.runner_id == current.runner_id && prior.repository_path == current.repository_path))
}

pub(in crate::store) fn predecessor_after_unsent_turn(command: &RunnerCommand, cancelled_without_session: bool) -> Option<factory_core::CommandId> {
    if cancelled_without_session || factory_protocol::directs::unsent_chat_turn(command) {
        command.agent_spec.as_ref().and_then(|spec|spec.continuation.as_ref()).map(|c|c.previous_command_id)
    } else {Some(command.id)}
}

pub(in crate::store) fn next_turn(kind: CommandKind, state: CommandState, retry: bool,
    publication: bool, engineer_main_without_session: bool) -> NextPrompt {
    // Historical first prompts may still wait behind a failed/finished Factory
    // preparation. Consume their saved input directly; another preparation
    // would retain the obsolete worktree dependency after upgrading.
    if engineer_main_without_session && kind == CommandKind::PrepareWorkspace
        && matches!(state, CommandState::Succeeded | CommandState::Failed) {
        NextPrompt::StartFirst
    } else {
        next_prompt(kind, state, retry, publication)
    }
}

#[test]
fn stateless_engineer_pending_first_prompt_recovers_from_retired_workspace_preparation() {
    for state in [CommandState::Succeeded, CommandState::Failed] {
        for retry in [false, true] {
            assert_eq!(next_turn(CommandKind::PrepareWorkspace, state, retry, false, true), NextPrompt::StartFirst);
        }
    }
    for state in [CommandState::Pending, CommandState::Accepted] {
        assert_eq!(next_turn(CommandKind::PrepareWorkspace, state, false, false, true), NextPrompt::Wait);
    }
    assert_eq!(next_turn(CommandKind::PrepareWorkspace, CommandState::Failed, false, false, false), NextPrompt::Wait);
    assert_eq!(next_turn(CommandKind::PrepareWorkspace, CommandState::Failed, true, false, false), NextPrompt::RetryPreparation);
    assert_eq!(next_turn(CommandKind::RunAgent, CommandState::Accepted, false, false, true), NextPrompt::Wait);
}

#[test]
fn stateless_queued_chat_prompts_skip_only_cancelled_predecessors_without_a_session() {
    use factory_core::{CommandId,RunnerId,StreamId,ExecutionProfile,SessionContinuation};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"cancelled",
            "profile":ExecutionProfile::default()}
    })).unwrap();
    assert_eq!(predecessor_after_unsent_turn(&command,true),None,
        "The next queued prompt starts its own session when the first prompt was cancelled before startup");
    assert_eq!(predecessor_after_unsent_turn(&command,false),Some(command.id),
        "Never discard an existing native conversation based on a failure phase");
    let previous = CommandId::new();
    command.agent_spec.as_mut().unwrap().continuation=Some(SessionContinuation {
        root_command_id:previous,previous_command_id:previous,
    });
    assert_eq!(predecessor_after_unsent_turn(&command,true),Some(previous),
        "A cancelled unsent continuation cannot become a missing journal prerequisite");
}

#[test]
fn stateless_chat_retries_after_directory_failure_without_continuing_a_missing_session() {
    use factory_core::{AgentPhase, CommandOutput, CommandId, RunnerId, StreamId};
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"hello",
            "profile":factory_core::ExecutionProfile::default()}
    })).unwrap();
    command.result = Some(CommandOutput::Agent { agent: factory_core::AgentProgress {
        session_id: command.session_id(), message_id: factory_core::agent_message_id(command.id),
        phase: AgentPhase::Failed,
        summary: format!("{}missing-project", factory_protocol::directs::DIRECTORY_START_FAILED),
    }});
    assert!(factory_protocol::directs::unsent_chat_turn(&command));
    assert_eq!(predecessor_after_unsent_turn(&command, false), None);
    if let Some(CommandOutput::Agent { agent }) = command.result.as_mut() {
        agent.summary = "Native model call failed".into();
    }
    assert!(!factory_protocol::directs::unsent_chat_turn(&command), "Ordinary failures must retain their native session");
    assert_eq!(predecessor_after_unsent_turn(&command, false), Some(command.id));
}

#[test]
fn stateless_chat_continues_only_in_the_current_project_checkout() {
    use factory_core::{CommandId, ProjectId, RunnerId, StreamId};
    let runner = RunnerId::new();
    let mut previous: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
        "agent_spec":{"role":factory_protocol::directs::ROLE,"prompt":"hello","profile":factory_core::ExecutionProfile::default()},
        "workspace_spec":{"project_id":ProjectId::new(),"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
            "base_branch":"main","setup":{"runner_id":runner,"repository_source":"",
                "repository_path":"/project","service_registration":""}}
    })).unwrap();
    let current = previous.workspace_spec.clone().unwrap();
    assert!(chat_can_continue(&previous, &current));
    previous.workspace_spec.as_mut().unwrap().branch = "factory/old-chat".into();
    assert!(!chat_can_continue(&previous, &current), "Old Factory sessions must start a new native session");
    previous.workspace_spec = Some(current.clone());
    previous.workspace_spec.as_mut().unwrap().setup.as_mut().unwrap().repository_path = "/old-project".into();
    assert!(!chat_can_continue(&previous, &current), "Changed project bindings cannot retain the old directory");
    previous.workspace_spec = None;
    assert!(!chat_can_continue(&previous, &current));
}

#[test]
fn stateless_chat_uses_existing_checkout_without_git_artifacts_or_harness_writes() {
    use factory_core::{Project, ProjectId, RunnerId};
    let runner = RunnerId::new();
    let project: Project = serde_json::from_value(serde_json::json!({
        "id":ProjectId::new(),"revision":1,"name":"Chat","repository":"factory:managed",
        "base_branch":"main","created_unix_ms":1,
        "runner_bindings":{runner.to_string():{"repository_path":"C:/personal/checkout","service_registration":""}}
    })).unwrap();
    let spec = chat_workspace(&project, runner).unwrap();
    assert_eq!(spec.branch, factory_protocol::directs::CHECKOUT_WORKSPACE);
    assert!(spec.checkpoint.is_none());
    assert!(spec.target_git.is_none());
    let setup = spec.setup.unwrap();
    assert_eq!(setup.repository_path, "C:/personal/checkout");
    assert!(setup.repository_source.is_empty(), "Chat must not fetch a synchronized snapshot");
    assert!(setup.harness.is_none(), "Chat must not write a generated config into the user's checkout");
    assert!(validate_follow_up(false).is_ok());
    assert!(validate_follow_up(true).is_err(), "A follow-up cannot import a Chat Git snapshot");
}

#[test]
fn stateless_chat_resolves_existing_project_paths_on_the_selected_runner_only() {
    use factory_core::{Project, ProjectId, RunnerId};
    let runner = RunnerId::new();
    let other = RunnerId::new();
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id":ProjectId::new(),"revision":1,"name":"Chat","repository":"factory:managed",
        "base_branch":"main","created_unix_ms":1,
        "mirrors":{runner.to_string():{"path":"C:/users/project"}},
        "setup":{"runner_id":other,"repository_source":"/other/source",
            "repository_path":"/other/checkout","service_registration":"other-service"}
    })).unwrap();
    let before = project.clone();
    let workspace = chat_workspace(&project, runner).unwrap();
    let setup = workspace.setup.unwrap();
    assert_eq!(setup.repository_path, "C:/users/project");
    assert!(setup.service_registration.is_empty());
    assert!(setup.repository_source.is_empty());
    assert!(setup.harness.is_none());
    assert_eq!(project, before, "Chat resolution must not modify project configuration");

    project.runner_bindings.insert(runner, factory_core::ProjectLocation {
        repository_path: "/explicit/checkout".into(), service_registration: "native-service".into(),
    });
    assert_eq!(chat_workspace(&project, runner).unwrap().setup.unwrap().repository_path, "/explicit/checkout");
    project.runner_bindings.get_mut(&runner).unwrap().repository_path = "relative/project".into();
    assert!(chat_workspace(&project, runner).is_none(), "Invalid explicit paths cannot silently select another directory");
    project.runner_bindings.get_mut(&runner).unwrap().repository_path.clear();
    assert_eq!(chat_workspace(&project, runner).unwrap().setup.unwrap().repository_path, "C:/users/project");
    project.runner_bindings.clear();
    project.mirrors.clear();
    assert!(chat_workspace(&project, runner).is_none(), "Never use another Runner's setup or create a copy");
    assert_eq!(chat_workspace(&project, other).unwrap().setup.unwrap().repository_path, "/other/checkout");

    project.setup.as_mut().unwrap().runner_id = runner;
    assert_eq!(chat_workspace(&project, runner).unwrap().setup.unwrap().repository_path, "/other/checkout");
    project.setup.as_mut().unwrap().repository_path.clear();
    let setup = chat_workspace(&project, runner).unwrap().setup.unwrap();
    assert_eq!(setup.repository_path, "/other/source");
    assert!(setup.service_registration.is_empty());
    project.setup.as_mut().unwrap().repository_source = "https://example.invalid/repo.git".into();
    assert!(chat_workspace(&project, runner).is_none(), "A URL is not an existing project directory");
    project.repository = "/legacy/project".into();
    assert_eq!(chat_workspace(&project, runner).unwrap().setup.unwrap().repository_path, "/legacy/project");
    project.mirrors.insert(runner, factory_core::ProjectMirror { path: "relative/project".into() });
    assert!(chat_workspace(&project, runner).is_none());
    assert!(chat_workspace(&project, other).is_none(), "Local paths cannot cross Runner boundaries");
    project.setup = None;
    project.mirrors.clear();
    project.runner_bindings.insert(runner, factory_core::ProjectLocation {
        repository_path: r"\\?\C:\Users\project".into(), service_registration: String::new(),
    });
    assert_eq!(chat_workspace(&project, runner).unwrap().setup.unwrap().repository_path, r"\\?\C:\Users\project",
        "Windows paths must be passed through, never joined to portable Runner storage paths");
}

pub(in crate::store) fn turn_prompt(user_prompt: &str) -> String {
    if user_prompt.is_empty() {
        factory_core::embedded_prompt!("shared/direct-attachments.md").into()
    } else {
        user_prompt.into()
    }
}

#[test]
fn stateless_engineer_turn_prompt_has_no_factory_wrapper() {
    for prompt in ["Configure releases", "  Weiter\nmit Validate.  ", "Factory context is my own text"] {
        assert_eq!(turn_prompt(prompt),prompt);
    }
    assert_eq!(turn_prompt(""),factory_core::embedded_prompt!("shared/direct-attachments.md"));
    let source=include_str!("../directs.rs");
    let enqueue=source.split("fn enqueue_turn(").nth(1).unwrap()
        .split("pub(super) fn advance_queued").next().unwrap();
    assert!(enqueue.contains("logic::turn_prompt(&user_prompt)"));
    for removed in ["AGENT_INSTRUCTIONS", "Factory context", "User request:", "select_tickets_without_blobs"] {
        assert!(!enqueue.contains(removed),"{removed} must not be sent on any turn");
    }
}

pub(in crate::store) fn engineer_checkout(command: &RunnerCommand) -> Option<factory_protocol::releases::Checkout> {
    let spec=command.workspace_spec.as_ref()?;
    let path=spec.setup.as_ref()?.repository_path.clone();
    if path.is_empty() {return None;}
    Some(factory_protocol::releases::Checkout {project:spec.project_id,branch:spec.base_branch.clone(),path})
}

pub(in crate::store) fn publication_source_matches(command: &RunnerCommand,
    source: &factory_protocol::project_checks::PublicationSource) -> bool {
    if source.path.is_none() && source.branch.is_none() {return true;}
    engineer_checkout(command).is_some_and(|checkout|
        source.path.as_deref()==Some(checkout.path.as_str()) && source.branch.as_deref()==Some(checkout.branch.as_str()))
}

#[test]
fn stateless_engineer_publication_uses_the_completed_commands_pinned_checkout() {
    use factory_core::{CommandId,ProjectId,RunnerId,StreamId};
    use factory_protocol::releases::{Checkout,AGENT_WORKSPACE};
    let project=ProjectId::new();
    let runner=RunnerId::new();
    let mut command:RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
        "workspace_spec":{"project_id":project,"branch":AGENT_WORKSPACE,"base_branch":"original",
            "setup":{"runner_id":runner,"repository_source":"original-source","repository_path":"/original/engineer",
                "service_registration":""}}
    })).unwrap();
    assert_eq!(engineer_checkout(&command),Some(Checkout {
        project,branch:"original".into(),path:"/original/engineer".into(),
    }));
    use factory_protocol::project_checks::PublicationSource;
    assert!(publication_source_matches(&command,&PublicationSource::default()));
    assert!(publication_source_matches(&command,&PublicationSource {
        path:Some("/original/engineer".into()),branch:Some("original".into()),
    }));
    for (path,branch) in [
        (Some("/different/engineer"),Some("original")),
        (Some("/original/engineer"),Some("different")),
        (Some("/original/engineer"),None),
        (None,Some("original")),
    ] {
        assert!(!publication_source_matches(&command,&PublicationSource {
            path:path.map(str::to_owned),branch:branch.map(str::to_owned),
        }),"Discovery races must not capture another turn's checkout");
    }
    command.workspace_spec.as_mut().unwrap().setup=None;
    assert!(engineer_checkout(&command).is_none());
}

pub(in crate::store) fn queue_wait(paused: bool, queued: bool, publication: bool, terminal: bool,
    error: Option<String>) -> Option<DirectQueueWait> {
    if paused && queued { return Some(DirectQueueWait::Paused); }
    if !terminal || publication || queued {
        if let Some(error)=error {return Some(DirectQueueWait::Retry(error));}
    }
    if publication || queued && terminal {
        return Some(if publication { DirectQueueWait::Publication } else { DirectQueueWait::Admission });
    }
    if queued { return Some(DirectQueueWait::CurrentTurn); }
    None
}

#[test]
fn stateless_direct_queue_wait_reports_the_actual_gate_not_idle() {
    use DirectQueueWait::*;
    assert_eq!(queue_wait(false,true,true,true,None),Some(Publication));
    assert_eq!(queue_wait(false,false,true,true,None),Some(Publication));
    assert_eq!(queue_wait(true,true,true,true,None),Some(Paused));
    assert_eq!(queue_wait(false,true,false,true,None),Some(Admission));
    assert_eq!(queue_wait(false,true,false,true,Some("MCP unavailable".into())),Some(Retry("MCP unavailable".into())));
    assert_eq!(queue_wait(false,true,true,true,Some("Git fetch failed".into())),Some(Retry("Git fetch failed".into())));
    assert_eq!(queue_wait(false,true,false,false,None),Some(CurrentTurn));
    assert_eq!(queue_wait(false,false,false,false,Some("Git capture failed".into())),Some(Retry("Git capture failed".into())));
    assert_eq!(queue_wait(false,false,false,true,Some("old error".into())),None);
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
fn stateless_engineer_fifo_retries_capture_without_replaying_prompts() {
    use factory_core::{CommandId, RequestId};
    use factory_protocol::directs::prompt_command_id;
    use std::collections::{BTreeSet, VecDeque};
    let first=prompt_command_id(RequestId::new());
    let second=prompt_command_id(RequestId::new());
    let mut queue=VecDeque::from([first,second]);
    let mut executed=BTreeSet::<CommandId>::new();
    for _ in 0..5 {
        assert_eq!(next_prompt(CommandKind::RunAgent,CommandState::Succeeded,false,true),NextPrompt::Wait);
        assert_eq!(queue.front(),Some(&first));
    }
    assert_eq!(next_prompt(CommandKind::RunAgent,CommandState::Succeeded,false,false),NextPrompt::StartFollowup);
    assert_eq!(queue.len(),2);
    for expected in [first,second] {
        assert_eq!(queue.front(),Some(&expected),"Admission retries retain the request identity");
        assert!(executed.insert(queue.pop_front().unwrap()));
        for state in [CommandState::Pending,CommandState::Accepted] {
            assert_eq!(next_prompt(CommandKind::RunAgent,state,false,false),NextPrompt::Wait);
        }
        assert_eq!(next_prompt(CommandKind::RunAgent,CommandState::Succeeded,false,true),NextPrompt::Wait);
        assert_eq!(next_prompt(CommandKind::RunAgent,CommandState::Succeeded,false,false),NextPrompt::StartFollowup);
    }
    assert!(queue.is_empty());
    assert_eq!(executed.len(),2);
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
