use super::*;

#[test]
pub(super) fn failed_review_snapshot_resumes_validation_without_reimplementation_or_publication() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("factory.state");
    let s = Store::open_test(&path).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Snapshot recovery".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let intent = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Work".into(),
            description: "Implement a change".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let run = s.pending(runner).unwrap().pop().unwrap();
    assert!(run.agent_spec.as_ref().unwrap().defer_publication);
    agent_reply(
        &s,
        &run,
        &format!(
            "{PUBLICATION_BLOCKED_PREFIX}\nSnapshot failed\n\nAgentenergebnis:\nImplemented change"
        ),
    );
    assert_eq!(
        s.task_payload(intent.id).unwrap().status,
        TicketState::SnapshotRetry
    );
    let grant_id = RequestId::new();
    assert!(!s
        .claim_review_snapshot_recovery(runner, run.id, grant_id)
        .unwrap());
    assert!(s
        .pending_review_snapshot_recoveries(runner)
        .unwrap()
        .is_empty());
    s.merger_tick().unwrap();
    let blocked = s.task_payload(intent.id).unwrap();
    assert_eq!(blocked.status, TicketState::SnapshotRetry);
    assert_eq!(blocked.routing_note, SNAPSHOT_RETRY_NOTE);
    assert!(
        s.pending_review_snapshot_recoveries(runner)
            .unwrap()
            .is_empty(),
        "Queued recovery still requires a final archive"
    );
    final_archive(&s, &run);
    // Model the canonical state after the one-time legacy migration. Readers
    // and polling must not reconstruct this state from the historical note.
    drop(s);
    factoryd::database::Connection::open_test(&path).unwrap().execute(
        "UPDATE tickets SET status='snapshot_retry',routing_note='Review-Snapshot ausstehend; Lösung im Intent.' WHERE id=$1",
        [intent.id.to_string()]).unwrap();
    let s = Store::open_test(&path).unwrap();
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    for rowid in -31..0 {
        let stale = CommandId::new();
        db.execute(
            "INSERT INTO commands(rowid,id,stream_id,runner_id,ownership_epoch,kind,state,intent_key,created_ms)
             SELECT $1,$2,stream_id,runner_id,ownership_epoch,kind,state,intent_key,created_ms FROM commands WHERE id=$3",
            factoryd::database::params![rowid, stale.to_string(), run.id.to_string()],
        ).unwrap();
        // Historical duplicate outcomes include their original execution
        // inputs/results, now stored as typed children rather than commands.data.
        for table in [
            "command_agents",
            "command_repo_skills",
            "command_factory_skills",
            "command_local_mcps",
            "command_mcp_arguments",
            "command_mcp_runners",
            "command_remote_mcps",
            "command_attachments",
            "command_workspaces",
            "command_harness_instructions",
            "command_progress",
            "command_results",
        ] {
            let mut statement = db
                .prepare(
                    "SELECT column_name FROM information_schema.columns
                WHERE table_schema=current_schema() AND table_name=$1 AND column_name<>'command_id'
                ORDER BY ordinal_position",
                )
                .unwrap();
            let columns = statement
                .query_map([table], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
                .join(",");
            db.execute(&format!("INSERT INTO {table}(command_id,{columns}) SELECT $1,{columns} FROM {table} WHERE command_id=$2"),
                factoryd::database::params![stale.to_string(),run.id.to_string()]).unwrap();
        }
    }
    s.merger_tick().unwrap();
    assert_eq!(
        s.task_payload(intent.id).unwrap().status,
        TicketState::SnapshotRetry
    );
    assert_eq!(
        s.pending_review_snapshot_recoveries(runner).unwrap(),
        vec![run.id]
    );
    assert!(
        s.pending_publication_recoveries(runner).unwrap().is_empty(),
        "Neither the current unreviewed snapshot nor older results may enter publication recovery"
    );
    assert!(s
        .pending_review_snapshot_recoveries(RunnerId::new())
        .unwrap()
        .is_empty());
    db.execute("DELETE FROM commands WHERE rowid BETWEEN -31 AND -1", [])
        .unwrap();
    db.execute(
        "UPDATE tickets SET updated_ms=0 WHERE id=$1",
        [intent.id.to_string()],
    )
    .unwrap();
    s.merger_tick().unwrap();
    assert_eq!(
        s.task_payload(intent.id).unwrap().status,
        TicketState::SnapshotRetry
    );
    assert_eq!(
        s.pending_review_snapshot_recoveries(runner).unwrap(),
        vec![run.id],
        "Age must not park a claimable recovery"
    );
    assert!(!s
        .claim_publication_recovery(runner, run.id, grant_id)
        .unwrap());
    assert!(!s
        .claim_review_snapshot_recovery(RunnerId::new(), run.id, grant_id)
        .unwrap());
    assert!(s
        .claim_review_snapshot_recovery(runner, run.id, grant_id)
        .unwrap());
    let recovery_error = "Review-Snapshot fehlgeschlagen: Git add timed out after 5s in /workspace; automatic retry follows";
    s.release_failed_publication_recovery(RunnerId::new(), run.id, grant_id, Some("wrong runner"))
        .unwrap();
    assert!(!s
        .task_history(intent.id, None)
        .unwrap()
        .entries
        .iter()
        .any(|e| e.message == "wrong runner"));
    for _ in 0..2 {
        s.release_failed_publication_recovery(runner, run.id, grant_id, Some(recovery_error))
            .unwrap();
        assert!(s
            .claim_review_snapshot_recovery(runner, run.id, grant_id)
            .unwrap());
    }
    let history = s.task_history(intent.id, None).unwrap();
    let failures = history
        .entries
        .iter()
        .filter(|e| e.message == recovery_error)
        .collect::<Vec<_>>();
    assert_eq!(
        failures.len(),
        1,
        "Identical retries must not flood intent history"
    );
    assert_eq!(failures[0].command_id, Some(run.id));
    assert_eq!(failures[0].level, factory_protocol::TaskHistoryLevel::Error);
    assert!(
        s.report_recovered_publication(
            runner,
            run.id,
            ReportRecoveredPublication {
                request_id: RequestId::new(),
                grant_id,
                ownership_epoch: run.ownership_epoch,
                base_branch: "main".into(),
                snapshot_commit: "a".repeat(40),
                target_commit: "b".repeat(40),
            }
        )
        .is_err(),
        "A snapshot grant cannot authorize publication"
    );
    let proof = ReportRecoveredReviewSnapshot {
        request_id: RequestId::new(),
        grant_id,
        ownership_epoch: run.ownership_epoch,
        snapshot_commit: "a".repeat(40),
        unchanged_tree: false,
    };
    s.report_recovered_review_snapshot(runner, run.id, proof.clone())
        .unwrap();
    s.report_recovered_review_snapshot(runner, run.id, proof)
        .unwrap();
    assert!(s
        .pending_review_snapshot_recoveries(runner)
        .unwrap()
        .is_empty());
    assert_eq!(
        s.task_payload(intent.id).unwrap().status,
        TicketState::ValidationQueued
    );
    assert_eq!(
        s.task_payload(intent.id).unwrap().execution_command,
        Some(run.id)
    );
    assert!(s
        .task_history(intent.id, None)
        .unwrap()
        .entries
        .iter()
        .any(|entry| entry.message == "Review-Snapshot nachträglich gesichert"));
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].agent_spec.as_ref().unwrap().role, "reviewer");
    approve_review(&s, runner);
    let pending = s.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let publication = &pending[0];
    assert_eq!(direct_merge_source(publication), Some(run.id));
    db.execute(
        "UPDATE command_agents SET role=$1,prompt_utf8=$2 WHERE command_id=$3",
        factoryd::database::params![
            APPROVED_PUBLICATION_ROLE,
            run.id.to_string().into_bytes(),
            publication.id.to_string()
        ],
    )
    .unwrap();
    s.merger_tick().unwrap();
    assert_eq!(
        s.command_payload(publication.id).unwrap().state,
        CommandState::Failed
    );
    db.execute(
        "UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1",
        [intent.id.to_string()],
    )
    .unwrap();
    s.merger_tick().unwrap();
    let publication = s.pending(runner).unwrap().pop().unwrap();
    assert_eq!(direct_merge_source(&publication), Some(run.id));

    agent_reply(
        &s,
        &publication,
        &format!("{PUBLICATION_BLOCKED_PREFIX}\nTarget checkout temporarily unavailable"),
    );
    db.execute("UPDATE delivery_retries SET next_ms=0", [])
        .unwrap();
    s.merger_tick().unwrap();
    let retry = s.pending(runner).unwrap().pop().unwrap();
    assert_eq!(direct_merge_source(&retry), Some(run.id));
    agent_reply(
        &s,
        &retry,
        &format!("{PUBLICATION_CONFLICT_PREFIX}\nBoth sides changed the same file"),
    );
    assert_eq!(
        s.task_payload(intent.id).unwrap().status,
        TicketState::IntegrationRetry
    );
    s.merger_tick().unwrap();
    assert!(
        s.pending(runner).unwrap().is_empty(),
        "Retries must respect durable pacing"
    );
    drop(s);
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute("UPDATE delivery_retries SET next_ms=0", [])
        .unwrap();
    let s = Store::open_test(&path).unwrap();
    s.merger_tick().unwrap();
    s.merger_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let merger = &pending[0];
    assert!(reviewed_merger(merger));
    assert!(merger
        .agent_spec
        .as_ref()
        .unwrap()
        .prompt
        .contains(&format!("refs/yoloforge/merger-targets/{}", merger.id)));
    agent_reply(
        &s,
        merger,
        &format!("{PUBLICATION_BLOCKED_PREFIX}\nTarget changed during resolution"),
    );
    assert_eq!(
        s.task_payload(intent.id).unwrap().status,
        TicketState::IntegrationRetry
    );
    db.execute("UPDATE delivery_retries SET next_ms=0", [])
        .unwrap();
    s.merger_tick().unwrap();
    let newer = s.pending(runner).unwrap().pop().unwrap();
    assert!(reviewed_merger(&newer));
    assert_ne!(merger.id, newer.id);
    assert_eq!(
        newer.agent_spec.as_ref().unwrap().prompt.lines().next(),
        merger.agent_spec.as_ref().unwrap().prompt.lines().next()
    );
    agent_reply(&s, &newer, PUBLICATION_CONFIRMED_PREFIX);
    assert_eq!(
        s.task_payload(intent.id).unwrap().status,
        TicketState::TargetMainPending
    );
    assert!(
        s.snapshot()
            .unwrap()
            .intent_problems
            .iter()
            .all(|problem| problem.ticket_id == intent.id && problem.command_id == newer.id),
        "Old snapshot alerts are resolved; personal checkouts do not create Intent blockers"
    );
    assert_eq!(
        s.snapshot()
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.kind == CommandKind::RunAgent
                && c.stream_id == run.stream_id
                && c.agent_spec.as_ref().is_some_and(|a| a.role.is_empty()))
            .count(),
        1
    );
}

#[test]
pub(super) fn saved_publication_requires_the_current_runner_grant_and_does_not_rerun_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open_test(&dir.path().join("db")).unwrap();
    let runner = RunnerId::new();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Saved result".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let intent = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Work".into(),
            description: "Verify publication".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let run = s.pending(runner).unwrap().pop().unwrap_or_else(|| {
        panic!(
            "Agent did not queue: {}",
            s.task_payload(intent.id).unwrap().routing_note
        )
    });
    agent_reply(
        &s,
        &run,
        &format!("{PUBLICATION_BLOCKED_PREFIX}\nBlocked checkout"),
    );
    // Model a completed local-checkout command without running a runner in this store test.
    let db = factoryd::database::Connection::open_test(dir.path().join("db")).unwrap();
    db.execute(
        "UPDATE projects SET repository='/local/project' WHERE id=$1",
        [project.id.to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE command_workspaces SET setup_source='/local/project' WHERE command_id=$1",
        [run.id.to_string()],
    )
    .unwrap();
    let grant = RequestId::new();
    assert!(
        !s.claim_publication_recovery(runner, run.id, grant).unwrap(),
        "Require a final archive"
    );
    final_archive(&s, &run);
    assert!(!s
        .claim_publication_recovery(RunnerId::new(), run.id, grant)
        .unwrap());
    assert!(
        !s.claim_publication_recovery(runner, run.id, grant).unwrap(),
        "A pre-review snapshot failure must not authorize publication"
    );
    // The remainder exercises legacy recovery for a command that had
    // already been allowed to publish, rather than a review-first command.
    db.execute(
        "UPDATE command_agents SET defer_publication=false WHERE command_id=$1",
        [run.id.to_string()],
    )
    .unwrap();
    assert!(!s.claim_publication_recovery(runner, run.id, grant).unwrap(),
        "A scheduled legacy intent must recover through a review, not by publishing an unapproved result");
    db.execute(
        "DELETE FROM scheduler_runs WHERE agent_id=$1",
        [run.id.to_string()],
    )
    .unwrap();
    assert!(s.claim_publication_recovery(runner, run.id, grant).unwrap());
    assert!(!s
        .claim_publication_recovery(runner, run.id, RequestId::new())
        .unwrap());
    let blocked = s.task_payload(intent.id).unwrap();
    assert!(s
        .delete_inactive_task(
            intent.id,
            DeleteInactiveTask {
                request_id: RequestId::new(),
                expected_revision: blocked.revision,
                execution_command: Some(run.id),
            }
        )
        .is_err());
    let proof = ReportRecoveredPublication {
        request_id: RequestId::new(),
        grant_id: grant,
        ownership_epoch: run.ownership_epoch,
        base_branch: "main".into(),
        snapshot_commit: "b".repeat(40),
        target_commit: "c".repeat(40),
    };
    let mut wrong = proof.clone();
    wrong.base_branch = "other".into();
    assert!(s
        .report_recovered_publication(runner, run.id, wrong)
        .is_err());
    s.report_recovered_publication(runner, run.id, proof.clone())
        .unwrap();
    s.report_recovered_publication(runner, run.id, proof)
        .unwrap();
    let ticket = s.task_payload(intent.id).unwrap();
    assert_eq!(
        ticket.status,
        TicketState::TargetMainPending,
        "Publication recovery cannot invent a Factory integration"
    );
    assert_eq!(ticket.execution_command, Some(run.id));
    assert!(!s
        .claim_publication_recovery(runner, run.id, RequestId::new())
        .unwrap());
    assert!(s.pending(runner).unwrap().is_empty());
}

#[test]
pub(super) fn inactive_delete_accepts_unstarted_and_publication_blocked_intents_but_not_active_work(
) {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open_test(&dir.path().join("db")).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Delete inactive".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let create = || {
        s.create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Work".into(),
            description: "Preserve worktree".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap()
    };
    let delete = |ticket: &Ticket| {
        s.delete_inactive_task(
            ticket.id,
            DeleteInactiveTask {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                execution_command: ticket.execution_command,
            },
        )
    };
    let unstarted = create();
    assert_eq!(delete(&unstarted).unwrap().status, TicketState::Cancelled);
    assert!(s.task_payload(unstarted.id).is_err());
    let intent = create();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let run = s.pending(runner).unwrap().pop().unwrap();
    let running = s.task_payload(intent.id).unwrap();
    assert_eq!(running.execution_command, Some(run.id));
    assert!(delete(&running).is_err());
    agent_reply(
        &s,
        &run,
        &format!("{PUBLICATION_BLOCKED_PREFIX}\nProject checkout dirty"),
    );
    let blocked = s.task_payload(intent.id).unwrap();
    assert_eq!(blocked.status, TicketState::SnapshotRetry);
    assert_eq!(blocked.routing_note, SNAPSHOT_RETRY_NOTE);
    assert_eq!(delete(&blocked).unwrap().status, TicketState::Cancelled);
    assert!(s.task_payload(intent.id).is_err());
    assert!(command_publication_blocked(
        &s.command_payload(run.id).unwrap()
    ));
}
