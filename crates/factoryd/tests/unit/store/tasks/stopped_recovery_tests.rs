use super::*;

fn interrupted() -> RunnerCommand {
    let id=CommandId::new();
    let mut command: RunnerCommand=serde_json::from_value(serde_json::json!({
        "id":id,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"failed","created_unix_ms":1,
        "agent_spec":{"role":"","manual_turn":true,"defer_publication":true,
            "prompt":"Continue the implementation","profile":ExecutionProfile::default(),
            "continuation":{"root_command_id":CommandId::new(),"previous_command_id":CommandId::new()}}
    })).unwrap();
    command.result=Some(CommandOutput::Agent {agent:AgentProgress {
        session_id:command.session_id(),message_id:agent_message_id(id),phase:AgentPhase::Failed,
        summary:format!("{SESSION_STOPPED_PREFIX}\nOpenCode execution stopped; session, history and worktree retained. Queued prompts continue automatically."),
    }});
    command
}

#[test]
fn stateless_continuation_assignment_fences_repeated_recovery_and_reassigned_runners() {
    let failed = interrupted();
    let owner = Workstream {
        id: failed.stream_id, project_id: ProjectId::new(), revision: Revision(1),
        goal: "Retain the implementation".into(), runner_id: failed.runner_id,
        ownership_epoch: failed.ownership_epoch, branch: "retained".into(),
        ticket_ids: vec![], status: StreamState::Failed, created_unix_ms: 1, checkpoint: None,
    };
    assert!(continuation_assignment_matches(Some(failed.id), &owner, &failed));
    let replacement = CommandId::new();
    for _ in 0..3 {
        assert!(!continuation_assignment_matches(Some(replacement), &owner, &failed),
            "The transaction's execution pointer prevents another replacement on later scheduler ticks");
    }
    assert!(!continuation_assignment_matches(None, &owner, &failed));
    for field in 0..3 {
        let mut changed = owner.clone();
        match field {
            0 => changed.id = StreamId::new(),
            1 => changed.runner_id = RunnerId::new(),
            _ => changed.ownership_epoch += 1,
        }
        assert!(!continuation_assignment_matches(Some(failed.id), &changed, &failed));
    }
}

#[test]
fn stateless_stopped_manual_implementer_recovers_without_archive_or_provider_error() {
    let mut command=interrupted();
    for manual in [true,false] {
        for role in ["","implementer"] {
            let spec=command.agent_spec.as_mut().unwrap();
            spec.manual_turn=manual;
            spec.role=role.into();
            assert!(automatic_retry_allowed(&command,false,false),
                "Manual ownership is not a stop request");
            assert!(!automatic_retry_allowed(&command,false,true),
                "Even a recoverable interruption cannot override the user's stop");
        }
    }
    if let Some(CommandOutput::Agent {agent})=&mut command.result {
        agent.summary=PROVIDER_INTERRUPTED_SUMMARY.into();
    }
    assert!(automatic_retry_allowed(&command,false,false));
    assert!(!automatic_retry_allowed(&command,false,true));
}

#[test]
fn stateless_stopped_recovery_does_not_repeat_completed_or_permanent_failures() {
    let original=interrupted();
    for role in ["reviewer","orchestrator",factory_protocol::directs::ROLE] {
        let mut command=original.clone();
        command.agent_spec.as_mut().unwrap().role=role.into();
        assert!(!automatic_retry_allowed(&command,false,false));
    }
    for state in [CommandState::Pending,CommandState::Accepted,CommandState::Succeeded] {
        let mut command=original.clone();
        command.state=state;
        assert!(!automatic_retry_allowed(&command,false,false));
    }
    let mut command=original.clone();
    command.agent_spec.as_mut().unwrap().read_only=true;
    assert!(!automatic_retry_allowed(&command,false,false));
    let mut command=original;
    if let Some(CommandOutput::Agent {agent})=&mut command.result {
        agent.summary="Invalid model configuration".into();
    }
    assert!(!automatic_retry_allowed(&command,false,false));
    assert!(automatic_retry_allowed(&command,true,false),"A separately verified legacy outage can resume");
    assert!(!automatic_retry_allowed(&command,true,true));
}

#[test]
fn stateless_stopped_recovery_selection_is_archive_independent_and_fences_before_limit() {
    assert!(!STOPPED_RECOVERY_CANDIDATES.contains("archive_status"));
    assert!(!STOPPED_RECOVERY_CANDIDATES.contains("final_scan_complete"));
    let before_limit=STOPPED_RECOVERY_CANDIDATES.split("LIMIT 25").next().unwrap();
    for table in ["session_interrupts","runtime_terminations","session_closures","controls",
        "cancelled_prompts_without_session"] {
        assert!(before_limit.contains(table),"Stopped rows must not starve automatic recovery: {table}");
        assert!(STOPPED_RECOVERY_BLOCKED.contains(table),"Recheck user authority during admission: {table}");
    }
    let source=include_str!("../../../../src/store/tasks/retry.rs");
    let admission=source.rsplit_once("fn retry_failed_inner(").unwrap().1;
    assert!(admission.contains("automatic_retry_allowed(&failed,legacy_outage,stopped_recovery_blocked(tx,&failed)?)"));
    let manual=admission.split("if automatic && continue_session").nth(1).unwrap()
        .split("if let Some(plan)").next().unwrap();
    assert!(manual.contains("Store::prompt_manual_session_in"));
    assert!(!manual.contains("PROVIDER_INTERRUPTED_SUMMARY"),
        "Manual conversations must use the same technical-interruption policy");
}

#[test]
fn stateless_stopped_recovery_uses_the_same_session_model_resolution_as_rework() {
    // The resolver's decision table is tested in session_options. Bind both
    // automatic admission paths to it so recovery cannot restore old pins.
    let recovery = include_str!("../../../../src/store/tasks.rs")
        .rsplit_once("\npub(super) fn continue_failed_agent(").unwrap().1
        .split("\nfn retry_failed_inner(").next().unwrap();
    let rework = include_str!("../../../../src/store/validation.rs")
        .split("pub(super) fn dispatch(").nth(1).unwrap();
    for admission in [recovery, rework] {
        assert!(admission.contains("session_options::continuation_model(tx,"));
        assert!(!admission.contains("models::ticket(tx,"));
        assert!(admission.contains("Some(&model)"));
    }
}
