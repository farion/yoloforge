use super::*;

#[test]
pub(super) fn usage_deduplicates_continuation_snapshots_and_preserves_unknown_coverage() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usage.db");
    let store = Store::open_test(&path).unwrap();
    let first = command(&store);
    let project = store.snapshot().unwrap().projects[0].id;
    let message = |input, cost| {
        serde_json::json!({"id":"msg_usage","type":"assistant",
        "model":{"providerID":"openai","id":"test"},"time":{"created":20,"completed":21},
        "tokens":{"input":input,"output":5,"reasoning":2,"cache":{"read":3,"write":0}},"cost":cost})
    };
    let prompt =
        |id, created| json!({"id":agent_message_id(id),"type":"user","time":{"created":created}});
    let batch = |revision, messages, final_scan_complete| ReportArchive {
        ownership_epoch: 1,
        batch: ArchiveBatch {
            session_id: first.session_id(),
            revision,
            captured_unix_ms: revision,
            final_scan_complete,
            messages,
        },
    };
    let initial = batch(1, vec![prompt(first.id, 10), message(10, 0.1)], false);
    store
        .report_archive(first.runner_id, first.id, initial.clone())
        .unwrap();
    store
        .report_archive(first.runner_id, first.id, initial)
        .unwrap();
    store
        .report_archive(
            first.runner_id,
            first.id,
            batch(2, vec![message(12, 0.2)], true),
        )
        .unwrap();
    store
        .complete(
            first.runner_id,
            first.id,
            CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                result: CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: first.session_id(),
                        message_id: agent_message_id(first.id),
                        phase: AgentPhase::Succeeded,
                        summary: "done".into(),
                    },
                },
            },
        )
        .unwrap();
    let next = store
        .continue_agent(
            first.stream_id,
            ContinueAgent {
                request_id: RequestId::new(),
                expected_revision: store.snapshot().unwrap().streams[0].revision,
                previous_command_id: first.id,
                prompt: "next".into(),
            },
        )
        .unwrap();
    let budget_request = SetTokenBudget {
        request_id: RequestId::new(),
        expected_revision: Revision(0),
        limits: TokenLimits {
            work: Some(17),
            orchestration: None,
            memory: None,
        },
    };
    let budget = store
        .set_token_budget(project, budget_request.clone())
        .unwrap();
    assert_eq!(
        store.set_token_budget(project, budget_request).unwrap(),
        budget
    );
    assert!(
        store
            .acknowledge_supported(
                next.runner_id,
                next.id,
                AckCommand {
                    request_id: RequestId::new(),
                    ownership_epoch: 1
                },
                true
            )
            .is_err(),
        "Pending starts must recheck the latest budget"
    );
    store
        .set_token_budget(
            project,
            SetTokenBudget {
                request_id: RequestId::new(),
                expected_revision: budget.revision,
                limits: TokenLimits {
                    work: Some(18),
                    ..Default::default()
                },
            },
        )
        .unwrap();
    store
        .acknowledge_supported(
            next.runner_id,
            next.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
            true,
        )
        .unwrap();
    store.report_archive(next.runner_id,next.id,batch(1,vec![message(12,0.2),serde_json::json!({
        "id":"msg_unknown_usage","type":"assistant","model":{"providerID":"openai","id":"test"},"time":{"created":1},"tokens":-1,"cost":"unknown"
    })],false)).unwrap();
    let report = store.project_usage(project).unwrap();
    assert_eq!(report.first_observed_unix_ms, Some(20));
    let budget = store.token_budget(project).unwrap();
    store
        .set_token_budget(
            project,
            SetTokenBudget {
                request_id: RequestId::new(),
                expected_revision: budget.revision,
                limits: TokenLimits {
                    work: Some(0),
                    ..Default::default()
                },
            },
        )
        .unwrap();
    assert_eq!(
        store
            .acknowledge_supported(
                next.runner_id,
                next.id,
                AckCommand {
                    request_id: RequestId::new(),
                    ownership_epoch: 1
                },
                true
            )
            .unwrap()
            .state,
        CommandState::Accepted,
        "Lowering limits must not revoke an accepted command"
    );
    let report = ProjectUsage {
        token_budget: Some(store.token_budget(project).unwrap()),
        ..report
    };
    assert_eq!(report.groups.len(), 1);
    let group = &report.groups[0];
    assert_eq!(group.assistant_messages, 2);
    assert_eq!(group.unfinished_messages, 1);
    assert_eq!(group.messages_missing_tokens, 1);
    assert_eq!(group.messages_missing_cost, 1);
    assert_eq!(group.tokens.input, 12);
    assert_eq!(group.tokens.output, 5);
    assert_eq!(group.tokens.reasoning, 2);
    assert_eq!(group.tokens.cache.read, 3);
    assert_eq!(group.reported_cost_usd, 0.2);
    assert_eq!(group.model_id.as_deref(), Some("test"));
    assert_eq!(group.role, "work");
    drop(store);
    let store = Store::open_test(&path).unwrap();
    assert_eq!(store.project_usage(project).unwrap(), report);
    assert!(store.project_usage(ProjectId::new()).is_err());
    let totals = store.desktop_snapshot().unwrap().token_totals;
    assert_eq!(totals.by_session, [(first.id, 17)].into());
    assert_eq!(totals.by_execution, [(first.id, 17)].into());

    let mut followup = message(25, 0.1);
    followup["id"] = json!("msg_followup");
    followup["time"] = json!({"created":40});
    let mut manual = message(5, 0.1);
    manual["id"] = json!("msg_manual_response");
    manual["time"] = json!({"created":60});
    store
        .report_archive(
            next.runner_id,
            next.id,
            batch(
                2,
                vec![
                    prompt(first.id, 10),
                    message(12, 0.2),
                    prompt(next.id, 30),
                    followup,
                    json!({"id":"msg_manual_prompt","type":"user","time":{"created":50}}),
                    manual,
                ],
                false,
            ),
        )
        .unwrap();
    let totals = store.desktop_snapshot().unwrap().token_totals;
    assert_eq!(totals.by_session, [(first.id, 57)].into());
    assert_eq!(totals.by_execution, [(first.id, 17), (next.id, 30)].into());
    assert!(store.snapshot().unwrap().token_totals.by_session.is_empty());
}
