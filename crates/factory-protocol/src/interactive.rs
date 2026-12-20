//! A projection of existing command, question and queue records, never stored
//! as a second independently mutable session state.
use crate::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum InteractiveState {
    Preparing,
    Delivering,
    WaitingTurn,
    Working,
    NeedsInput,
    Finalizing,
    Recovering,
    Paused,
    Retry(String),
    Failed,
    Idle,
}

/// Prompt receipt observations are waits, not active session preparation.
pub fn prompt_wait(progress: Option<&AgentProgress>) -> Option<InteractiveState> {
    let progress = progress.filter(|p| p.phase == AgentPhase::Starting)?;
    match progress.summary.as_str() {
        directs::PROMPT_QUEUED_WAIT => Some(InteractiveState::WaitingTurn),
        directs::PROMPT_DELIVERY_WAIT | directs::PROMPT_HISTORY_WAIT => Some(InteractiveState::Delivering),
        _ if directs::startup_step(Some(progress)).is_some_and(|(step, _)| step == "send") =>
            Some(InteractiveState::Delivering),
        _ => None,
    }
}

/// Conversational results release the native session after a durable local
/// capture. Delivery of that capture is background work, not prompt admission.
/// Factory controllers and automatic review/integration retain their gates.
pub fn background_archive(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent && !command.requires_target_git()
        && command.agent_spec.as_ref().is_some_and(|spec|
            spec.role == directs::ROLE || is_implementer(command) && (spec.manual_turn || spec.discussion))
}

#[test]
fn conversational_archive_delivery_is_not_a_native_turn_gate() {
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"role":directs::ROLE,"prompt":"continue","profile":ExecutionProfile::default()}
    })).unwrap();
    assert!(background_archive(&command));
    for role in ["implementer", "reviewer", releases::AGENT_ROLE, "orchestrator", MERGER_ROLE] {
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = role.into();
        assert!(!background_archive(&command), "{role}: automatic work retains its publication gate");
    }
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    command.agent_spec.as_mut().unwrap().discussion = true;
    assert!(background_archive(&command));
    command.agent_spec.as_mut().unwrap().discussion = false;
    command.agent_spec.as_mut().unwrap().manual_turn = true;
    assert!(background_archive(&command));
    command.kind = CommandKind::PrepareWorkspace;
    assert!(!background_archive(&command));
}

/// Shared server decision for Engineer, Chat and interactive Implementer turns.
/// A terminal native projection cannot make an accepted command idle: its
/// result still has to pass the executor's role-specific finalization.
pub fn state(command: &RunnerCommand, queued: bool, questions: bool) -> InteractiveState {
    use InteractiveState::*;
    if matches!(command.state, CommandState::Succeeded | CommandState::Failed) {
        return if queued { Delivering } else if command.state == CommandState::Failed { Failed } else { Idle };
    }
    if questions { return NeedsInput; }
    if command.state == CommandState::Pending { return Preparing; }
    if let Some(wait) = prompt_wait(command.agent_progress.as_ref()) { return wait; }
    if let Some((step,_))=directs::startup_step(command.agent_progress.as_ref()) {
        return if step=="send" {Delivering} else {Preparing};
    }
    match command.agent_progress.as_ref().map(|p| p.phase) {
        Some(AgentPhase::WaitingInput) => NeedsInput,
        Some(AgentPhase::Unknown) => command.agent_progress.as_ref()
            .filter(|p| !p.summary.is_empty()).map_or(Recovering, |p| Retry(p.summary.clone())),
        Some(AgentPhase::Finalizing | AgentPhase::Succeeded | AgentPhase::Failed | AgentPhase::Interrupted) => Finalizing,
        _ if queued => WaitingTurn,
        Some(AgentPhase::Running) => Working,
        _ => Delivering,
    }
}

pub fn project(snapshot: &Snapshot) -> std::collections::BTreeMap<CommandId, InteractiveState> {
    snapshot.commands.iter().filter(|command| {
        snapshot.directs.iter().any(|d| d.current_command_id==Some(command.id))
            || snapshot.manual_sessions.contains(&command.id)
            || command.agent_spec.as_ref().is_some_and(|spec|
                directs::is_manual_role(&spec.role) || spec.manual_turn
                    || matches!(spec.role.as_str(),""|"implementer") && !spec.read_only && !spec.discussion)
    }).map(|command| {
        let questions = snapshot.questions.iter().any(|q| q.command_id == command.id
            && matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
            && !q.is_factory_handoff());
        let queued = snapshot.prompt_deliveries.iter().any(|p| p.command_id == command.id
            && !matches!(p.actual.as_str(), "delivered" | "cancelled"));
        let current = if let Some(direct)=snapshot.directs.iter().find(|d| d.current_command_id==Some(command.id)) {
            direct_state(direct,Some(command),queued,questions)
        } else {state(command,queued,questions)};
        (command.id, current)
    }).collect()
}

/// One stored-facts projection for background tab polling and session views.
pub fn direct_state(direct: &directs::Direct, command: Option<&RunnerCommand>, queued: bool, questions: bool) -> InteractiveState {
        if direct.decision_pending || questions {return InteractiveState::NeedsInput;}
        if direct.preparation_failed {return InteractiveState::Failed;}
        let mut current=command.map_or_else(|| if direct.current_command_id.is_some() {
            InteractiveState::Preparing
        } else {InteractiveState::Idle},|command|state(command,queued,questions));
        if let Some(wait)=direct.queue_wait.as_ref() {
            use directs::DirectQueueWait as Q;
            current=match wait {
                Q::Publication=>InteractiveState::Finalizing,
                Q::Paused=>InteractiveState::Paused,
                Q::Admission=>InteractiveState::Delivering,
                Q::CurrentTurn if matches!(current,InteractiveState::NeedsInput|InteractiveState::Retry(_)
                    |InteractiveState::Finalizing|InteractiveState::Recovering)=>current,
                Q::CurrentTurn=>InteractiveState::WaitingTurn,
                Q::Retry(detail)=>InteractiveState::Retry(detail.clone()),
            };
        }
        current
}

#[test]
fn prompt_receipts_transition_from_delivery_to_queue_to_work_for_all_roles() {
    for role in [directs::ROLE, releases::AGENT_ROLE, "implementer"] {
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":role,"prompt":"continue","profile":ExecutionProfile::default()}
        })).unwrap();
        for (phase, summary, expected) in [
            (AgentPhase::Starting, "direct-start:send:", InteractiveState::Delivering),
            (AgentPhase::Starting, directs::PROMPT_DELIVERY_WAIT, InteractiveState::Delivering),
            (AgentPhase::Starting, directs::PROMPT_QUEUED_WAIT, InteractiveState::WaitingTurn),
            (AgentPhase::Running, "OpenCode execution active", InteractiveState::Working),
            (AgentPhase::Starting, directs::PROMPT_HISTORY_WAIT, InteractiveState::Delivering),
        ] {
            command.agent_progress = Some(AgentProgress {session_id:command.session_id(),
                message_id:agent_message_id(command.id),phase,summary:summary.into()});
            assert_eq!(state(&command,false,false), expected, "{role}: {summary}");
            assert_eq!(state(&command,false,true), InteractiveState::NeedsInput);
        }
    }
}

#[test]
fn all_interactive_roles_keep_accepted_work_visible_until_factory_completion() {
    use serde_json::json;
    for role in [directs::ROLE, releases::AGENT_ROLE, "implementer"] {
        let mut command: RunnerCommand = serde_json::from_value(json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
            "agent_spec":{"role":role,"prompt":"continue","profile":ExecutionProfile::default()}
        })).unwrap();
        assert_eq!(state(&command,false,false),InteractiveState::Delivering);
        for phase in [AgentPhase::Running,AgentPhase::Succeeded,AgentPhase::Unknown,AgentPhase::Finalizing] {
            command.agent_progress = Some(AgentProgress {session_id:command.session_id(),
                message_id:agent_message_id(command.id),phase,summary:String::new()});
            assert_ne!(state(&command,false,false),InteractiveState::Idle);
            assert_ne!(state(&command,true,false),InteractiveState::Idle);
            assert_eq!(state(&command,true,true),InteractiveState::NeedsInput);
        }
        command.state=CommandState::Succeeded;
        assert_eq!(state(&command,false,false),InteractiveState::Idle);
        assert_eq!(state(&command,true,false),InteractiveState::Delivering);
        for value in [state(&command,true,false),InteractiveState::Retry("HTTP 503".into())] {
            let wire=serde_json::to_value(&value).unwrap();
            assert_eq!(serde_json::from_value::<InteractiveState>(wire).unwrap(),value);
        }
    }
}

#[test]
fn relational_queue_and_operating_projections_never_disagree_about_idle() {
    use serde_json::json;
    use directs::DirectQueueWait as Q;
    let command=CommandId::new();
    let mut snapshot:Snapshot=serde_json::from_value(json!({
        "protocol_version":PROTOCOL_VERSION,"server_version":"test","boot_id":BootId::new(),"revision":1,"runners":[],
        "commands":[{"id":command,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1}],
        "directs":[{"id":CommandId::new(),"project_id":ProjectId::new(),"state":"open",
            "release_agent":true,"created_unix_ms":1,"current_command_id":command,"preparation_failed":false}]
    })).unwrap();
    for (wait,expected) in [
        (Q::Publication,InteractiveState::Finalizing),
        (Q::Admission,InteractiveState::Delivering),
        (Q::CurrentTurn,InteractiveState::WaitingTurn),
        (Q::Paused,InteractiveState::Paused),
        (Q::Retry("Git capture failed".into()),InteractiveState::Retry("Git capture failed".into())),
    ] {
        snapshot.directs[0].queue_wait=Some(wait);
        assert_eq!(project(&snapshot)[&command],expected);
    }
    snapshot.directs[0].queue_wait=None;
    assert_eq!(project(&snapshot)[&command],InteractiveState::Idle);
    snapshot.commands[0].state=CommandState::Accepted;
    snapshot.commands[0].agent_progress=Some(AgentProgress {session_id:snapshot.commands[0].session_id(),
        message_id:agent_message_id(command),phase:AgentPhase::WaitingInput,summary:String::new()});
    snapshot.directs[0].queue_wait=Some(Q::CurrentTurn);
    assert_eq!(project(&snapshot)[&command],InteractiveState::NeedsInput);
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Unknown;
    snapshot.commands[0].agent_progress.as_mut().unwrap().summary="OpenCode HTTP 503; retrying".into();
    assert_eq!(project(&snapshot)[&command],InteractiveState::Retry("OpenCode HTTP 503; retrying".into()),
        "A queued follow-up cannot hide the current turn's technical retry");
    let encoded=serde_json::to_value(&snapshot).unwrap();
    assert!(encoded.get("session_states").is_none(),"Projection is not a persisted source of truth");
}
