#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn integrated_main_memory_is_once_only_provenanced_and_project_scoped() {
    for output in [
        r#"{"memory":"The task reported a calculator implementation; test success is an agent claim."}"#,
        r#"{"memory":"Racing calculator implementation observation."}"#,
        r#"{"memory":""}"#,
        r#"{"memory":"Replace an unoffered note","supersedes":"00000000-0000-4000-8000-000000000001"}"#,
        "invalid",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let p = s
            .create_project(CreateProject {
                logo: None,
                key: None,
                request_id: RequestId::new(),
                name: "Memory".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        let ticket = s
            .create_ticket(CreateTicket {
                request_id: RequestId::new(),
                project_id: p.id,
                title: "Calculator".into(),
                description: "Build calculator".into(),
                acceptance_criteria: String::new(),
                priority: 1,
            })
            .unwrap();
        let runner = RunnerId::new();
        configure_models(&s);
        s.autostart_runner(runner).unwrap();
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let work = s.pending(runner).unwrap()[0].clone();
        complete(
            &s,
            &work,
            CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: work.session_id(),
                    message_id: agent_message_id(work.id),
                    phase: AgentPhase::Succeeded,
                    summary: format!(
                        "{PUBLICATION_PREPARED_PREFIX}\nImplemented calculator; tests pass"
                    ),
                },
            },
        );
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let review = s.pending(runner).unwrap().pop().unwrap();
        assert_eq!(review.agent_spec.as_ref().unwrap().role, "reviewer");
        agent_reply(&s, &review, r#"{"action":"approve"}"#);
        s.scheduler_tick().unwrap();
        finish_publication(&s, runner);
        confirm_test_main_receipt(&s, &path, ticket.id, p.id, work.id, runner);
        assert!(
            s.pending(runner).unwrap().is_empty(),
            "Memory must wait for final archive"
        );
        s.report_archive(
            runner,
            work.id,
            ReportArchive {
                ownership_epoch: 1,
                batch: ArchiveBatch {
                    session_id: work.session_id(),
                    revision: 1,
                    captured_unix_ms: 1,
                    final_scan_complete: true,
                    messages: vec![],
                },
            },
        )
        .unwrap();
        s.scheduler_tick().unwrap();
        for preparation in s
            .pending(runner)
            .unwrap()
            .iter()
            .filter(|c| c.kind == CommandKind::PrepareWorkspace)
        {
            prepare(&s, preparation);
        }
        s.scheduler_tick().unwrap();
        let eval = s.pending(runner).unwrap()[0].clone();
        assert_eq!(eval.agent_spec.as_ref().unwrap().role, "memorizer");
        assert!(eval.agent_spec.as_ref().unwrap().read_only);
        let prompt = &eval.agent_spec.as_ref().unwrap().prompt;
        assert!(prompt.contains("You are the YoloForge Memorizer."));
        assert!(!prompt.contains("Supervisor evaluation only"));
        complete(
            &s,
            &eval,
            CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: eval.session_id(),
                    message_id: agent_message_id(eval.id),
                    phase: AgentPhase::Succeeded,
                    summary: output.into(),
                },
            },
        );
        drop(s);
        let s = Store::open_test(&path).unwrap();
        for _ in 0..3 {
            s.scheduler_tick().unwrap();
        }
        let notes = s.knowledge(p.id).unwrap();
        if output.contains("calculator implementation") {
            assert_eq!(notes.len(), 1);
            let note = &notes[0];
            assert_eq!(note.source_command, Some(work.id));
            assert!(note.source.contains(&eval.id.to_string()));
            let branch = s
                .snapshot()
                .unwrap()
                .streams
                .iter()
                .find(|stream| stream.id == work.stream_id)
                .unwrap()
                .branch
                .clone();
            assert!(note.branch.is_none() && note.ticket_id.is_none());
            assert!(s
                .knowledge_context_for_branch(p.id, None, Some(&branch), 4096)
                .unwrap()
                .text
                .contains("calculator implementation"));
            assert!(s
                .knowledge_context_for_branch(p.id, None, Some("main"), 4096)
                .unwrap()
                .text
                .contains("calculator implementation"));
        } else {
            assert!(notes.is_empty());
        }
        let evaluated = s
            .snapshot()
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.agent_spec.as_ref().is_some_and(|s| s.role == "memorizer"))
            .count();
        assert_eq!(evaluated, 1, "Restart must not duplicate memory extraction");
        if output.contains("calculator implementation") {
            let old = notes[0].clone();
            let follow_ticket = s
                .submit_task(task_submission(SaveTask {
                    request_id: RequestId::new(),
                    id: None,
                    expected_revision: Revision(0),
                    project_id: p.id,
                    prompt: "Correct the calculator tests".into(),
                    images: vec![],
                    requested_session: None,
                }))
                .unwrap();
            route_new(&s, follow_ticket.id);
            let prep = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| c.kind == CommandKind::PrepareWorkspace)
                .unwrap();
            prepare(&s, &prep);
            s.scheduler_tick().unwrap();
            let follow = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| {
                    c.kind == CommandKind::RunAgent && !c.agent_spec.as_ref().unwrap().read_only
                })
                .unwrap();
            complete(
                &s,
                &follow,
                CommandOutput::Agent {
                    agent: AgentProgress {
                        session_id: follow.session_id(),
                        message_id: agent_message_id(follow.id),
                        phase: AgentPhase::Succeeded,
                         summary: format!("{PUBLICATION_PREPARED_PREFIX}\nEarlier tests were incomplete; now added negative-number cases"),
                    },
                },
            );
            s.report_archive(
                runner,
                follow.id,
                ReportArchive {
                    ownership_epoch: 1,
                    batch: ArchiveBatch {
                        session_id: follow.session_id(),
                        revision: 1,
                        captured_unix_ms: 2,
                        final_scan_complete: true,
                        messages: vec![],
                    },
                },
            )
            .unwrap();
            s.scheduler_tick().unwrap();
            let review = s.pending(runner).unwrap().pop().unwrap();
            assert_eq!(review.agent_spec.as_ref().unwrap().role, "reviewer");
            agent_reply(&s, &review, r#"{"action":"approve"}"#);
            s.scheduler_tick().unwrap();
            finish_publication(&s, runner);
            confirm_test_main_receipt(&s, &path, follow_ticket.id, p.id, follow.id, runner);
            s.scheduler_tick().unwrap();
            let evaluation = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "memorizer"))
                .unwrap();
            assert!(evaluation
                .agent_spec
                .as_ref()
                .unwrap()
                .prompt
                .contains(&old.id.to_string()));
            let racing = output.contains("Racing");
            if racing {
                s.retire_knowledge(
                    old.id,
                    RetireKnowledge {
                        request_id: RequestId::new(),
                        expected_revision: old.revision,
                    },
                )
                .unwrap();
            }
            complete(&s,&evaluation,CommandOutput::Agent{agent:AgentProgress{session_id:evaluation.session_id(),message_id:agent_message_id(evaluation.id),phase:AgentPhase::Succeeded,summary:serde_json::json!({"memory":"Correction: earlier tests incomplete; negative-number tests now reported; calculator implementation retained.","supersedes":old.id}).to_string()}});
            drop(s);
            let s = Store::open_test(&path).unwrap();
            s.scheduler_tick().unwrap();
            s.scheduler_tick().unwrap();
            let previous = s.knowledge_note(old.id).unwrap();
            assert!(previous.retired);
            assert_eq!(
                previous.superseded_by.is_none(),
                racing,
                "Only a current offered project observation can be replaced"
            );
        }
    }
}
