use super::*;

#[test]
pub(super) fn orchestrator_answers_supported_questions_or_escalates_to_the_user() {
    for (human, reply, expected) in [
        (
            false,
            r#"{"action":"answer","answer":{"decision":"once"},"reason":"Matches the task"}"#,
            Some("once"),
        ),
        (
            true,
            r#"{"action":"answer","answer":{"decision":"once"},"reason":"Matches the task"}"#,
            Some("reject"),
        ),
        (
            false,
            r#"{"action":"escalate","reason":"User preference is missing"}"#,
            None,
        ),
        (
            false,
            r#"{"action":"answer","answer":{"decision":"always"},"reason":"Unsupported choice"}"#,
            None,
        ),
        (false, "interview", None),
        (false, "ordinary form", None),
        (false, "approved form", Some("blue")),
        (false, "conflicting form", None),
        (false, "interview with FAQ", None),
        (false, "permission timeout", None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let p = s
            .create_project(CreateProject {
                logo: None,
                key: None,
                request_id: RequestId::new(),
                name: "Questions".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        s.create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: p.id,
            title: "Build blue UI".into(),
            description: if reply.starts_with("interview") {
                "Use blue. Grill me"
            } else {
                "Use blue"
            }
            .into(),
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
        let worker = s.pending(runner).unwrap()[0].clone();
        s.acknowledge(
            runner,
            worker.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1,
            },
        )
        .unwrap();
        let form = reply.starts_with("interview") || reply.ends_with(" form");
        let schema = serde_json::json!({"title":"Which color?","fields":[{
            "key":"color","type":"string","required":true,
            "options":[{"value":"blue"},{"value":"green"}]
        }]});
        if matches!(
            reply,
            "approved form" | "conflicting form" | "interview with FAQ"
        ) {
            for answer in ["blue", "green"]
                .into_iter()
                .take(if reply == "conflicting form" { 2 } else { 1 })
            {
                s.create_knowledge(CreateKnowledge {
                    request_id: RequestId::new(),
                    project_id: p.id,
                    ticket_id: None,
                    branch: Some("main".into()),
                    title: "Approved question".into(),
                    source: "orchestrator-approved-faq".into(),
                    content: serde_json::json!({ "form": schema, "answer": { "color": answer } })
                        .to_string(),
                    source_command: None,
                    priority: 1,
                    supersedes: None,
                })
                .unwrap();
            }
        }
        let mut form_payload = schema;
        form_payload["id"] = "request_test".into();
        form_payload["sessionID"] = worker.session_id().into();
        let external = ExternalQuestion {
            external_id: "request_test".into(),
            kind: if form {
                QuestionKind::Form
            } else {
                QuestionKind::Permission
            },
            payload: if form {
                form_payload
            } else {
                serde_json::json!({"id":"request_test","sessionID":worker.session_id(),"action":"read","resources":["resource"]})
            },
        };
        let question = s
            .sync_questions(
                runner,
                worker.id,
                QuestionSnapshot {
                    family: false,
                    ownership_epoch: 1,
                    questions: vec![external.clone()],
                },
            )
            .unwrap()[0]
            .clone();
        if reply == "permission timeout" {
            let db = factoryd::database::Connection::open_test(&path).unwrap();
            db.execute("UPDATE events SET created_unix_ms=0 WHERE kind='question.created' AND aggregate_id=$1",
                [question.id.to_string()]).unwrap();
            for _ in 0..3 {
                s.scheduler_tick().unwrap();
            }
            let timed_out = &s.snapshot().unwrap().questions[0];
            assert_eq!(timed_out.state, QuestionState::Pending);
            assert!(timed_out.orchestration_note.starts_with("human:"));
            continue;
        }
        s.scheduler_tick().unwrap();
        if matches!(reply, "ordinary form" | "conflicting form") {
            let prep = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| c.kind == CommandKind::PrepareWorkspace)
                .unwrap();
            prepare(&s, &prep);
            s.scheduler_tick().unwrap();
            let evaluation = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| {
                    c.agent_spec
                        .as_ref()
                        .is_some_and(|a| a.role == "orchestrator-question")
                })
                .unwrap();
            let reply = if reply == "ordinary form" {
                r#"{"action":"answer","answer":{"color":"blue"},"reason":"The intent says use blue"}"#
            } else {
                r#"{"action":"escalate","reason":"Project answers conflict; choose blue or green"}"#
            };
            agent_reply(&s, &evaluation, reply);
            s.scheduler_tick().unwrap();
            let evaluated = s.snapshot().unwrap().questions.pop().unwrap();
            if reply.contains("\"action\":\"answer\"") {
                assert_eq!(evaluated.state, QuestionState::AnswerQueued);
                assert_eq!(evaluated.answer, Some(serde_json::json!({"color":"blue"})));
            } else {
                assert_eq!(evaluated.state, QuestionState::Pending);
                assert!(evaluated.orchestration_note.starts_with("human:"));
            }
            continue;
        }
        if form {
            drop(s);
            let s = Store::open_test(&path).unwrap();
            for _ in 0..3 {
                s.scheduler_tick().unwrap();
            }
            let snapshot = s.snapshot().unwrap();
            if let Some(answer) = expected {
                let answered = &snapshot.questions[0];
                assert_eq!(answered.state, QuestionState::AnswerQueued);
                assert_eq!(answered.answer, Some(serde_json::json!({"color":answer})));
                assert!(answered.orchestration_note.contains("approved project FAQ"));
                assert!(answered.answer_request.is_some());
                assert_eq!(snapshot.commands.len(), 2);
                continue;
            }
            assert_eq!(snapshot.questions[0].state, QuestionState::Pending);
            assert!(snapshot.questions[0].answer.is_none());
            assert_eq!(snapshot.questions[0], question);
            assert!(!snapshot.commands.iter().any(|c| c
                .agent_spec
                .as_ref()
                .is_some_and(|a| a.role == "orchestrator-question")));
            let queued = s
                .answer_question(
                    question.id,
                    AnswerQuestion {
                        request_id: RequestId::new(),
                        legacy_revision: None,
                        answer: serde_json::json!({"color":"red"}),
                    },
                )
                .unwrap();
            let answered = s
                .answer_delivery(
                    runner,
                    question.id,
                    AnswerDelivery {
                        request_id: RequestId::new(),
                        ownership_epoch: 1,
                        answer_request: queued.answer_request.unwrap(),
                        state: QuestionState::Answered,
                    },
                )
                .unwrap();
            let mut repeated_external = external;
            repeated_external.payload["title"] =
                serde_json::json!("Changed text under the same ID");
            let repeated = s
                .sync_questions(
                    runner,
                    worker.id,
                    QuestionSnapshot {
                        family: false,
                        ownership_epoch: 1,
                        questions: vec![repeated_external],
                    },
                )
                .unwrap();
            assert_eq!(repeated, vec![answered]);
            continue;
        }
        let prep = s
            .pending(runner)
            .unwrap()
            .into_iter()
            .find(|c| c.kind == CommandKind::PrepareWorkspace)
            .unwrap();
        prepare(&s, &prep);
        s.scheduler_tick().unwrap();
        let eval = s
            .pending(runner)
            .unwrap()
            .into_iter()
            .find(|c| {
                c.agent_spec
                    .as_ref()
                    .is_some_and(|a| a.role == "orchestrator-question")
            })
            .unwrap();
        assert!(eval.agent_spec.as_ref().unwrap().read_only);
        if human {
            s.answer_question(
                question.id,
                AnswerQuestion {
                    request_id: RequestId::new(),
                    legacy_revision: None,
                    answer: serde_json::json!({"decision":"reject"}),
                },
            )
            .unwrap();
        }
        complete(
            &s,
            &eval,
            CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: eval.session_id(),
                    message_id: agent_message_id(eval.id),
                    phase: AgentPhase::Succeeded,
                    summary: reply.into(),
                },
            },
        );
        drop(s);
        let s = Store::open_test(&path).unwrap();
        s.scheduler_tick().unwrap();
        let q = s.snapshot().unwrap().questions[0].clone();
        assert_eq!(
            q.answer.as_ref().and_then(|v| v["decision"].as_str()),
            expected
        );
        assert_eq!(
            q.state,
            if expected.is_some() {
                QuestionState::AnswerQueued
            } else {
                QuestionState::Pending
            }
        );
        assert!(!q.orchestration_note.is_empty());
        let receipt = q.answer_request;
        for _ in 0..3 {
            s.scheduler_tick().unwrap();
        }
        let snap = s.snapshot().unwrap();
        assert_eq!(snap.questions[0].answer_request, receipt);
        assert_eq!(snap.commands.len(), 4);
    }
}
