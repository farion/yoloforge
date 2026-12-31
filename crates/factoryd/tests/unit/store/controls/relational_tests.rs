use super::*;

#[test]
fn stateless_closed_owner_releases_a_confirmed_missing_native_session_not_a_normal_pause() {
    for owner_closed in [false, true] {
        for presence in [None, Some(false), Some(true)] {
            assert_eq!(
                cancelled_native_stop_complete(
                    PauseState::HeldBeforeExecution,
                    presence,
                    owner_closed
                ),
                owner_closed
            );
            assert_eq!(
                cancelled_native_stop_complete(
                    PauseState::SessionInterrupted,
                    presence,
                    owner_closed
                ),
                owner_closed && presence == Some(false)
            );
            for state in [
                PauseState::Requested,
                PauseState::InterruptUnverified,
                PauseState::Frozen,
                PauseState::Released,
            ] {
                assert!(!cancelled_native_stop_complete(
                    state,
                    presence,
                    owner_closed
                ));
            }
        }
    }
    let legacy: ReportControl = serde_json::from_value(serde_json::json!({
        "control_request":RequestId::new(),"ownership_epoch":1,
        "state":"session_interrupted","summary":"Paused"
    }))
    .unwrap();
    assert!(legacy.native_session_present.is_none());
}

fn example() -> StreamControl {
    StreamControl {
        retry: Some(ControlRetry {
            previous_request: RequestId::new(),
            reason: "Retry — same runtime\\n".into(),
        }),
        action: ControlAction::Resume,
        proof: Some(ContainmentProof {
            container_id: "a".repeat(64),
            started_at: "2026-12-04T10:00:00Z".into(),
            frozen: false,
            observed_unix_ms: u64::MAX,
        }),
        stream_id: StreamId::new(),
        request_id: RequestId::new(),
        command_id: Some(CommandId::new()),
        state: PauseState::ResumeRequested,
        summary: "Awaiting thaw verification — keep reservation".into(),
        previous_status: StreamState::WaitingInput,
    }
}

#[test]
fn stateless_only_confirmed_stop_of_the_same_chat_finishes_the_turn() {
    let mut control = example();
    control.proof = None;
    control.action = ControlAction::Pause;
    control.state = PauseState::InterruptUnverified;
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":control.command_id,"stream_id":control.stream_id,"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1,
        "agent_spec":{"role":"direct","prompt":"Work","profile":ExecutionProfile::default()}
    }))
    .unwrap();
    assert!(!confirmed_chat_stop(&command, &control));
    control.state = PauseState::SessionInterrupted;
    assert!(confirmed_chat_stop(&command, &control));
    control.command_id = Some(CommandId::new());
    assert!(!confirmed_chat_stop(&command, &control));
    control.command_id = Some(command.id);
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    assert!(!confirmed_chat_stop(&command, &control));
}

#[test]
fn stateless_chat_admin_retry_restarts_the_same_real_transition_and_fences_stale_proofs() {
    for action in [ControlAction::Pause, ControlAction::Resume] {
        let mut initial = example();
        initial.action = action;
        initial.state = PauseState::InterruptUnverified;
        let body = RetryControl {
            request_id: RequestId::new(),
            expected_revision: Revision(9),
            previous_request: initial.request_id,
            expected_proof: initial.proof.clone().unwrap(),
            reason: "Original Runner reconnected".into(),
        };
        let next = retry_control_transition(initial.clone(), &body).unwrap();
        assert_eq!(
            next.state,
            if action == ControlAction::Pause {
                PauseState::Requested
            } else {
                PauseState::ResumeRequested
            }
        );
        assert_eq!(next.command_id, initial.command_id);
        assert_eq!(next.stream_id, initial.stream_id);
        assert_eq!(next.proof, initial.proof);
        assert_eq!(next.request_id, body.request_id);
        assert_eq!(
            next.retry.as_ref().unwrap().previous_request,
            initial.request_id
        );
        assert!(
            retry_control_transition(next.clone(), &body).is_err(),
            "Only the durable request receipt may replay; do not dispatch a second transition"
        );
        let mut concurrent = body.clone();
        concurrent.request_id = RequestId::new();
        assert!(retry_control_transition(next, &concurrent).is_err());
        concurrent.previous_request = RequestId::new();
        assert!(retry_control_transition(initial.clone(), &concurrent).is_err());
        concurrent = body.clone();
        concurrent.expected_proof.container_id = "b".repeat(64);
        assert!(retry_control_transition(initial.clone(), &concurrent).is_err());
        concurrent = body.clone();
        concurrent.expected_proof.started_at = "another runtime".into();
        assert!(retry_control_transition(initial, &concurrent).is_err());
    }
}

#[test]
fn stateless_former_manual_pauses_release_without_replacing_the_execution() {
    let mut control = example();
    let active: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":control.command_id.unwrap(),"stream_id":control.stream_id,"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    control.action = ControlAction::Pause;
    control.state = PauseState::HeldBeforeExecution;
    assert_eq!(
        automatic_release_state(&control, None, false),
        Some(PauseState::Released)
    );
    assert_eq!(automatic_release_state(&control, None, true), None);
    control.state = PauseState::SessionInterrupted;
    assert_eq!(
        automatic_release_state(&control, Some(&active), false),
        Some(PauseState::Released)
    );
    assert_eq!(
        automatic_release_state(&control, None, false),
        Some(PauseState::Released)
    );
    assert_eq!(automatic_release_state(&control, Some(&active), true), None);
    control.state = PauseState::Frozen;
    assert_eq!(
        automatic_release_state(&control, Some(&active), false),
        None
    );
    control.proof.as_mut().unwrap().frozen = true;
    assert_eq!(
        automatic_release_state(&control, Some(&active), false),
        Some(PauseState::ResumeRequested)
    );
    assert_eq!(automatic_release_state(&control, Some(&active), true), None);
    assert_eq!(automatic_release_state(&control, None, false), None);
    let mut unrelated = active.clone();
    unrelated.id = CommandId::new();
    assert_eq!(
        automatic_release_state(&control, Some(&unrelated), false),
        None
    );
    control.state = PauseState::SessionInterrupted;
    assert_eq!(
        automatic_release_state(&control, Some(&unrelated), false),
        None
    );
    for state in [
        PauseState::Requested,
        PauseState::InterruptUnverified,
        PauseState::ResumeRequested,
        PauseState::Released,
    ] {
        control.state = state;
        assert_eq!(
            automatic_release_state(&control, Some(&active), false),
            None,
            "Do not replace an in-flight stop, thaw or concrete control error"
        );
    }
}

#[test]
fn stateless_native_resume_preserves_the_original_accepted_command_reservation() {
    let id = CommandId::new();
    let mut active: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":id,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
    }))
    .unwrap();
    assert!(
        interrupted_resume_matches(Some(id), Some(&active)),
        "A native session pause keeps the original command accepted until explicit resume"
    );
    assert!(interrupted_resume_matches(Some(id), None));
    assert!(!interrupted_resume_matches(
        Some(CommandId::new()),
        Some(&active)
    ));
    assert!(!interrupted_resume_matches(None, Some(&active)));
    active.kind = CommandKind::PrepareWorkspace;
    assert!(!interrupted_resume_matches(Some(id), Some(&active)));
    active.kind = CommandKind::RunAgent;
    active.state = CommandState::Pending;
    assert!(!interrupted_resume_matches(Some(id), Some(&active)));
}

// Compile-only without explicit database test permission.
