use super::*;

fn commands() -> (RunnerCommand, RunnerCommand) {
    let source: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
        "workspace_spec":{"project_id":ProjectId::new(),"branch":"retained","base_branch":"main"},
        "agent_spec":{"prompt":"Original request","profile":ExecutionProfile::default()},
        "result":{"agent":{"session_id":"session","message_id":"message","phase":"succeeded",
            "summary":"[yoloforge:publication-prepared]\nCompleted implementation; follow-up still pending."}}
    })).unwrap();
    let mut failed = source.clone();
    failed.id = CommandId::new();
    failed.state = CommandState::Failed;
    failed.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: source.id,
        previous_command_id: source.id,
    });
    failed.result = Some(CommandOutput::Agent { agent: AgentProgress {
        session_id:failed.session_id(), message_id:agent_message_id(failed.id),
        phase:AgentPhase::Failed,
        summary:"[yoloforge:session-stopped]\nOpenCode continuation stopped before sending the prompt; worktree retained.\nUrsache: Continuation session missing; never recreate it".into(),
    }});
    (failed, source)
}

#[test]
fn stateless_worker_session_lost_requires_the_exact_owned_terminal_receipt_and_reconciles_not_replays(
) {
    let (mut failed, _) = commands();
    if let Some(CommandOutput::Agent { agent }) = &mut failed.result {
        agent.summary = WORKER_SESSION_LOST.into();
    }
    assert!(lost_worker(&failed));
    let directions = serde_json::json!([
        {"user":"Fix line wrapping","followup_prompts":["Review: both test commands failed to start"]},
        {"user":"Preserve all edits; no push or merge"}
    ]);
    let prompt = reconciliation_prompt(
        &failed,
        &directions,
        &serde_json::json!([{"title":"Choose the remaining option"}]),
    )
    .unwrap();
    assert!(prompt.contains("AFTER a prompt submission was attempted"));
    assert!(prompt.contains("Never repeat external actions"));
    assert!(prompt.contains("both test commands failed to start"));
    assert!(prompt.contains("fresh Review"));
    assert!(prompt.contains("Choose the remaining option"));
    assert!(prompt.contains("Do not assume approval"));
    assert!(prompt.contains(&failed.agent_spec.as_ref().unwrap().prompt));
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Succeeded,
    ] {
        let mut other = failed.clone();
        other.state = state;
        assert!(!lost_worker(&other));
    }
    for field in 0..7 {
        let mut other = failed.clone();
        let spec = other.agent_spec.as_mut().unwrap();
        match field {
            0 => spec.role = "reviewer".into(),
            1 => spec.manual_turn = true,
            2 => spec.discussion = true,
            3 => spec.read_only = true,
            _ => {
                if let Some(CommandOutput::Agent { agent }) = &mut other.result {
                    match field {
                        4 => agent.session_id = "another-session".into(),
                        5 => agent.message_id = "another-message".into(),
                        _ => agent.summary.push_str("\nnot an exact receipt"),
                    }
                }
            }
        }
        assert!(!lost_worker(&other));
    }
}

#[test]
fn stateless_missing_context_restarts_only_an_unsent_followup_after_a_completed_turn() {
    let (failed, source) = commands();
    assert!(completed_source(&failed, &source));
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Failed,
    ] {
        let mut source = source.clone();
        source.state = state;
        assert!(!completed_source(&failed, &source));
    }
    for state in [
        CommandState::Pending,
        CommandState::Accepted,
        CommandState::Succeeded,
    ] {
        let mut failed = failed.clone();
        failed.state = state;
        assert!(!completed_source(&failed, &source));
    }
    let mut uncertain = failed.clone();
    if let Some(CommandOutput::Agent { agent }) = &mut uncertain.result {
        agent.summary = "Continuation session missing; never recreate it".into();
    }
    assert!(
        !completed_source(&uncertain, &source),
        "Missing session alone never authorizes replay"
    );
    let mut interrupted = source.clone();
    if let Some(CommandOutput::Agent { agent }) = &mut interrupted.result {
        agent.phase = AgentPhase::Interrupted;
    }
    assert!(!completed_source(&failed, &interrupted));
}

#[test]
fn stateless_missing_context_preserves_runner_workspace_ownership_and_worker_scope() {
    let (failed, source) = commands();
    for field in 0..5 {
        let mut other = source.clone();
        match field {
            0 => other.runner_id = RunnerId::new(),
            1 => other.stream_id = StreamId::new(),
            2 => other.ownership_epoch += 1,
            3 => other.workspace_spec.as_mut().unwrap().branch = "other".into(),
            _ => {
                other.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
                    root_command_id: CommandId::new(),
                    previous_command_id: source.id,
                })
            }
        }
        assert!(!completed_source(&failed, &other));
    }
    for role in ["reviewer", "orchestrator", factory_protocol::directs::ROLE] {
        let mut other = failed.clone();
        other.agent_spec.as_mut().unwrap().role = role.into();
        assert!(!completed_source(&other, &source));
    }
    let mut manual = failed;
    manual.agent_spec.as_mut().unwrap().manual_turn = true;
    assert!(!completed_source(&manual, &source));
}
