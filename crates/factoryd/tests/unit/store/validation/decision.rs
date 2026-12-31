use super::*;
use serde_json::json;

#[test]
fn stateless_noca_33_stop_is_reviewable_after_git_add_timeout_without_approving_files() {
    let mut source: RunnerCommand = serde_json::from_value(json!({
        "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
        "ownership_epoch":1, "kind":"run_agent", "state":"succeeded", "created_unix_ms":1,
        "agent_spec":{"prompt":"Weiterarbeiten", "manual_turn":true,
            "profile":ExecutionProfile::default(), "defer_publication":true},
        "result":{"agent":{"session_id":"session", "message_id":"message", "phase":"succeeded",
            "summary":format!("{PUBLICATION_BLOCKED_PREFIX}\nGit add timed out after 120s\n\nAgentenergebnis:\nNOCA-33 ist gestoppt.")
        }}
    })).unwrap();
    let quote = "hör mal hier auf";
    let directions = json!([direction(
        Some("Weiterarbeiten"),
        vec![],
        vec![
            json!({"question":"Stuhl oder Spüle?", "answer":{"q0":"hör mal hier auf NOCA-32 macht das gleiche"}})
        ]
    )]);
    let review = |source: &RunnerCommand, reply: &str| {
        for_review(parse_decision(reply, true), true, source, |text| {
            Ok(user_quote(&directions, text))
        })
        .unwrap()
    };
    let stop = json!({"action":"approve_stop","no_change_reason":quote}).to_string();
    assert!(report_available(&source));
    assert!(!review_handoff_ready(&source));
    assert!(matches!(
        review(&source, &stop),
        Some(Decision::ApproveStop { .. })
    ));
    assert!(!user_quote(&directions, "Stuhl oder Spüle?"));
    assert!(!user_quote(&directions, "NOCA-33 ist gestoppt."));
    assert!(review(
        &source,
        r#"{"action":"approve_stop","no_change_reason":"erfunden"}"#
    )
    .is_none());
    for reply in [
        r#"{"action":"approve"}"#,
        r#"{"action":"request_snapshot"}"#,
        r#"{"action":"rework","problem":"Problem","evidence":"Ort","followup":"Weiter"}"#,
    ] {
        assert!(matches!(
            review(&source, reply),
            Some(Decision::RequestSnapshot {})
        ));
    }
    let Some(CommandOutput::Agent { agent }) = &mut source.result else {
        panic!()
    };
    agent.summary =
        format!("{PUBLICATION_PREPARED_PREFIX}\n\nAgentenergebnis:\nNOCA-33 ist gestoppt.");
    assert!(matches!(
        review(&source, &stop),
        Some(Decision::ApproveStop { .. })
    ));
    assert!(review(&source, r#"{"action":"request_snapshot"}"#).is_none());
    assert!(matches!(
        review(&source, r#"{"action":"approve"}"#),
        Some(Decision::Approve { .. })
    ));
    source.state = CommandState::Failed;
    assert!(review(&source, &stop).is_none());
}
