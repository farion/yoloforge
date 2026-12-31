use super::*;
use crate::store::structured_storage::event_replay::check_original;

fn pending_command() -> RunnerCommand {
    RunnerCommand {
        id: CommandId::new(),
        stream_id: StreamId::new(),
        runner_id: RunnerId::new(),
        ownership_epoch: 1,
        kind: CommandKind::RunAgent,
        state: CommandState::Pending,
        result: None,
        intent_key: None,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
        created_unix_ms: 1,
    }
}

#[test]
fn stateless_chat_admin_target_never_falls_back_to_initial_input_or_a_new_run() {
    let command = pending_command();
    let target = Some(command.id);
    let route = |current, target| {
        input_inbox(
            TicketState::Ready,
            current,
            false,
            PromptDelivery::Steer,
            target,
            &[command.runner_id],
        )
    };
    assert!(route(None, None).unwrap().is_none());
    assert!(matches!(route(None, target), Err(StoreError::WorkConflict)));
    assert!(matches!(
        route(Some(&command), Some(CommandId::new())),
        Err(StoreError::WorkConflict)
    ));
    assert_eq!(
        route(Some(&command), target).unwrap().unwrap().id,
        command.id
    );
}

#[test]
fn stateless_dispatched_commands_only_accept_supported_unsealed_inbox_delivery() {
    use PromptDelivery::{Interrupt, Steer};
    use TicketState::{DiscussionRunning, InProgress, Validating};
    let mut command = pending_command();
    let supported = [command.runner_id];
    for state in [CommandState::Pending, CommandState::Accepted] {
        command.state = state;
        let route = |status, sealed, delivery, runners: &[RunnerId]| {
            input_inbox(status, Some(&command), sealed, delivery, None, runners)
        };
        assert_eq!(
            route(InProgress, false, Steer, &supported)
                .unwrap()
                .unwrap()
                .id,
            command.id
        );
        assert!(matches!(
            route(InProgress, false, Steer, &[]),
            Err(StoreError::Invalid(_))
        ));
        for delivery in [Steer, Interrupt] {
            assert!(matches!(
                route(InProgress, true, delivery, &supported),
                Err(StoreError::WorkConflict)
            ));
            assert!(matches!(
                route(Validating, false, delivery, &supported),
                Err(StoreError::WorkConflict)
            ));
        }
        assert!(matches!(
            route(DiscussionRunning, false, Interrupt, &supported),
            Err(StoreError::WorkConflict)
        ));
    }
    command.state = CommandState::Pending;
    assert!(matches!(
        input_inbox(
            InProgress,
            Some(&command),
            false,
            Interrupt,
            None,
            &supported
        ),
        Err(StoreError::WorkConflict)
    ));
    command.state = CommandState::Accepted;
    assert_eq!(
        input_inbox(
            InProgress,
            Some(&command),
            false,
            Interrupt,
            None,
            &supported
        )
        .unwrap()
        .unwrap()
        .id,
        command.id
    );
    for state in [CommandState::Succeeded, CommandState::Failed] {
        command.state = state;
        assert!(matches!(
            input_inbox(InProgress, Some(&command), false, Steer, None, &supported),
            Err(StoreError::WorkConflict)
        ));
    }
}

#[test]
fn stateless_initial_requirements_preserve_user_text_order_and_attachments() {
    let image = PromptImage {
        name: "screen.png".into(),
        mime: "image/png".into(),
        data: "YQ==".into(),
    };
    let file = PromptFile {
        name: "notes.txt".into(),
        mime: "text/plain".into(),
        data: "Yg==".into(),
    };
    for original in [None, Some("user"), Some("")] {
        let mut spec: AgentSpec = serde_json::from_value(serde_json::json!({
            "prompt": "opening", "user_prompt": original, "profile": ExecutionProfile::default()
        }))
        .unwrap();
        append_requirement(
            &mut spec,
            101,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "first".into(),
                images: vec![image.clone()],
                files: vec![],
            },
        );
        append_requirement(
            &mut spec,
            102,
            PromptSession {
                request_id: RequestId::new(),
                prompt: "second".into(),
                images: vec![],
                files: vec![file.clone()],
            },
        );
        assert_eq!(spec.user_prompt.as_deref(), original.or(Some("opening")));
        assert_eq!(spec.prompt, "opening\n\nAdditional Intent requirement (101):\nfirst\n\nAdditional Intent requirement (102):\nsecond");
        assert_eq!(spec.images, [image.clone()]);
        assert_eq!(spec.files, [file.clone()]);
    }
}

#[test]
fn stateless_queue_owns_input_bytes_and_requires_an_existing_command_when_bound() {
    let workflows = include_str!("../../../../postgres/current/workflows.sql");
    let queue = workflows
        .split_once("CREATE TABLE session_prompt_queue(")
        .unwrap()
        .1
        .split_once(");")
        .unwrap()
        .0;
    assert!(queue.contains(r#"command_id text COLLATE "C" REFERENCES commands(id) ON DELETE CASCADE DEFERRABLE INITIALLY IMMEDIATE"#));
    assert!(queue.contains("prompt_utf8 bytea NOT NULL"));
    for schema in [
        include_str!("../../../../postgres/167_intent_inputs.sql"),
        include_str!("../../../../postgres/current/relationships.sql"),
    ] {
        assert!(schema.contains("sequence bigint PRIMARY KEY REFERENCES session_prompt_queue(sequence) ON DELETE CASCADE"));
        assert!(schema.contains(
            "sequence bigint NOT NULL REFERENCES intent_inputs(sequence) ON DELETE CASCADE"
        ));
        assert!(schema.contains("PRIMARY KEY(sequence,command_id)"));
        assert!(schema.contains("CHECK(processed_ms IS NULL OR delivered_ms IS NOT NULL)"));
        assert!(!schema.contains("prompt_utf8"));
    }
}

#[test]
fn stateless_recovery_only_claims_unassigned_rows_and_records_each_consuming_run() {
    assert!(INITIAL_INPUTS.contains("JOIN session_prompt_queue q ON q.sequence=i.sequence LEFT JOIN commands c ON c.id=q.command_id"));
    assert!(INITIAL_INPUTS.contains("WHERE i.ticket_id=$1 AND i.processed_ms IS NULL AND (q.command_id IS NULL OR c.state IN ('succeeded','failed'))"));
    assert!(INITIAL_INPUTS.contains("AND NOT EXISTS(SELECT 1 FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$2)"));
    assert!(INITIAL_INPUTS.ends_with("ORDER BY q.sequence"));
    assert_eq!(
        CLAIM_UNASSIGNED,
        "UPDATE session_prompt_queue SET command_id=$1 WHERE sequence=$2 AND command_id IS NULL"
    );
    assert_eq!(
        RECORD_RUN,
        "INSERT INTO intent_input_runs(sequence,command_id,initial_input) VALUES($1,$2,$3)"
    );
}

#[test]
fn stateless_review_waits_for_ticket_and_run_inputs_except_cancelled_deliveries() {
    assert!(REVIEW_READY.starts_with("SELECT NOT EXISTS(SELECT 1 FROM intent_inputs i"));
    assert!(REVIEW_READY.contains("WHERE (EXISTS(SELECT 1 FROM intent_input_commands own WHERE own.command_id=$1 AND own.ticket_id=i.ticket_id)"));
    assert!(REVIEW_READY.contains("OR EXISTS(SELECT 1 FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$1))"));
    assert!(REVIEW_READY.contains("AND i.processed_ms IS NULL"));
    for query in [INITIAL_INPUTS, REVIEW_READY] {
        assert!(query.contains("AND NOT EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=i.sequence AND d.actual='cancelled')"));
    }
}

#[test]
fn stateless_receipt_updates_require_run_ownership_and_prior_delivery() {
    for update in [DELIVER_INITIAL, PROCESS_DELIVERED] {
        assert!(update
            .contains("FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$1"));
    }
    assert!(DELIVER_INITIAL.contains("SET delivered_ms=COALESCE(delivered_ms,$2)"));
    assert!(DELIVER_INITIAL.ends_with("AND r.initial_input AND i.delivered_ms IS NULL"));
    assert!(!DELIVER_INITIAL.contains("processed_ms"));
    assert!(PROCESS_DELIVERED.contains("SET processed_ms=COALESCE(processed_ms,$2)"));
    assert!(
        PROCESS_DELIVERED.ends_with("AND i.delivered_ms IS NOT NULL AND i.processed_ms IS NULL")
    );
    assert!(!PROCESS_DELIVERED.contains("initial_input"));
}

#[test]
fn stateless_request_replay_uses_supported_relational_contracts() {
    check_original(
        Some(("intent.input_accepted", "ticket")),
        "ticket",
        &serde_json::json!("12"),
    )
    .unwrap();
    check_original(
        Some(("session.followup_pending", "ticket")),
        "ticket",
        &serde_json::json!(true),
    )
    .unwrap();
    check_original(None, "request", &serde_json::json!(true)).unwrap();
}

#[test]
fn stateless_receipt_policy_requires_a_successful_turn_result_not_admission_or_snapshot() {
    let mut command = pending_command();
    assert!(receipt_updates(&command).is_empty());
    command.state = CommandState::Accepted;
    assert!(receipt_updates(&command).is_empty());
    let mut agent = AgentProgress {
        session_id: "native".into(),
        message_id: "input".into(),
        phase: AgentPhase::Running,
        summary: String::new(),
    };
    command.agent_progress = Some(agent.clone());
    assert_eq!(receipt_updates(&command), &[DELIVER_INITIAL]);
    command.state = CommandState::Pending;
    assert!(receipt_updates(&command).is_empty());
    command.state = CommandState::Accepted;
    agent.phase = AgentPhase::WaitingInput;
    command.agent_progress = Some(agent.clone());
    assert_eq!(receipt_updates(&command), &[DELIVER_INITIAL]);
    for state in [
        CommandState::Accepted,
        CommandState::Failed,
        CommandState::Succeeded,
    ] {
        command.state = state;
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\n{SESSION_STOPPED_PREFIX}");
        command.result = Some(CommandOutput::Agent {
            agent: agent.clone(),
        });
        assert_eq!(
            receipt_updates(&command),
            &[DELIVER_INITIAL],
            "Interrupted snapshots must retain requirements for recovery"
        );
    }
    command.state = CommandState::Succeeded;
    agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nFinished");
    command.result = Some(CommandOutput::Agent {
        agent: agent.clone(),
    });
    assert_eq!(
        receipt_updates(&command),
        &[DELIVER_INITIAL, PROCESS_DELIVERED]
    );
    command.state = CommandState::Failed;
    assert_eq!(receipt_updates(&command), &[DELIVER_INITIAL]);
    command.agent_progress = None;
    command.state = CommandState::Succeeded;
    assert_eq!(
        receipt_updates(&command),
        &[DELIVER_INITIAL, PROCESS_DELIVERED]
    );
}
