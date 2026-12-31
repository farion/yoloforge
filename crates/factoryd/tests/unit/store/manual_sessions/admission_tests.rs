use super::*;

#[test]
fn stateless_manual_messages_wait_for_both_the_predecessor_and_capacity() {
    assert!(defer_turn(true, true));
    assert!(defer_turn(true, false));
    assert!(defer_turn(false, false));
    assert!(!defer_turn(false, true));
}

#[test]
fn stateless_deferred_dispatch_requires_the_held_predecessor_and_orders_pending_rows() {
    let project = ProjectId::new();
    let sql = deferred_selection(Some(project));
    assert!(sql.contains(&format!("s.project_id='{project}'")));
    assert!(sql.ends_with("AND state='pending' ORDER BY rowid NULLS FIRST,root_id"));
    assert!(!deferred_selection(None).contains("s.project_id"));
    let previous = CommandId::new();
    let root = CommandId::new();
    let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
        "ownership_epoch":1,"kind":"run_agent","state":"pending","created_unix_ms":1,
        "agent_spec":{"profile":ExecutionProfile::default(),"prompt":"Continue", "manual_turn":true,
            "continuation":{"root_command_id":root,"previous_command_id":previous}}
    }))
    .unwrap();
    assert!(matches_predecessor(&command, previous, true));
    assert!(!matches_predecessor(&command, root, true));
    assert!(!matches_predecessor(&command, previous, false));
    command.agent_spec.as_mut().unwrap().continuation = None;
    assert!(!matches_predecessor(&command, previous, true));
}

#[test]
fn stateless_followups_resume_automatically_independently_of_prompt_text() {
    for prompt in [
        "continue",
        "Bitte zusätzlich Barrierefreiheit berücksichtigen.",
        "Interview fortsetzen?",
    ] {
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
            "agent_spec":{"role":"implementer","manual_turn":true,"prompt":prompt,"profile":ExecutionProfile::default()}
        })).unwrap();
        for (phase, summary, ready) in [
            (
                AgentPhase::Succeeded,
                format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"),
                true,
            ),
            (
                AgentPhase::Running,
                format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"),
                false,
            ),
            (
                AgentPhase::Failed,
                format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved"),
                false,
            ),
            (
                AgentPhase::Succeeded,
                "Implementation finished without snapshot".into(),
                false,
            ),
            (
                AgentPhase::Succeeded,
                format!("{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}"),
                false,
            ),
        ] {
            command.result = Some(CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: command.session_id(),
                    message_id: agent_message_id(command.id),
                    phase,
                    summary,
                },
            });
            assert_eq!(review_handoff_ready(&command), ready, "{prompt}");
            assert_eq!(
                automatic_review_ready(&command, || Ok(false)).unwrap(),
                ready
            );
            if ready {
                assert!(automatic_review_ready(&command, || panic!(
                    "prepared snapshot is sufficient"
                ))
                .unwrap());
            } else {
                assert!(automatic_review_ready(&command, || Ok(true)).unwrap());
            }
        }
    }
}
