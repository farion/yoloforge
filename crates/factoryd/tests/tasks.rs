use factory_core::*;
use factory_protocol::*;
use factoryd::store::Store;

// Delivery is mocked like Runner command/archive outcomes in this file.
// Seed the exact relational receipt, not a forged public Ticket.status update.
// The main-delivery suite separately tests leases and rejected/stale receipts.
fn confirm_test_main_receipt(s:&Store,path:&std::path::Path,ticket:TicketId,
    project:ProjectId,source:CommandId,runner:RunnerId) {
    let db=factoryd::database::Connection::open_test(path).unwrap();
    // Memorizer reads a verified Git diff, not a publication marker.
    let repo=std::path::PathBuf::from(format!("{}.project-sync",path.display())).join(project.to_string());
    std::fs::create_dir_all(&repo).unwrap();
    let git=|args:&[&str]|{
        let out=std::process::Command::new("git").current_dir(&repo)
            .args(["-c","user.name=Test","-c","user.email=test@example.invalid"])
            .args(args).output().unwrap();
        assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    if !repo.join(".git").exists() {
        git(&["init","-b","main"]);
        git(&["commit","--allow-empty","-m","Initial main"]);
    }
    let base=git(&["rev-parse","HEAD"]);
    let filename=format!("change-{source}");
    std::fs::write(repo.join(&filename),format!("Implemented {source}\n")).unwrap();
    git(&["add","--",&filename]);
    git(&["commit","-m","Integrate test implementation"]);
    let oid=git(&["rev-parse","HEAD"]);
    db.execute("INSERT INTO runner_identities(id,name) VALUES($1,'test-target')
        ON CONFLICT(id) DO NOTHING",[runner.to_string()]).unwrap();
    db.execute("INSERT INTO project_main_targets(project_id,runner_id,path,branch,revision)
        VALUES($1,$2,'/test/target-main','main',1)
        ON CONFLICT(project_id) DO NOTHING",
        factoryd::database::params![project.to_string(),runner.to_string()]).unwrap();
    db.execute("UPDATE project_sync SET head=$1 WHERE project_id=$2",
        factoryd::database::params![oid,project.to_string()]).unwrap();
    let sequence:u64=db.query_row("INSERT INTO project_integrations(project_id,source,command_id,
        oid,status,result_oid,main_target_revision,base_oid) VALUES($1,'intent',$2,$3,'integrated',$3,1,$4)
        ON CONFLICT(command_id) WHERE command_id IS NOT NULL
        DO UPDATE SET status='integrated',result_oid=excluded.result_oid,base_oid=excluded.base_oid
        RETURNING sequence",factoryd::database::params![project.to_string(),source.to_string(),oid,base],
        |r|r.get(0)).unwrap();
    db.execute("INSERT INTO integration_main_deliveries(request_id,integration_sequence,project_id,
        runner_id,target_revision,path,branch,required_oid,state,main_oid,factory_oid,observed_ms,lease_token)
        VALUES($1,$2,$3,$4,1,'/test/target-main','main',$5,'confirmed',$5,$5,$6,$7)",
        factoryd::database::params![RequestId::new().to_string(),sequence,project.to_string(),
            runner.to_string(),oid,std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64,
            RequestId::new().to_string()]).unwrap();
    db.execute("UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1",[ticket.to_string()]).unwrap();
    drop(db);
    s.merger_tick().unwrap();
    assert_eq!(s.task_payload(ticket).unwrap().status,TicketState::TargetMainConfirmed);
}

fn handoff_fixture() -> (tempfile::TempDir, Store, Ticket, RunnerCommand) {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open_test(&dir.path().join("db")).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Tool handoff".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let ticket = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Implement, then hand over".into(),
        description: "Preserve roles".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let command = s.pending(runner).unwrap().pop().unwrap();
    assert!(agent_can_handoff(&command));
    (dir, s, ticket, command)
}

fn handoff_start(s: &Store, command: &RunnerCommand) {
    s.acknowledge(command.runner_id, command.id, AckCommand {
        request_id: RequestId::new(), ownership_epoch: command.ownership_epoch,
    }).unwrap();
    s.observe_agent(command.runner_id, command.id, ObserveAgent {
        ownership_epoch: command.ownership_epoch, progress: AgentProgress {
            session_id: command.session_id(), message_id: agent_message_id(command.id),
            phase: AgentPhase::Running, summary: "Working".into(),
        },
    }).unwrap();
}

fn handoff_question(command: &RunnerCommand, id: &str) -> QuestionSnapshot {
    let tool = format!("call_{id}");
    QuestionSnapshot { ownership_epoch: command.ownership_epoch, questions: vec![ExternalQuestion {
        kind: QuestionKind::Permission, external_id: id.into(), payload: serde_json::json!({
            "id":id,"sessionID":command.session_id(),"action":FACTORY_HANDOFF_ACTION,
            "source":{"type":"tool","id":tool,"messageID":agent_message_id(command.id)},
            "resources":[tool],"metadata":{"factory_handoff":{}}
        }),
    }] }
}

fn handoff_ack(s: &Store, command: &RunnerCommand, question: &Question) {
    assert_eq!(question.answer.as_ref().unwrap()["decision"], "once");
    s.answer_delivery(command.runner_id, question.id, AnswerDelivery {
        request_id: RequestId::new(), ownership_epoch: command.ownership_epoch,
        answer_request: question.answer_request.unwrap(), state: QuestionState::Answered,
    }).unwrap();
}

// Exercise explicit review actions at their supported decision point. Automatic
// queued reviews intentionally do not offer Validate/Merge in the state contract.
fn blocked_review_fixture(path:&std::path::Path,ticket:TicketId) {
    let db=factoryd::database::Connection::open_test(path).unwrap();
    assert_eq!(db.execute("UPDATE tickets SET status='validation_blocked'
        WHERE id=$1 AND status='validation_queued'",[ticket.to_string()]).unwrap(),1);
}

#[test]
fn recovery_only_turn_returns_to_review_but_an_interview_stays_manual() {
    for prompt in ["continue","interviewe mich weiter"] {
        let (dir,s,ticket,first)=handoff_fixture();
        handoff_start(&s,&first);
        s.set_session_manual(first.id,SetSessionManual {
            request_id:RequestId::new(),manual:true,
        }).unwrap();
        agent_reply(&s,&first,&format!("{PUBLICATION_PREPARED_PREFIX}\nInitial work"));
        final_archive(&s,&first);
        let next=s.prompt_manual_session(first.id,PromptSession {
            request_id:RequestId::new(),prompt:prompt.into(),images:vec![],files:vec![],
        }).unwrap_or_else(|error|panic!("Prompt rejected: {error:?}; canonical state: {:?}",s.task_payload(ticket.id).unwrap().status));
        handoff_start(&s,&next);
        agent_reply(&s,&next,&format!("{PUBLICATION_PREPARED_PREFIX}\nWork retained"));
        s.scheduler_tick().unwrap();
        assert!(s.snapshot().unwrap().manual_sessions.contains(&first.id),"Final archive required");
        final_archive(&s,&next);
        drop(s);
        let s=Store::open_test(&dir.path().join("db")).unwrap();
        s.scheduler_tick().unwrap();
        let automatic=prompt=="continue";
        assert_eq!(s.snapshot().unwrap().manual_sessions.contains(&first.id),!automatic);
        assert_eq!(s.task_payload(ticket.id).unwrap().status,
            if automatic {TicketState::ValidationQueued} else {TicketState::ManualHeld});
        s.scheduler_tick().unwrap();
        assert_eq!(s.snapshot().unwrap().manual_sessions.contains(&first.id),!automatic);
    }
}

#[test]
fn between_prompt_does_not_deadlock_the_handoff_or_create_a_human_question() {
    let (_dir,s,ticket,command)=handoff_fixture();
    handoff_start(&s,&command);
    let continuation=s.prompt_manual_session(command.id,PromptSession {
        request_id:RequestId::new(),prompt:"Please also update the tabs".into(),images:vec![],files:vec![],
    }).unwrap();
    assert!(s.snapshot().unwrap().deferred_manual_turns.iter().any(|c|c.id==continuation.id));
    let q=s.sync_questions(command.runner_id,command.id,handoff_question(&command,"handoff_between")).unwrap().pop().unwrap();
    assert_eq!(q.answer.as_ref().unwrap()["decision"],"once","A between-prompt must not cause a rejection loop");
    assert_ne!(s.task_payload(ticket.id).unwrap().status,TicketState::ImplementationNeedsReply);
    handoff_ack(&s,&command,&q);
    agent_reply(&s,&command,&format!("{PUBLICATION_PREPARED_PREFIX}\nInitial work"));
    final_archive(&s,&command);
    s.scheduler_tick().unwrap();
    assert_eq!(s.task_payload(ticket.id).unwrap().execution_command,Some(continuation.id));
    assert!(s.pending(command.runner_id).unwrap().iter().all(|c|
        c.agent_spec.as_ref().is_none_or(|a|a.role!="reviewer")));
    handoff_start(&s,&continuation);
    let q=s.sync_questions(command.runner_id,continuation.id,handoff_question(&continuation,"handoff_after_between"))
        .unwrap().pop().unwrap();
    handoff_ack(&s,&continuation,&q);
    agent_reply(&s,&continuation,&format!("{PUBLICATION_PREPARED_PREFIX}\nTabs updated"));
    final_archive(&s,&continuation);
    s.scheduler_tick().unwrap();
    assert_eq!(s.task_payload(ticket.id).unwrap().status,TicketState::ValidationQueued);
}

#[test]
fn agent_handoff_is_durable_scoped_idempotent_and_waits_for_the_archived_snapshot() {
    for manual in [false, true] {
        let (dir, s, ticket, first) = handoff_fixture();
        let command = if manual {
            s.set_session_manual(first.id, SetSessionManual { request_id: RequestId::new(), manual:true }).unwrap();
            agent_reply(&s, &first, &format!("{PUBLICATION_PREPARED_PREFIX}\nInitial work"));
            final_archive(&s, &first);
            s.prompt_manual_session(first.id, PromptSession { request_id: RequestId::new(),
                prompt:"Commit, then hand over to the Factory".into(), images:vec![], files:vec![] }).unwrap()
        } else { first.clone() };
        assert!(agent_can_handoff(&command));
        handoff_start(&s, &command);
        let input = handoff_question(&command, "handoff_one");
        let question = s.sync_questions(command.runner_id, command.id, input.clone()).unwrap().pop().unwrap();
        let replay = s.sync_questions(command.runner_id, command.id, input.clone()).unwrap().pop().unwrap();
        assert_eq!(replay.id, question.id);
        assert_eq!(s.events(0,500).unwrap().events.iter().filter(|e| e.kind=="session.handoff_requested").count(), 1);
        assert!(s.sync_questions(RunnerId::new(), command.id, input.clone()).is_err());
        let mut stale = input.clone(); stale.ownership_epoch += 1;
        assert!(s.sync_questions(command.runner_id, command.id, stale).is_err());
        s.scheduler_tick().unwrap();
        assert_eq!(s.task_payload(ticket.id).unwrap().status, TicketState::HandoffPending);
        handoff_ack(&s, &command, &question);
        drop(s);
        let s = Store::open_test(&dir.path().join("db")).unwrap();
        assert_eq!(s.snapshot().unwrap().manual_sessions, [first.id]);
        agent_reply(&s, &command, &format!("{PUBLICATION_PREPARED_PREFIX}\nCommitted and tested"));
        s.scheduler_tick().unwrap();
        assert_eq!(s.task_payload(ticket.id).unwrap().status, TicketState::HandoffPending, "Archive must finish first");
        final_archive(&s, &command);
        s.scheduler_tick().unwrap();
        assert!(s.snapshot().unwrap().manual_sessions.is_empty());
        assert_eq!(s.task_payload(ticket.id).unwrap().status, TicketState::ValidationQueued);
        for prep in s.pending(command.runner_id).unwrap().iter().filter(|c| c.kind==CommandKind::PrepareWorkspace) { prepare(&s, prep); }
        s.scheduler_tick().unwrap();
        let pending = s.pending(command.runner_id).unwrap();
        let reviews: Vec<_> = pending.iter().filter(|c| c.agent_spec.as_ref()
            .is_some_and(|spec| spec.role=="reviewer" && spec.review_source==Some(command.id))).collect();
        assert_eq!(reviews.len(), 1);
        assert!(pending.iter().all(|c| c.agent_spec.as_ref().is_none_or(|spec| spec.role!=MERGER_ROLE)));
        assert!(s.sync_questions(command.runner_id, command.id, input).is_err(), "Completed calls cannot replay a handoff");
    }
}

#[test]
fn newer_input_supersedes_a_handoff_and_missing_snapshot_or_receipt_is_actionable() {
    for outcome in ["new_input","missing_snapshot","missing_receipt","failed_turn"] {
        let (_dir, s, ticket, command) = handoff_fixture();
        handoff_start(&s, &command);
        let question = s.sync_questions(command.runner_id, command.id, handoff_question(&command,"handoff_one")).unwrap().pop().unwrap();
        if outcome != "missing_receipt" { handoff_ack(&s, &command, &question); }
        if outcome == "new_input" {
            s.queue_session_prompt(command.id, PromptSession { request_id:RequestId::new(),
                prompt:"Wait, first change the implementation".into(), images:vec![], files:vec![] }, &[command.runner_id]).unwrap();
            let queued = s.poll_session_prompt_queue(command.runner_id, command.id, SessionPromptQueuePoll {
                ownership_epoch:command.ownership_epoch, after:0, seal:false,
            }).unwrap().unwrap();
            s.poll_session_prompt_queue(command.runner_id, command.id, SessionPromptQueuePoll {
                ownership_epoch:command.ownership_epoch, after:queued.sequence, seal:true,
            }).unwrap();
        }
        if outcome == "failed_turn" {
            complete(&s, &command, CommandOutput::Agent { agent: AgentProgress {
                session_id:command.session_id(), message_id:agent_message_id(command.id),
                phase:AgentPhase::Failed, summary:"Tests failed".into(),
            }});
        } else {
            let report = if outcome=="missing_snapshot" { "No review snapshot" }
                else { PUBLICATION_PREPARED_PREFIX };
            agent_reply(&s, &command, report);
        }
        final_archive(&s, &command);
        s.scheduler_tick().unwrap();
        let current = s.task_payload(ticket.id).unwrap();
        if outcome=="new_input" {
            assert_eq!(current.status, TicketState::ManualHeld);
            assert!(!current.routing_note.contains("Übergabe angefordert"));
        } else {
            assert_eq!(current.status, TicketState::HandoffBlocked);
            assert!(current.routing_note.contains(if outcome=="failed_turn" { "Jetzt implementieren" }
                else { "Session fortsetzen" }), "{}",current.routing_note);
            assert!(s.desktop_snapshot().unwrap().intent_problems.iter().any(|p| p.ticket_id==ticket.id));
        }
        assert!(!s.snapshot().unwrap().manual_sessions.is_empty());
        assert!(s.pending(command.runner_id).unwrap().iter().all(|c| c.agent_spec.as_ref().is_none_or(|spec|spec.role!="reviewer")));
        if outcome=="failed_turn" {
            let retry = s.run_intent_action(ticket.id, RunIntentAction { request_id:RequestId::new(),
                expected_revision:current.revision, action:IntentAction::Implement }, None).unwrap();
            assert_eq!(retry.status, TicketState::ImplementationQueued, "The suggested recovery action must actually work");
        }
    }
}

#[test]
fn agent_handoff_rejects_foreign_targets_and_cannot_be_overridden_as_a_permission_grant() {
    let (_dir, s, _ticket, command) = handoff_fixture();
    handoff_start(&s, &command);
    let mut input = handoff_question(&command, "forged_handoff");
    input.questions[0].payload["metadata"]["factory_handoff"] = serde_json::json!({"intent_id":TicketId::new()});
    let q = s.sync_questions(command.runner_id, command.id, input).unwrap().pop().unwrap();
    assert_eq!(q.answer.as_ref().unwrap()["decision"], "reject");
    assert!(s.snapshot().unwrap().manual_sessions.is_empty());
    s.answer_delivery(command.runner_id, q.id, AnswerDelivery { request_id:RequestId::new(),
        ownership_epoch:command.ownership_epoch, answer_request:q.answer_request.unwrap(), state:QuestionState::Rejected }).unwrap();
    assert!(s.answer_question(q.id, AnswerQuestion { request_id:RequestId::new(), legacy_revision:None,
        answer:serde_json::json!({"decision":"always"}) }).is_err());
}

#[test]
fn agent_handoff_is_not_available_to_other_roles_read_only_or_legacy_commands() {
    for mode in ["legacy","reviewer","merger","direct","discussion","read_only"] {
        let (dir, s, _ticket, mut command) = handoff_fixture();
        let spec = command.agent_spec.as_mut().unwrap();
        match mode {
            "legacy" => { spec.factory_handoff=false; }
            "discussion" => { spec.discussion=true; }
            "read_only" => { spec.read_only=true; }
            role => { spec.role=role.into(); }
        }
        if mode=="legacy" {
            let wire = serde_json::to_value(&command).unwrap();
            assert!(wire["agent_spec"].get("factory_handoff").is_none());
            command = serde_json::from_value(wire).unwrap();
            assert!(!command.agent_spec.as_ref().unwrap().factory_handoff);
        }
        let db = factoryd::database::Connection::open_test(&dir.path().join("db")).unwrap();
        let spec = command.agent_spec.as_ref().unwrap();
        db.execute("UPDATE command_agents SET factory_handoff=$1,discussion=$2,read_only=$3,role=$4 WHERE command_id=$5",
            factoryd::database::params![spec.factory_handoff,spec.discussion,spec.read_only,spec.role,command.id.to_string()]).unwrap();
        handoff_start(&s,&command);
        let q = s.sync_questions(command.runner_id,command.id,handoff_question(&command,"wrong_role")).unwrap().pop().unwrap();
        assert_eq!(q.answer.as_ref().unwrap()["decision"],"reject","{mode}");
        assert!(s.snapshot().unwrap().manual_sessions.is_empty(),"{mode}");
    }
}

async fn post_prompt(store: &Store, path: &str, body: &impl serde::Serialize) -> Ticket {
    const TOKEN: &str = "test-only-credential-0123456789abcdef";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = factoryd::router(TOKEN, store.clone());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = factory_protocol::client::FactoryClient::new(&url, TOKEN).unwrap();
    let result = client
        .management_request("POST", path, &serde_json::to_value(body).unwrap())
        .await;
    server.abort();
    serde_json::from_value(result.unwrap()).unwrap()
}

fn configure_models(s: &Store) {
    for p in s.snapshot().unwrap().projects {
        if p.profile.provider_id.is_empty() {
            s.update_profile(
                p.id,
                UpdateProfile {
                    request_id: RequestId::new(),
                    expected_revision: p.revision,
                    profile: ExecutionProfile {
                        provider_id: "openai".into(),
                        model_id: "test-configured".into(),
                        ..p.profile
                    },
                },
            )
            .unwrap();
        }
    }
}

#[tokio::test]
async fn explicit_intent_actions_requeue_prioritize_and_review_the_selected_work() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Explicit actions".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let submit = |prompt: &str| SubmitTask {
        runner_selection: None,
        include_project_knowledge: Some(false),
        grill_me: None,
        task: SaveTask { request_id: RequestId::new(), id: None, expected_revision: Revision(0),
            project_id: project.id, requested_session: None, prompt: prompt.into(), images: vec![] },
        edit_token: None, draft: false, files: vec![],
    };
    let normal = post_prompt(&s, "/v1/tasks/submit", &submit("Ordinary queued intent")).await;
    let ticket = post_prompt(&s, "/v1/tasks/submit", &submit("Implement this immediately")).await;
    let requeue = RunIntentAction { request_id: RequestId::new(), expected_revision: ticket.revision, action: IntentAction::Requeue };
    let reopened = post_prompt(&s, &format!("/v1/tasks/{}/action", ticket.id), &requeue).await;
    assert_eq!(reopened.status, TicketState::Backlog);
    assert_eq!(reopened.execution_command, None);
    assert_eq!(s.run_intent_action(ticket.id, requeue, None).unwrap().revision, reopened.revision);
    assert!(s.run_intent_action(ticket.id, RunIntentAction { request_id: RequestId::new(),
        expected_revision: reopened.revision, action: IntentAction::Merge }, None).is_err());
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.run_intent_action(ticket.id, RunIntentAction { request_id: RequestId::new(),
        expected_revision: reopened.revision, action: IntentAction::Implement }, None).unwrap();
    let naming = title_request(&s, runner);
    assert_waiting_for_title(&s, ticket.id);
    decide(&s, &naming, r#"{"intent_title":"Implement prioritized task"}"#);
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    let assign = s.task_payload(ticket.id).unwrap();
    let preparation = pending.iter().find(|c| Some(c.id) == assign.execution_command).unwrap();
    assert_eq!(preparation.kind, CommandKind::PrepareWorkspace);
    assert!(s.run_intent_action(ticket.id, RunIntentAction { request_id: RequestId::new(),
        expected_revision: assign.revision, action: IntentAction::Requeue }, None).is_err());
    prepare(&s, preparation);
    s.scheduler_tick().unwrap();
    let current = s.task_payload(ticket.id).unwrap();
    let implementer = s.pending(runner).unwrap().into_iter().find(|c| Some(c.id) == current.execution_command).unwrap();
    assert!(is_implementer(&implementer));
    assert!(implementer.agent_spec.as_ref().unwrap().prompt.contains(ticket.prompt.as_deref().unwrap()));
    assert_ne!(s.task_payload(normal.id).unwrap().execution_command, Some(implementer.id));
    agent_reply(&s, &implementer, &format!("{PUBLICATION_PREPARED_PREFIX}\nImplementation report"));
    let current = s.task_payload(ticket.id).unwrap();
    assert!(s.run_intent_action(ticket.id,RunIntentAction {
        request_id:RequestId::new(),expected_revision:current.revision,action:IntentAction::Validate,
    },None).is_err(),"Do not duplicate an automatically queued review");
    blocked_review_fixture(&path,ticket.id);
    let validating = s.run_intent_action(ticket.id, RunIntentAction { request_id: RequestId::new(),
        expected_revision: current.revision, action: IntentAction::Validate }, None).unwrap();
    assert_eq!((validating.status, validating.execution_command), (TicketState::ValidationManualQueued, Some(implementer.id)));
    s.scheduler_tick().unwrap();
    for c in s.pending(runner).unwrap().iter().filter(|c| c.kind == CommandKind::PrepareWorkspace) { prepare(&s, c); }
    s.scheduler_tick().unwrap();
    // The ordinary queued intent also owns a title-only turn on the shared
    // controller. Simulate its Runner response before expecting a Reviewer;
    // review must never overlap an outstanding controller command.
    let naming=s.pending(runner).unwrap().into_iter().filter(|c|c.agent_spec.as_ref()
        .is_some_and(|spec|spec.role=="orchestrator" && spec.prompt.contains("title-only request")))
        .collect::<Vec<_>>();
    assert_eq!(naming.len(),1);
    for command in naming {
        decide(&s,&command,r#"{"intent_title":"Ordinary queued intent"}"#);
    }
    s.scheduler_tick().unwrap();
    let review = s.pending(runner).unwrap().into_iter().find(|c| c.agent_spec.as_ref()
        .is_some_and(|spec| spec.review_of == Some(ticket.id))).unwrap();
    assert_eq!(review.agent_spec.as_ref().unwrap().review_source, Some(implementer.id));
    assert!(s.run_intent_action(ticket.id, RunIntentAction { request_id: RequestId::new(),
        expected_revision: validating.revision, action: IntentAction::Merge }, None).is_err());

    assert_ne!(review.stream_id, implementer.stream_id);
    agent_reply(&s, &review, r#"{"action":"approve"}"#);
    assert!(s.task_history(ticket.id, None).unwrap().entries.iter().any(|entry|
        entry.command_id == Some(review.id) && entry.message == "Reviewer-Lauf abgeschlossen"));
    let assert_review = |commands: &[RunnerCommand]| {
        let [found]: [&RunnerCommand; 1] = commands.iter().filter(|c| c.id == review.id)
            .collect::<Vec<_>>().try_into().unwrap();
        assert_eq!(found.state, CommandState::Succeeded);
        let spec = found.agent_spec.as_ref().unwrap();
        assert_eq!(spec.role, "reviewer");
        assert_eq!(spec.review_of, Some(ticket.id));
        assert_eq!(spec.review_source, Some(implementer.id));
        assert!(spec.prompt.is_empty(), "Reviewer prompt is execution detail");
    };
    let context = s.intent_context(ticket.id, None).unwrap();
    assert_review(&context.commands);
    assert!(context.streams.iter().any(|stream| stream.id == review.stream_id));
    let view = |id| s.desktop_view_with_online(&desktop_reads::ViewQuery {
        view: "intent".into(), project: Some(project.id), intent: Some(id), ..Default::default()
    }, &[]).unwrap();
    assert_review(&view(ticket.id).snapshot.commands);
    assert!(!view(normal.id).snapshot.commands.iter().any(|c| c.id == review.id));
    assert!(!s.intent_context(normal.id, None).unwrap().commands.iter().any(|c| c.id == review.id));
}

#[test]
fn explicit_merge_uses_only_the_confirmed_snapshot_and_does_not_require_a_reviewer() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Manual approval".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let ticket = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Change".into(),
        description: "Change".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let implementer = s.pending(runner).unwrap().pop().unwrap();
    let stale = s.task_payload(ticket.id).unwrap().revision;
    agent_reply(&s, &implementer, &format!("{PUBLICATION_PREPARED_PREFIX}\nImplementation report"));
    blocked_review_fixture(&path,ticket.id);
    let current = s.task_payload(ticket.id).unwrap();
    let device = DeviceId::new();
    let merge = |revision| RunIntentAction { request_id: RequestId::new(), expected_revision: revision, action: IntentAction::Merge };
    assert!(s.run_intent_action(ticket.id, merge(stale), Some(device)).is_err());
    let request = merge(current.revision);
    let queued = s.run_intent_action(ticket.id, request.clone(), Some(device)).unwrap();
    assert_eq!(s.run_intent_action(ticket.id, request.clone(), Some(device)).unwrap().execution_command, queued.execution_command);
    let [merger]: [RunnerCommand; 1] = s.pending(runner).unwrap().try_into().unwrap();
    assert_eq!(merger.id, queued.execution_command.unwrap());
    assert_eq!(direct_merge_source(&merger), Some(implementer.id));
    assert_eq!(merger.workspace_spec, implementer.workspace_spec);
    let evidence = s.events(0, 500).unwrap().events.into_iter().find(|e| e.kind == "publication.manually_approved").unwrap().payload;
    assert_eq!(evidence["device_id"], serde_json::json!(device));
    assert_eq!(evidence["request_id"], serde_json::json!(request.request_id));
    assert_eq!(evidence["source_command_id"], serde_json::json!(implementer.id));
    assert_eq!(evidence["command_id"], serde_json::json!(merger.id));
    assert!(s.task_history(ticket.id, None).unwrap().entries.iter().any(|entry|
        entry.message.contains("ohne Reviewer-Freigabe manuell freigegeben")));
    agent_reply(&s, &merger, &format!("{PUBLICATION_BLOCKED_PREFIX}\nTemporary publication failure"));
    s.merger_tick().unwrap();
    let [retry]: [RunnerCommand; 1] = s.pending(runner).unwrap().try_into().unwrap();
    assert_eq!(direct_merge_source(&retry), Some(implementer.id));
    assert_ne!(retry.id, merger.id);
    agent_reply(&s, &retry, PUBLICATION_CONFIRMED_PREFIX);
    let finished = s.task_payload(ticket.id).unwrap();
    assert_eq!(finished.status, TicketState::TargetMainPending,
        "An agent's publication marker is not a registered target-main receipt");
    assert!(s.run_intent_action(ticket.id, merge(finished.revision), Some(device)).is_err());
}

#[tokio::test]
async fn long_http_prompt_reaches_its_own_worker_without_truncation_or_routing() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Long prompt".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let prompt = format!("Implement changes\n{}Do not push.", "Details: ä, ö, ü.\n".repeat(3_000));
    let ticket = post_prompt(&store, "/v1/tasks/submit-with-model", &models::SubmitTaskWithModel {
        submission: SubmitTask {
            runner_selection: None,
            include_project_knowledge: Some(false),
            grill_me: None,
            task: SaveTask {
                request_id: RequestId::new(), id: None, expected_revision: Revision(0),
                project_id: project.id, requested_session: None, prompt: prompt.clone(), images: vec![],
            },
            edit_token: None,
            draft: false,
            files: vec![],
        },
        implementer: None,
        local_mcps: None,
    }).await;
    assert_eq!(ticket.prompt.as_deref(), Some(prompt.as_str()));
    store.autostart_runner(runner).unwrap();
    route_new(&store, ticket.id);
    prepare(&store, &store.pending(runner).unwrap()[0]);
    store.scheduler_tick().unwrap();
    let worker = store.pending(runner).unwrap().pop().unwrap();
    assert!(is_implementer(&worker));
    assert_eq!(store.task_payload(ticket.id).unwrap().execution_command,Some(worker.id));
    let spec = worker.agent_spec.unwrap();
    assert!(!spec.read_only);
    assert!(spec.prompt.starts_with(&prompt));
}

#[test]
fn intent_stays_in_orchestrator_until_streamed_title_is_valid() {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("title");
    let store = Store::open_test(&path).unwrap();
    let project = store.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Title streaming".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let ticket = store.save_task(SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, requested_session: None, prompt: "Bitte die Suche schneller machen".into(), images: vec![],
    }).unwrap();
    store.autostart_runner(runner).unwrap();
    let routing = title_request(&store, runner);
    store.acknowledge(runner, routing.id, AckCommand {
        request_id: RequestId::new(), ownership_epoch: routing.ownership_epoch,
    }).unwrap();

    let report = |revision, kind, text, final_scan_complete| {
        store.report_archive(runner, routing.id, ReportArchive {
            ownership_epoch: routing.ownership_epoch,
            batch: ArchiveBatch {
                session_id: routing.session_id(), revision, captured_unix_ms: revision, final_scan_complete,
                messages: vec![serde_json::json!({"id":"msg_stream","type":kind,"content":[{"type":"text","text":text}]})],
            },
        }).unwrap();
    };
    report(1, "user", r#"{"intent_title":"Nicht übernehmen","#, false);
    report(2, "assistant", r#"{"intent_title":"Suche bes"#, false);
    store.scheduler_tick().unwrap();
    assert_waiting_for_title(&store, ticket.id);

    report(3, "assistant", "```json\n{\"intent_title\":\"  Suche  beschleunigen  \",", false);
    let titled = store.task_payload(ticket.id).unwrap();
    assert_eq!(titled.intent_title.as_deref(), Some("Suche beschleunigen"));
    assert_eq!(titled.prompt, ticket.prompt);
    store.scheduler_tick().unwrap();
    let assigned = store.task_payload(ticket.id).unwrap();
    assert_eq!(assigned.status, TicketState::ImplementationPreparing);
    assert_eq!(assigned.status.overview(), IntentOverviewColumn::Implementer);
    assert!(assigned.execution_command.is_some());

    let response = r#"{"intent_title":"Anderer Titel","action":"new","reason":"New workspace"}"#;
    report(4, "assistant", response, true);
    decide(&store, &routing, response);
    store.scheduler_tick().unwrap();
    let routed = store.task_payload(ticket.id).unwrap();
    assert_eq!(routed.intent_title, titled.intent_title);
    assert_eq!(routed.execution_command, assigned.execution_command);
}

fn assert_waiting_for_title(store: &Store, id: TicketId) {
    let ticket = store.task_payload(id).unwrap();
    assert!(ticket.intent_title.is_none());
    assert_eq!(ticket.status.overview(), IntentOverviewColumn::Orchestrator);
    assert!(ticket.execution_command.is_none());
    assert!(!store.snapshot().unwrap().streams.iter().any(|s| s.ticket_ids.contains(&id)));
}

fn title_request(store: &Store, runner: RunnerId) -> RunnerCommand {
    store.scheduler_tick().unwrap();
    for preparation in store.pending(runner).unwrap().iter().filter(|c|
        c.kind==CommandKind::PrepareWorkspace && store.snapshot().unwrap().streams.iter()
            .any(|s|s.id==c.stream_id && s.ticket_ids.is_empty())) {
        prepare(store,preparation);
    }
    store.scheduler_tick().unwrap();
    store.pending(runner).unwrap().into_iter().find(|c|c.agent_spec.as_ref()
        .is_some_and(|s|s.role=="orchestrator" && s.read_only && s.prompt.contains("title-only request"))).unwrap()
}

#[test]
#[ignore = "Requires explicit permission to start a test database"]
fn queued_intents_get_a_title_on_the_first_tick_without_an_implementation_slot() {
    for pinned_offline in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("early-titles");
        let store = Store::open_test(&path).unwrap();
        let project = store.create_project(CreateProject {
            logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
            name: "Early titles".into(), repository: "factory:managed".into(), base_branch: "main".into(),
        }).unwrap();
        configure_models(&store);
        let runner = RunnerId::new();
        let selected = pinned_offline.then(RunnerId::new);
        if let Some(selected) = selected {
            let db = factoryd::database::Connection::open_test(&path).unwrap();
            db.execute("INSERT INTO runner_identities(id,name) VALUES($1,'Offline Runner')",
                [selected.to_string()]).unwrap();
        }
        let save = |prompt: &str, runner_id: Option<RunnerId>| store.submit_task(SubmitTask {
            task: SaveTask { request_id: RequestId::new(), id: None, expected_revision: Revision(0),
                project_id: project.id, requested_session: None, prompt: prompt.into(), images: vec![] },
            files: vec![], draft: false, edit_token: None, include_project_knowledge: Some(false), grill_me: None,
            runner_selection: runner_id.map(|runner_id| IntentRunnerSelection { runner_id: Some(runner_id) }),
        }).unwrap();
        let first = save("Occupy one implementation slot", None);
        store.autostart_runner(runner).unwrap();
        let policy = store.scheduler_policy(project.id).unwrap().unwrap();
        store.set_scheduler(project.id, SetScheduler {
            request_id: RequestId::new(), expected_revision: policy.revision, enabled: true,
            runner_ids: vec![runner], max_parallel: if pinned_offline { 2 } else { 1 },
        }).unwrap();
        let naming = title_request(&store, runner);
        decide(&store, &naming, r#"{"intent_title":"Occupy one slot"}"#);
        store.scheduler_tick().unwrap();
        let active = store.task_payload(first.id).unwrap().execution_command.unwrap();

        let queued = save("Improve queued search", selected);
        store.scheduler_tick().unwrap();
        let naming = store.pending(runner).unwrap().into_iter().find(|c| c.agent_spec.as_ref()
            .is_some_and(|s| s.role == "orchestrator" && s.read_only && s.prompt.contains("Improve queued search")))
            .expect("the first tick should already start title generation");
        let waiting = store.task_payload(queued.id).unwrap();
        assert_eq!(waiting.status, if pinned_offline { TicketState::WaitingRunner } else { queued.status });
        decide(&store, &naming, r#"{"intent_title":"Improve search"}"#);
        store.scheduler_tick().unwrap();
        let titled = store.task_payload(queued.id).unwrap();
        assert_eq!(titled.intent_title.as_deref(), Some("Improve search"));
        assert_eq!(titled.status, waiting.status);
        assert_eq!(titled.requested_runner, selected);
        assert_eq!(titled.execution_command, None);
        assert_eq!(store.task_payload(first.id).unwrap().execution_command, Some(active));
    }
}

#[test]
fn draft_title_uses_first_saved_input_and_only_changes_on_changed_submission() {
    for changed_attachment in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open_test(&dir.path().join("draft-title")).unwrap();
        let project = store.create_project(CreateProject {
            logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
            name: "Draft title".into(), repository: "factory:managed".into(), base_branch: "main".into(),
        }).unwrap();
        configure_models(&store);
        let original_file = PromptFile::from_bytes("original.txt".into(), b"original").unwrap();
        let save = |previous: Option<&Ticket>, prompt: &str, file: PromptFile, draft| store.submit_task(SubmitTask {
            task: SaveTask {
                request_id: RequestId::new(), id: previous.map(|t|t.id),
                expected_revision: previous.map_or(Revision(0),|t|t.revision), project_id: project.id,
                requested_session: None, prompt: prompt.into(), images: vec![],
            },
            files: vec![file], draft, edit_token: None, include_project_knowledge: Some(false), grill_me: None, runner_selection: None,
        }).unwrap();
        let first = save(None, "Fix the first issue", original_file.clone(), true);
        let edited = save(Some(&first), "This was edited without a Runner", original_file.clone(), true);
        let runner = RunnerId::new();
        store.autostart_runner(runner).unwrap();
        let naming = title_request(&store, runner);
        let input = &naming.agent_spec.as_ref().unwrap().prompt;
        assert!(input.contains("Fix the first issue") && !input.contains("edited without a Runner"));
        decide(&store, &naming, r#"{"intent_title":"Fix first issue"}"#);
        store.scheduler_tick().unwrap();
        let titled = store.task_payload(first.id).unwrap();
        assert_eq!(titled.status, TicketState::Draft);
        assert_eq!(titled.revision, edited.revision);
        assert_eq!(titled.intent_title.as_deref(), Some("Fix first issue"));
        let edited_again = save(Some(&titled), "Another intermediate edit", original_file.clone(), true);
        store.scheduler_tick().unwrap();
        assert_eq!(edited_again.intent_title, titled.intent_title);
        assert!(store.pending(runner).unwrap().is_empty());

        let submitted_file = if changed_attachment {
            PromptFile::from_bytes("new.txt".into(), b"replacement").unwrap()
        } else { original_file };
        let submitted = save(Some(&edited_again), "  Fix the first issue\n", submitted_file, false);
        if changed_attachment {
            assert!(submitted.intent_title.is_none());
            let naming = title_request(&store, runner);
            assert!(naming.agent_spec.unwrap().prompt.contains("new.txt"));
        } else {
            assert_eq!(submitted.intent_title, titled.intent_title);
        }
    }
}

#[test]
fn missing_intent_title_is_retried_before_implementation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let store = Store::open_test(&path).unwrap();
    let project = store.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Title backfill".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&store);
    let ticket = store.save_task(SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, requested_session: None, prompt: "Bitte die Suche schneller machen".into(), images: vec![],
    }).unwrap();
    let runner = RunnerId::new();
    store.autostart_runner(runner).unwrap();
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    let id = ticket.id.to_string();
    let route = || db.query_row("SELECT count(*) FROM task_routing WHERE ticket_id=$1",
        [&id],|r|r.get::<_,u64>(0)).unwrap();
    let route_before = route();
    let naming = || store.pending(runner).unwrap().into_iter().find(|c| c.agent_spec.as_ref()
        .is_some_and(|a| a.role == "orchestrator" && a.read_only && a.prompt.contains("title-only request")));
    let first = title_request(&store, runner);
    assert_waiting_for_title(&store, ticket.id);
    decide(&store, &first, r#"{"intent_title":" "}"#);
    store.scheduler_tick().unwrap();
    assert_waiting_for_title(&store, ticket.id);
    assert!(naming().is_none(), "invalid replies should be retried with a delay");
    db.execute("UPDATE task_title_runs SET after_ms=0 WHERE ticket_id=$1", [&id]).unwrap();
    store.scheduler_tick().unwrap();
    let retry = naming().unwrap();
    assert_ne!(retry.id, first.id);
    decide(&store, &retry, r#"{"intent_title":"Suche für alle Projekte beschleunigen jetzt","action":"discard","reason":"not a routing decision"}"#);
    store.scheduler_tick().unwrap();

    let titled = store.task_payload(ticket.id).unwrap();
    assert_eq!(titled.intent_title.as_deref(), Some("Suche für alle Projekte beschleunigen"));
    assert_eq!(titled.prompt, ticket.prompt);
    assert_eq!(titled.status, TicketState::ImplementationPreparing);
    assert!(titled.execution_command.is_some());
    let route_after = route();
    assert_eq!(route_before, route_after);
    assert!(naming().is_none());
}

#[test]
fn long_prompt_reaches_its_own_worker_without_truncation_or_routing() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Long prompt".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let prompt = format!("Implement changes\n{}Do not push.", "Details: ä, ö, ü.\n".repeat(3_000));
    let ticket = store.save_task(SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, requested_session: None, prompt: prompt.clone(), images: vec![],
    }).unwrap();
    assert_eq!(ticket.prompt.as_deref(), Some(prompt.as_str()));
    store.autostart_runner(runner).unwrap();
    route_new(&store, ticket.id);
    prepare(&store, &store.pending(runner).unwrap()[0]);
    store.scheduler_tick().unwrap();
    let worker = store.pending(runner).unwrap().pop().unwrap();
    assert!(is_implementer(&worker));
    assert_eq!(store.task_payload(ticket.id).unwrap().execution_command,Some(worker.id));
    let spec = worker.agent_spec.unwrap();
    assert!(!spec.read_only);
    assert!(spec.prompt.starts_with(&prompt));
}

#[test]
fn skills_reach_the_implementer_and_are_pinned_before_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    let project = store.create_project(CreateProject {
        logo: None,
        runner_mapping: None,
        key: None,
        request_id: RequestId::new(),
        name: "Skills".into(),
        repository: "factory:managed".into(),
        base_branch: "main".into(),
    }).unwrap();
    configure_models(&store);
    let package = store.import_factory_skill(factory_protocol::skills::ImportFactorySkill {
        request_id:RequestId::new(),id:"checklist".into(), name:"Checklist".into(),
        description:"Review checklist".into(), current_version:0,
        files:[("SKILL.md".into(),"Review carefully".into())].into(),
    }).unwrap();
    let change = |revision, id: &str| store.set_project_skills(project.id, SetProjectSkills {
        request_id: RequestId::new(),
        expected_revision: Revision(revision),
        repo_skills: vec![id.into()],
        factory_skills: if revision == 0 {vec![package.reference.clone()]} else {vec![]},
    }).unwrap();
    change(0, "review");
    let task = |requested_session| SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, prompt: "Work".into(), images: vec![], requested_session,
    };
    let ticket = store.save_task(task(None)).unwrap();
    change(1, "docs");
    let runner = RunnerId::new();
    store.autostart_runner(runner).unwrap();
    route_new(&store, ticket.id);
    prepare(&store, &store.pending(runner).unwrap()[0]);
    store.scheduler_tick().unwrap();
    let implementer = store.pending(runner).unwrap().pop().unwrap();
    assert!(!implementer.agent_spec.as_ref().unwrap().read_only);
    assert_eq!(implementer.agent_spec.as_ref().unwrap().repo_skills.as_deref(), Some(&["review".into()][..]));
    assert_eq!(implementer.agent_spec.as_ref().unwrap().factory_skills, [package.reference.clone()]);
    assert!(store.require_repo_skill_support(runner, implementer.id, implementer.ownership_epoch, false).is_err());
    store.require_repo_skill_support(runner, implementer.id, implementer.ownership_epoch, true).unwrap();
    assert!(store.snapshot().unwrap().tickets.iter().any(|t| {
        t.id == ticket.id && t.execution_command == Some(implementer.id)
    }));
    let fresh=store.save_task(task(Some(implementer.id))).unwrap();
    assert!(fresh.requested_session.is_none(),"A new intent must not reuse a session with older skills");
    assert!(store.factory_skill_for_command(runner,implementer.id,package.reference.clone()).is_err());
    store.acknowledge(runner,implementer.id,AckCommand {request_id:RequestId::new(),
        ownership_epoch:implementer.ownership_epoch}).unwrap();
    assert!(store.factory_skill_for_command(RunnerId::new(),implementer.id,package.reference.clone()).is_err());
    let bundle = store.factory_skill_for_command(runner,implementer.id,package.reference).unwrap();
    assert_eq!(bundle.files["SKILL.md"],"Review carefully");
}

#[test]
fn orchestrator_retries_failed_preparation_after_cooldown_and_restart() {
    check_preparation_retry("OpenCode unavailable", false);
}

#[test]
fn inaccessible_project_path_waits_on_its_assigned_runner_and_recovers() {
    check_preparation_retry(
        "Cannot create project parent folder on the runner: Permission denied (os error 13); path: /opt/repos",
        true,
    );
}

fn check_preparation_retry(error: &str, access_denied: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s.create_project(CreateProject {
        logo: None,
        runner_mapping: None,
        key: None,
        request_id: RequestId::new(),
        name: "Recover".into(),
        repository: "factory:managed".into(),
        base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let ticket = s.save_task(SaveTask {
        request_id: RequestId::new(),
        id: None,
        expected_revision: Revision(0),
        project_id: p.id,
        prompt: "Do work".into(),
        images: vec![],
        requested_session: None,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    assert_waiting_for_title(&s, ticket.id);
    let first = s.pending(runner).unwrap().pop().unwrap();
    assert_eq!(first.kind, CommandKind::PrepareWorkspace);
    complete(&s, &first, CommandOutput::WorkspaceError {
        workspace_error: error.into(),
    });
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().iter().all(|c|c.stream_id!=first.stream_id));
    assert!(s.snapshot().unwrap().intent_problems.is_empty(),
        "Title preparation must not create an execution blocker");
    let history = s.task_history(ticket.id, None).unwrap();
    if access_denied {
        assert_waiting_for_title(&s, ticket.id);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        db.execute("UPDATE events SET created_unix_ms=$1 WHERE aggregate_id=$2 AND kind='command.updated'",
            factoryd::database::params![now - 5_000, first.id.to_string()]).unwrap();
        drop(db);
        s.scheduler_tick().unwrap();
        assert!(s.pending(runner).unwrap().iter().all(|c|c.stream_id!=first.stream_id),
            "Do not retry before the short cooldown");
    } else {
        assert!(matches!(s.command_payload(first.id).unwrap().result,
            Some(CommandOutput::WorkspaceError {workspace_error}) if workspace_error==error));
    }
    assert!(history.entries.iter().any(|entry| entry.message == "Aufgabe eingereiht"));
    assert!(history.entries.windows(2).all(|pair| pair[0].sequence > pair[1].sequence));
    drop(s);

    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute("UPDATE events SET created_unix_ms=0 WHERE aggregate_id=$1 AND kind='command.updated'",
        [first.id.to_string()]).unwrap();
    drop(db);
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap().into_iter().filter(|c|c.stream_id==first.stream_id).collect::<Vec<_>>();
    assert_eq!(pending.len(), 1);
    let retry = &pending[0];
    assert_eq!(retry.kind, CommandKind::PrepareWorkspace);
    assert_eq!(retry.stream_id, first.stream_id);
    assert_ne!(retry.id, first.id);
    prepare(&s, retry);
    s.scheduler_tick().unwrap();
    let decision = s.pending(runner).unwrap().into_iter().find(|c|c.stream_id==first.stream_id).unwrap();
    decide(&s, &decision, r#"{"intent_title":"Recovered"}"#);
    s.scheduler_tick().unwrap();
    assert!(s.snapshot().unwrap().streams.iter().any(|w| w.ticket_ids == [ticket.id]));
    let history = s.task_history(ticket.id, None).unwrap();
    assert_eq!(s.task_payload(ticket.id).unwrap().status, TicketState::ImplementationPreparing);
    assert_eq!(s.task_payload(ticket.id).unwrap().intent_title.as_deref(),Some("Recovered"));
    assert!(history.entries.iter().all(|entry|entry.command_id!=Some(decision.id)),
        "Independent title jobs do not become intent execution history");
}

#[test]
fn automatic_setup_preserves_user_model_and_missing_model_blocks_agents() {
    for configured in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let p = s
            .create_project(CreateProject {
                logo: None,
                runner_mapping: None,
                key: None,
                request_id: RequestId::new(),
                name: "Pinned".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        if configured {
            configure_models(&s);
        }
        let before = s.snapshot().unwrap().projects[0].profile.clone();
        s.create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: p.id,
            title: "Work".into(),
            description: "Work".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
        let runner = RunnerId::new();
        s.autostart_runner(runner).unwrap();
        assert_eq!(s.snapshot().unwrap().projects[0].profile, before);
        s.scheduler_tick().unwrap();
        for command in s.pending(runner).unwrap() {
            prepare(&s, &command);
        }
        s.scheduler_tick().unwrap();
        let snapshot = s.snapshot().unwrap();
        let agents: Vec<_> = snapshot
            .commands
            .iter()
            .filter(|c| c.kind == CommandKind::RunAgent)
            .collect();
        if configured {
            assert_eq!(agents.len(), 1);
            assert_eq!(agents[0].agent_spec.as_ref().unwrap().profile, before);
        } else {
            assert!(agents.is_empty());
        }
        drop(s);
        assert_eq!(
            Store::open_test(&path).unwrap().snapshot().unwrap().projects[0].profile,
            before
        );
    }
}

#[test]
fn integrated_main_memory_is_once_only_provenanced_and_project_scoped() {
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
                runner_mapping: None,
                key: None,
                request_id: RequestId::new(),
                name: "Memory".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        let ticket=s.create_ticket(CreateTicket {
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
                     summary: format!("{PUBLICATION_PREPARED_PREFIX}\nImplemented calculator; tests pass"),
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
        confirm_test_main_receipt(&s,&path,ticket.id,p.id,work.id,runner);
         assert!(s.pending(runner).unwrap().is_empty(), "Memory must wait for final archive");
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
        for preparation in s.pending(runner).unwrap().iter().filter(|c|c.kind==CommandKind::PrepareWorkspace) {
            prepare(&s,preparation);
        }
        s.scheduler_tick().unwrap();
        let eval = s.pending(runner).unwrap()[0].clone();
        assert_eq!(
            eval.agent_spec.as_ref().unwrap().role,
            "memorizer"
        );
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
        let evaluated=s.snapshot().unwrap().commands.iter().filter(|c|
            c.agent_spec.as_ref().is_some_and(|s|s.role=="memorizer")).count();
        assert_eq!(evaluated,1,"Restart must not duplicate memory extraction");
        if output.contains("calculator implementation") {
            let old = notes[0].clone();
            let follow_ticket = s.save_task(SaveTask {
                request_id: RequestId::new(),
                id: None,
                expected_revision: Revision(0),
                project_id: p.id,
                prompt: "Correct the calculator tests".into(),
                images: vec![],
                requested_session: None,
            })
            .unwrap();
            route_new(&s, follow_ticket.id);
            let prep = s.pending(runner).unwrap().into_iter().find(|c| c.kind == CommandKind::PrepareWorkspace).unwrap();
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
            confirm_test_main_receipt(&s,&path,follow_ticket.id,p.id,follow.id,runner);
            s.scheduler_tick().unwrap();
            let evaluation = s
                .pending(runner)
                .unwrap()
                .into_iter()
                .find(|c| {
                    c.agent_spec
                        .as_ref()
                        .is_some_and(|a| a.role == "memorizer")
                })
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
            assert_eq!(previous.superseded_by.is_none(),racing,
                "Only a current offered project observation can be replaced");
        }
    }
}

#[test]
fn orchestrator_answers_supported_questions_or_escalates_to_the_user() {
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
                runner_mapping: None,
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
        if matches!(reply, "approved form" | "conflicting form" | "interview with FAQ") {
            for answer in ["blue", "green"].into_iter().take(if reply == "conflicting form" { 2 } else { 1 }) {
                s.create_knowledge(CreateKnowledge {
                    request_id: RequestId::new(), project_id: p.id, ticket_id: None, branch: Some("main".into()),
                    title: "Approved question".into(), source: "orchestrator-approved-faq".into(),
                    content: serde_json::json!({ "form": schema, "answer": { "color": answer } }).to_string(),
                    source_command: None, priority: 1, supersedes: None,
                }).unwrap();
            }
        }
        let mut form_payload = schema;
        form_payload["id"] = "request_test".into();
        form_payload["sessionID"] = worker.session_id().into();
        let external = ExternalQuestion {
            external_id: "request_test".into(),
            kind: if form { QuestionKind::Form } else { QuestionKind::Permission },
            payload: if form {
                form_payload
            } else {
                serde_json::json!({"id":"request_test","sessionID":worker.session_id(),"action":"read","resources":["resource"]})
            },
        };
        let question = s.sync_questions(runner, worker.id, QuestionSnapshot {
            ownership_epoch: 1,
            questions: vec![external.clone()],
        }).unwrap()[0].clone();
        if reply == "permission timeout" {
            let db = factoryd::database::Connection::open_test(&path).unwrap();
            db.execute("UPDATE events SET created_unix_ms=0 WHERE kind='question.created' AND aggregate_id=$1",
                [question.id.to_string()]).unwrap();
            for _ in 0..3 { s.scheduler_tick().unwrap(); }
            let timed_out = &s.snapshot().unwrap().questions[0];
            assert_eq!(timed_out.state, QuestionState::Pending);
            assert!(timed_out.orchestration_note.starts_with("human:"));
            continue;
        }
        s.scheduler_tick().unwrap();
        if matches!(reply, "ordinary form" | "conflicting form") {
            let prep = s.pending(runner).unwrap().into_iter()
                .find(|c| c.kind == CommandKind::PrepareWorkspace).unwrap();
            prepare(&s, &prep);
            s.scheduler_tick().unwrap();
            let evaluation = s.pending(runner).unwrap().into_iter()
                .find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "orchestrator-question")).unwrap();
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
            let queued = s.answer_question(question.id, AnswerQuestion {
                request_id: RequestId::new(),
                legacy_revision: None,
                answer: serde_json::json!({"color":"red"}),
            }).unwrap();
            let answered = s.answer_delivery(runner, question.id, AnswerDelivery {
                request_id: RequestId::new(),
                ownership_epoch: 1,
                answer_request: queued.answer_request.unwrap(),
                state: QuestionState::Answered,
            }).unwrap();
            let mut repeated_external = external;
            repeated_external.payload["title"] = serde_json::json!("Changed text under the same ID");
            let repeated = s.sync_questions(runner, worker.id, QuestionSnapshot {
                ownership_epoch: 1,
                questions: vec![repeated_external],
            }).unwrap();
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

fn complete(s: &Store, c: &RunnerCommand, result: CommandOutput) {
    s.acknowledge(
        c.runner_id,
        c.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: c.ownership_epoch,
        },
    )
    .unwrap();
    s.complete(
        c.runner_id,
        c.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: c.ownership_epoch,
            result,
        },
    )
    .unwrap();
}
fn prepare(s: &Store, c: &RunnerCommand) {
    complete(
        s,
        c,
        CommandOutput::Workspace {
            workspace: Workspace {
                path: format!("/work/{}", c.stream_id),
                branch: c.workspace_spec.as_ref().unwrap().branch.clone(),
                base_commit: "a".repeat(40),
            },
        },
    );
}
fn agent_reply(s: &Store, c: &RunnerCommand, text: &str) {
    complete(s, c, CommandOutput::Agent { agent: AgentProgress {
        session_id: c.session_id(), message_id: agent_message_id(c.id),
        phase: AgentPhase::Succeeded, summary: text.into(),
    }});
}

fn final_archive(s: &Store, c: &RunnerCommand) {
    s.report_archive(c.runner_id, c.id, ReportArchive {
        ownership_epoch: c.ownership_epoch,
        batch: ArchiveBatch { session_id: c.session_id(), revision: 1,
            captured_unix_ms: 1, final_scan_complete: true, messages: vec![] },
    }).unwrap();
}

#[test]
fn workspace_identity_failure_requeues_once_without_duplicating_the_intent() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Workspace guard".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&store);
    let original = store.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "A task".into(),
        description: "Original request".into(), acceptance_criteria: String::new(), priority: 0,
    }).unwrap();
    let runner = RunnerId::new();
    store.autostart_runner(runner).unwrap();
    let next = || {
        store.scheduler_tick().unwrap();
        prepare(&store, &store.pending(runner).unwrap().into_iter()
            .find(|command| command.kind == CommandKind::PrepareWorkspace).unwrap());
        store.scheduler_tick().unwrap();
        store.pending(runner).unwrap().into_iter()
            .find(|command| is_implementer(command)).unwrap()
    };
    let fail = |command: &RunnerCommand| complete(&store, command, CommandOutput::Agent { agent: AgentProgress {
        session_id: command.session_id(), message_id: agent_message_id(command.id),
        phase: AgentPhase::Failed, summary: WORKSPACE_IDENTITY_FAILURE.into(),
    }});
    let first = next();
    fail(&first);
    let requeued = store.snapshot().unwrap();
    assert_eq!(requeued.tickets[0].id, original.id);
    assert_eq!(requeued.tickets[0].status, TicketState::Backlog);
    let second = next();
    assert_ne!(second.stream_id, first.stream_id);
    assert!(second.agent_spec.as_ref().unwrap().prompt.contains("Original request"));
    fail(&second);
    store.scheduler_tick().unwrap();
    let blocked = store.snapshot().unwrap();
    assert_eq!(blocked.tickets.len(), 1);
    assert_eq!(blocked.tickets[0].status, TicketState::RecoveryQueued);
    assert!(blocked.intent_problems.iter().any(|problem| problem.ticket_id == original.id
        && problem.reason.contains("Runner-Zuordnung")));
}

#[test]
fn retained_discussion_stays_open_and_can_be_resumed_or_implemented() {
    run_discussion_handoff(false);
}

#[test]
fn discussion_chat_never_authorizes_implementation_without_explicit_action() {
    run_discussion_handoff(true);
}

fn run_discussion_handoff(from_chat: bool) {
    let dir=tempfile::tempdir().unwrap();
    let path=dir.path().join("discussion");
    let store = Store::open_test(&path).unwrap();
    let project = store.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Discussion".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let original = "Grill me about the import format";
    let ticket = store.save_task(SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, requested_session: None, prompt: original.into(), images: vec![],
    }).unwrap();
    // Retained discussion queued before the new-intent session cutover.
    let db=factoryd::database::Connection::open_test(&path).unwrap();
    db.execute("UPDATE tickets SET status='discussion_queued',routing_note=$2 WHERE id=$1",
        factoryd::database::params![ticket.id.to_string(),DISCUSSION_OPEN_NOTE]).unwrap();
    store.autostart_runner(runner).unwrap();
    route_new(&store, ticket.id);
    prepare(&store, &store.pending(runner).unwrap()[0]);
    store.scheduler_tick().unwrap();
    let first = store.pending(runner).unwrap().pop().unwrap();
    let spec = first.agent_spec.as_ref().unwrap();
    assert!(spec.discussion && spec.read_only && !spec.defer_publication);
    assert_eq!(store.task_payload(ticket.id).unwrap().status,TicketState::DiscussionPreparing);
    assert!(spec.prompt.starts_with(DISCUSSION_INSTRUCTIONS));
    assert!(spec.prompt.contains("native OpenCode `question` tool"));
    assert!(spec.prompt.contains("ask it with the `question` tool in the same run"));
    assert!(spec.user_prompt.is_some());
    let action = |action| store.set_discussion(ticket.id, SetDiscussion { request_id: RequestId::new(), action });
    assert!(action(DiscussionAction::Close).is_err());
    store.acknowledge(runner, first.id, AckCommand {
        request_id: RequestId::new(), ownership_epoch: first.ownership_epoch,
    }).unwrap();
    assert_eq!(store.task_payload(ticket.id).unwrap().status,TicketState::DiscussionRunning);
    let questions = store.sync_questions(runner, first.id, QuestionSnapshot {
        ownership_epoch: first.ownership_epoch,
        questions: vec![ExternalQuestion {
            kind: QuestionKind::Form, external_id: "request_format".into(),
            payload: serde_json::json!({"id":"request_format","sessionID":first.session_id(),"title":"Would CSV or JSON fit?",
                "fields":[{"key":"format","type":"string","required":true}]}),
        }],
    }).unwrap();
    assert_eq!(questions[0].state, QuestionState::Pending);
    assert_eq!(store.task_payload(ticket.id).unwrap().status,TicketState::DiscussionNeedsReply);
    assert!(questions[0].orchestration_note.is_empty());
    let queued = store.answer_question(questions[0].id, AnswerQuestion {
        request_id: RequestId::new(), legacy_revision: None, answer: serde_json::json!({"format":"JSON"}),
    }).unwrap();
    assert_eq!(queued.state, QuestionState::AnswerQueued);
    let running = store.task_payload(ticket.id).unwrap().status;
    assert_eq!(running, TicketState::DiscussionRunning);
    assert_eq!(running.tone(), "info");
    assert!(!running.requires_attention());
    store.answer_delivery(runner, queued.id, AnswerDelivery {
        request_id: RequestId::new(), ownership_epoch: first.ownership_epoch,
        answer_request: queued.answer_request.unwrap(), state: QuestionState::Rejected,
    }).unwrap();
    assert_eq!(store.task_payload(ticket.id).unwrap().status, TicketState::DiscussionNeedsReply);
    let queued = store.answer_question(queued.id, AnswerQuestion {
        request_id: RequestId::new(), legacy_revision: None, answer: serde_json::json!({"format":"JSON"}),
    }).unwrap();
    assert_eq!(store.task_payload(ticket.id).unwrap().status, TicketState::DiscussionRunning);
    store.answer_delivery(runner, queued.id, AnswerDelivery {
        request_id: RequestId::new(), ownership_epoch: first.ownership_epoch,
        answer_request: queued.answer_request.unwrap(), state: QuestionState::Answered,
    }).unwrap();
    // The next tool question belongs to the same run, without another chat prompt.
    let questions = store.sync_questions(runner, first.id, QuestionSnapshot {
        ownership_epoch: first.ownership_epoch,
        questions: vec![ExternalQuestion {
            kind: QuestionKind::Form, external_id: "request_encoding".into(),
            payload: serde_json::json!({"id":"request_encoding","sessionID":first.session_id(),"title":"Which encoding?",
                "fields":[{"key":"encoding","type":"string","required":true}]}),
        }],
    }).unwrap();
    assert!(questions.iter().any(|q| q.id == queued.id && q.state == QuestionState::Answered));
    let followup_question = questions.iter().find(|q| q.external.external_id == "request_encoding").unwrap();
    assert_eq!(followup_question.state, QuestionState::Pending);
    assert_eq!(store.task_payload(ticket.id).unwrap().status, TicketState::DiscussionNeedsReply);
    assert_eq!(followup_question.session_id, first.session_id());
    assert!(followup_question.orchestration_note.is_empty());
    let followup_answer = store.answer_question(followup_question.id, AnswerQuestion {
        request_id: RequestId::new(), legacy_revision: None, answer: serde_json::json!({"encoding":"UTF-8"}),
    }).unwrap();
    store.answer_delivery(runner, followup_answer.id, AnswerDelivery {
        request_id: RequestId::new(), ownership_epoch: first.ownership_epoch,
        answer_request: followup_answer.answer_request.unwrap(), state: QuestionState::Answered,
    }).unwrap();
    store.complete(runner, first.id, CommandResult {
        request_id: RequestId::new(), ownership_epoch: first.ownership_epoch,
        result: CommandOutput::Agent { agent: AgentProgress {
            session_id: first.session_id(), message_id: agent_message_id(first.id),
            phase: AgentPhase::Succeeded, summary: "JSON with UTF-8 fits.".into(),
        } },
    }).unwrap();
    final_archive(&store, &first);
    store.scheduler_tick().unwrap();
    let snapshot = store.snapshot().unwrap();
    assert_eq!(snapshot.tickets[0].routing_note, DISCUSSION_OPEN_NOTE);
    assert_eq!(snapshot.manual_sessions, [first.id]);
    assert!(store.pending(runner).unwrap().is_empty());
    assert_eq!(store.task_payload(ticket.id).unwrap().status,TicketState::DiscussionNeedsDecision);
    assert_eq!(action(DiscussionAction::Close).unwrap().status, TicketState::DiscussionClosed);
    assert!(store.snapshot().unwrap().manual_sessions.is_empty());
    let reopen = PromptSession {
        request_id: RequestId::new(), prompt: "We decided on JSON only".into(), files: vec![], images: vec![],
    };
    assert!(store.reopen_discussion_with_prompt(ticket.id, PromptSession {
        request_id: RequestId::new(), prompt: "  ".into(), files: vec![], images: vec![],
    }).is_err());
    assert_eq!(store.task_payload(ticket.id).unwrap().status, TicketState::DiscussionClosed);
    let reopened = store.reopen_discussion_with_prompt(ticket.id, reopen.clone()).unwrap();
    assert_eq!(reopened.status, TicketState::DiscussionPreparing);
    assert_eq!(reopened.routing_note, DISCUSSION_OPEN_NOTE);
    assert_eq!(store.reopen_discussion_with_prompt(ticket.id, reopen).unwrap().execution_command, reopened.execution_command);
    let pending = store.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let followup = pending.into_iter().next().unwrap();
    assert_eq!(Some(followup.id), reopened.execution_command);
    assert_eq!(followup.session_root(), first.id);
    assert!(followup.agent_spec.as_ref().unwrap().discussion);
    let spec = followup.agent_spec.as_ref().unwrap();
    assert_eq!(spec.user_prompt.as_deref(), Some("We decided on JSON only"));
    assert!(spec.prompt.contains("native OpenCode `question` tool"));
    assert!(spec.prompt.contains("ask it with the `question` tool in the same run"));
    let early_reply = format!("The outcome is JSON import. Please implement it now. {} Keep the legacy import alias.", "context ".repeat(350));
    agent_reply(&store, &followup, &early_reply);
    let next = store.prompt_manual_session(first.id, PromptSession {
        request_id: RequestId::new(), prompt: "Bitte noch nicht umsetzen. UTF-8 verwenden.".into(), files: vec![], images: vec![],
    }).unwrap();
    assert_eq!(next.agent_spec.as_ref().unwrap().continuation.as_ref().unwrap().previous_command_id, followup.id);
    assert_eq!(next.state, CommandState::Pending);
    final_archive(&store, &followup);
    agent_reply(&store, &next, "Agreed.");
    final_archive(&store, &next);
    let unsent = store.prompt_manual_session(first.id, PromptSession {
        request_id: RequestId::new(), prompt: "A follow-up".into(), files: vec![], images: vec![],
    }).unwrap();
    complete(&store, &unsent, CommandOutput::Agent { agent: AgentProgress {
        session_id: unsent.session_id(), message_id: agent_message_id(unsent.id),
        phase: AgentPhase::Failed, summary: WORKSPACE_IDENTITY_FAILURE.into(),
    }});
    let retried = store.prompt_manual_session(first.id, PromptSession {
        request_id: RequestId::new(), prompt: "A follow-up".into(), files: vec![], images: vec![],
    }).unwrap();
    assert_eq!(retried.session_id(), first.session_id());
    assert_eq!(retried.agent_spec.as_ref().unwrap().continuation.as_ref().unwrap().previous_command_id, next.id);
    agent_reply(&store, &retried, "Agreed.");
    final_archive(&store, &retried);
    let mut decisions = Vec::new();
    for point in 1..=25 {
        let decision = format!("Agreed requirement #{point}: preserve field {point}.");
        let turn = store.prompt_manual_session(first.id, PromptSession {
            request_id: RequestId::new(), prompt: decision.clone(), files: vec![], images: vec![],
        }).unwrap();
        agent_reply(&store, &turn, "Agreed.");
        final_archive(&store, &turn);
        decisions.push(decision);
    }
    assert_eq!(store.task_payload(ticket.id).unwrap().routing_note, DISCUSSION_OPEN_NOTE);
    let chat_handoff = if from_chat {
        let body = PromptSession {
            request_id: RequestId::new(), prompt: "Alles klar, bitte jetzt umsetzen!".into(), files: vec![], images: vec![],
        };
        let turn = store.prompt_manual_session(first.id, body.clone()).unwrap();
        assert_eq!(store.prompt_manual_session(first.id, body).unwrap().id, turn.id);
        assert!(turn.agent_spec.as_ref().unwrap().read_only);
        assert_eq!(turn.agent_spec.as_ref().unwrap().user_prompt.as_deref(), Some("Alles klar, bitte jetzt umsetzen!"));
        agent_reply(&store, &turn, "Implement JSON import with UTF-8.");
        assert_eq!(store.task_payload(ticket.id).unwrap().status,TicketState::DiscussionNeedsDecision);
        assert!(store.pending(runner).unwrap().is_empty(),"Chat prose is never implementation authorization");
        final_archive(&store,&turn);
        action(DiscussionAction::Implement).unwrap();
        Some(turn)
    } else {
        action(DiscussionAction::Implement).unwrap();
        None
    };
    let queued = store.task_payload(ticket.id).unwrap();
    assert_eq!(queued.status, TicketState::ImplementationQueued);
    assert_ne!(queued.routing_note, DISCUSSION_OPEN_NOTE);
    assert!(store.snapshot().unwrap().manual_sessions.is_empty());
    store.scheduler_tick().unwrap();
    let preparation = store.task_payload(ticket.id).unwrap().execution_command.unwrap();
    let preparation = store.pending(runner).unwrap().into_iter()
        .find(|command| command.id == preparation).unwrap();
    prepare(&store, &preparation);
    store.scheduler_tick().unwrap();
    // Background work (e.g. memory extraction) can also be pending. Its timing
    // must not decide which agent this handoff regression inspects.
    let implementation = store.task_payload(ticket.id).unwrap().execution_command.unwrap();
    let implementer = store.pending(runner).unwrap().into_iter()
        .find(|command| command.id == implementation).unwrap();
    assert_ne!(implementer.stream_id, first.stream_id);
    let spec = implementer.agent_spec.as_ref().unwrap();
    assert!(!spec.discussion && !spec.read_only);
    assert!(spec.prompt.contains("We decided on JSON only"));
    assert!(spec.prompt.contains("Keep the legacy import alias."));
    let mut context = spec.prompt.as_str();
    for decision in decisions {
        context = context.split_once(&decision).expect("every decision survives in order").1;
    }
    if let Some(turn) = chat_handoff {
        assert!(spec.prompt.contains("Implement JSON import with UTF-8."));
        final_archive(&store, &turn);
        let running = store.task_payload(ticket.id).unwrap();
        assert_eq!(running.execution_command, Some(implementer.id));
        assert_ne!(running.routing_note, DISCUSSION_OPEN_NOTE);
    }
    assert_eq!(store.snapshot().unwrap().tickets[0].prompt.as_deref(), Some(original));
}

#[test]
fn manual_followup_after_unsent_failure_waits_for_empty_archive_then_starts_once() {
    let (dir, store, ticket, first) = handoff_fixture();
    store.set_session_manual(first.id, SetSessionManual {
        request_id: RequestId::new(), manual: true,
    }).unwrap();
    agent_reply(&store, &first, &format!("{PUBLICATION_PREPARED_PREFIX}\nInitial work"));
    final_archive(&store, &first);
    let failed = store.prompt_manual_session(first.id, PromptSession {
        request_id: RequestId::new(), prompt: "First follow-up".into(), images: vec![], files: vec![],
    }).unwrap();
    complete(&store, &failed, CommandOutput::Agent { agent: AgentProgress {
        session_id: failed.session_id(), message_id: agent_message_id(failed.id),
        phase: AgentPhase::Failed, summary: releases::CONTINUATION_NOT_SENT.into(),
    }});
    let body = PromptSession {
        request_id: RequestId::new(), prompt: "los".into(), images: vec![], files: vec![],
    };
    let queued = store.prompt_manual_session(first.id, body.clone())
        .unwrap_or_else(|error|panic!("Prompt rejected: {error:?}; canonical state: {:?}",store.task_payload(ticket.id).unwrap().status));
    store.scheduler_tick().unwrap();
    assert_eq!(store.snapshot().unwrap().deferred_manual_turns[0].id, queued.id);
    assert!(store.pending(first.runner_id).unwrap().is_empty());
    drop(store);
    let store = Store::open_test(&dir.path().join("db")).unwrap();
    final_archive(&store, &failed); // The Runner repairs the durable, explicitly empty archive.
    for _ in 0..2 { store.scheduler_tick().unwrap(); }
    assert!(store.snapshot().unwrap().deferred_manual_turns.is_empty());
    let pending = store.pending(first.runner_id).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, queued.id);
    assert_eq!(pending[0].agent_spec.as_ref().unwrap().prompt, "los");
    assert_eq!(pending[0].session_root(), first.id);
    assert_eq!(pending[0].stream_id, first.stream_id);
    assert_eq!(store.task_payload(ticket.id).unwrap().execution_command, Some(queued.id));
    assert_eq!(store.prompt_manual_session(first.id, body).unwrap().id, queued.id);
}

#[test]
fn manual_session_preserves_the_intent_and_only_reviews_after_handoff() {
    for (changed, decision_only, fail_initial) in [(true, false, false), (false, false, false), (true, true, false), (false, false, true)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let project = s.create_project(CreateProject {
            logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
            name: "Manual session".into(), repository: "factory:managed".into(), base_branch: "main".into(),
        }).unwrap();
        s.set_session_limit(project.id, SetSessionLimit {
            request_id: RequestId::new(), expected_revision: project.revision, max_sessions: 1,
        }).unwrap();
        configure_models(&s);
        let intent = s.create_ticket(CreateTicket {
            request_id: RequestId::new(), project_id: project.id, title: "Original request".into(),
            description: "Implement the original proposal".into(), acceptance_criteria: String::new(), priority: 1,
        }).unwrap();
        let runner = RunnerId::new();
        s.autostart_runner(runner).unwrap();
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let first = s.pending(runner).unwrap().pop().unwrap();
        let change_mode = |manual| SetSessionManual { request_id: RequestId::new(), manual };
        let prompt = || PromptSession { request_id: RequestId::new(),
            prompt: "Revised goal: only decide the format".into(), files: vec![], images: vec![] };
        let mut empty = prompt();
        empty.prompt.clear();
        assert!(s.prompt_manual_session(first.id, empty).is_err());
        assert!(s.snapshot().unwrap().manual_sessions.is_empty(), "Rejected prompts must not take over");
        let body = prompt();
        let turn = s.prompt_manual_session(first.id, body.clone()).unwrap();
        let db=factoryd::database::Connection::open_test(&path).unwrap();
        let (receipt_kind,waiting):(String,bool)=db.query_row(
            "SELECT r.history_kind,h.waiting_for_previous_value FROM requests r
             JOIN history_manual_prompt_receipt h ON h.request_id=r.id WHERE r.id=$1",
            [body.request_id.to_string()],|r|Ok((r.get(0)?,r.get(1)?))).unwrap();
        assert_eq!(receipt_kind,"ManualPromptReceipt");
        assert!(waiting,"the real prompt API must retain its deferred receipt discriminator");
        assert_eq!(s.prompt_manual_session(first.id,body.clone()).unwrap(),turn);
        assert_eq!(s.snapshot().unwrap().manual_sessions, [first.id]);
        assert_eq!(s.snapshot().unwrap().deferred_manual_turns[0].id, turn.id);
        assert_eq!(s.task_payload(intent.id).unwrap().execution_command, Some(first.id));
        assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::ImplementationStarting);
        assert!(s.set_session_manual(first.id, change_mode(false)).is_err());
        assert!(s.prompt_manual_session(first.id, prompt()).is_err());
        assert!(s.prompt_session(first.id, prompt()).is_err(), "Legacy clients cannot queue an Intent into a held session");
        assert_eq!(s.pending(runner).unwrap().iter().map(|c| c.id).collect::<Vec<_>>(), [first.id]);
        s.acknowledge(runner, first.id, AckCommand {
            request_id: RequestId::new(), ownership_epoch: first.ownership_epoch,
        }).unwrap();
        s.observe_agent(runner, first.id, ObserveAgent {
            ownership_epoch: first.ownership_epoch,
            progress: AgentProgress { session_id: first.session_id(), message_id: agent_message_id(first.id),
                phase: AgentPhase::Running, summary: "OpenCode execution active".into() },
        }).unwrap();
        assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::InProgress);
        assert!(matches!(s.queue_session_prompt(first.id, prompt(), &[runner]),
            Err(factoryd::store::StoreError::WorkConflict)), "Native queue must not overtake the deferred takeover prompt");
        if fail_initial {
            complete(&s, &first, CommandOutput::Agent { agent: AgentProgress {
                session_id: first.session_id(), message_id: agent_message_id(first.id),
                phase: AgentPhase::Failed, summary: "OpenCode failed before finishing".into(),
            }});
            s.scheduler_tick().unwrap();
            let snapshot = s.snapshot().unwrap();
            assert!(s.pending(runner).unwrap().is_empty());
            assert_eq!(snapshot.deferred_manual_turns[0].state, CommandState::Failed);
            assert_eq!(snapshot.tickets[0].status, TicketState::RecoveryQueued);
            assert!(snapshot.intent_problems.iter().any(|p| p.ticket_id == intent.id
                && p.reason.contains("Jetzt implementieren")));
            assert_eq!(s.run_intent_action(intent.id, RunIntentAction {
                request_id: RequestId::new(), expected_revision: snapshot.tickets[0].revision,
                action: IntentAction::Implement,
            }, None).unwrap().status, TicketState::ImplementationQueued);
            continue;
        }
        agent_reply(&s, &first, &format!("{PUBLICATION_PREPARED_PREFIX}\nOriginal work"));
        s.scheduler_tick().unwrap();
        assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::ImplementationStarting);
        assert!(s.pending(runner).unwrap().is_empty(), "A result alone must not start the chat turn");
        assert!(s.run_intent_action(intent.id, RunIntentAction {
            request_id: RequestId::new(), expected_revision: s.task_payload(intent.id).unwrap().revision,
            action: IntentAction::Validate,
        }, None).is_err(), "Review must not bypass a queued chat turn");

        drop(s);
        let s = Store::open_test(&path).unwrap();
        assert_eq!(s.snapshot().unwrap().manual_sessions, [first.id]);
        assert_eq!(s.prompt_manual_session(first.id, body).unwrap(), turn);
        assert_eq!(s.snapshot().unwrap().deferred_manual_turns[0].id, turn.id);
        final_archive(&s, &first);
        s.scheduler_tick().unwrap();
        assert!(s.snapshot().unwrap().deferred_manual_turns.is_empty());
        assert_eq!(s.pending(runner).unwrap().iter().map(|c| c.id).collect::<Vec<_>>(), [turn.id]);
        assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::ImplementationStarting);
        assert_eq!(turn.session_root(), first.id);
        assert_eq!(turn.stream_id, first.stream_id);
        let spec = turn.agent_spec.as_ref().unwrap();
        assert!(spec.manual_turn && spec.defer_publication);
        assert_eq!(spec.prompt, "Revised goal: only decide the format");
        let report = if changed {
            format!("{PUBLICATION_PREPARED_PREFIX}\nGit diff: +Format decision")
        } else {
            format!("{PUBLICATION_PREPARED_PREFIX}\n{NO_GIT_CHANGES_MARKER}\nFormat decided in conversation.")
        };
        agent_reply(&s, &turn, &report);
        final_archive(&s, &turn);
        s.scheduler_tick().unwrap();
        let snapshot = s.snapshot().unwrap();
        assert_eq!(snapshot.tickets.len(), 1);
        assert_eq!(snapshot.tickets[0].id, intent.id);
        assert_eq!(snapshot.tickets[0].description, intent.description);
        assert_eq!(snapshot.tickets[0].status, TicketState::ManualHeld);
        assert!(s.pending(runner).unwrap().is_empty());

        assert!(!s.set_session_manual(first.id, change_mode(false)).unwrap());
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let review = s.pending(runner).unwrap().pop().unwrap();
        let spec = review.agent_spec.as_ref().unwrap();
        assert_eq!(spec.role, "reviewer");
        assert!(spec.prompt.contains("Revised goal: only decide the format"));
        assert!(spec.prompt.contains(&report.lines().last().unwrap()));
        assert!(s.prompt_manual_session(first.id, prompt()).is_err());
        assert!(s.restart_implementation_with_prompt(intent.id, prompt()).is_err());
        let decision = if decision_only {
            r#"{"action":"approve_decision","no_change_reason":"The requested format decision is complete; do not publish the earlier snapshot."}"#
        } else {
            r#"{"action":"approve","no_change_reason":"Format selected as requested."}"#
        };
        agent_reply(&s, &review, decision);
        s.scheduler_tick().unwrap();
        if decision_only {
            assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::WaitingAcceptance);
            s.merger_tick().unwrap();
            assert!(s.pending(runner).unwrap().iter().all(|command|
                command.agent_spec.as_ref().is_none_or(|spec| spec.role != MERGER_ROLE)));
            let accepted = s.run_intent_action(intent.id, RunIntentAction {
                request_id: RequestId::new(), expected_revision: s.task_payload(intent.id).unwrap().revision,
                action: IntentAction::Accept,
            }, None).unwrap();
            assert_eq!(accepted.status, TicketState::Accepted);
            let file = PromptFile::from_bytes("format.txt".into(), b"Use TSV").unwrap();
            let followup = PromptSession { request_id: RequestId::new(), prompt: "Implement TSV now".into(),
                files: vec![file.clone()], images: vec![] };
            let policy = s.scheduler_policy(project.id).unwrap().unwrap();
            let disabled = s.set_scheduler(project.id, SetScheduler {
                request_id: RequestId::new(), expected_revision: policy.revision,
                enabled: false, runner_ids: policy.runner_ids.clone(), max_parallel: policy.max_parallel,
            }).unwrap();
            assert!(!disabled.enabled);
            let queued = s.restart_implementation_with_prompt(intent.id, followup.clone()).unwrap();
            assert_eq!(queued.status, TicketState::ImplementationQueued);
            assert_eq!(queued.id, intent.id);
            assert_eq!(queued.execution_command, None);
            assert_eq!(s.restart_implementation_with_prompt(intent.id, followup.clone()).unwrap().revision, queued.revision);
            let active = s.scheduler_policy(project.id).unwrap().unwrap();
            assert!(active.enabled);
            assert_eq!(active.revision, Revision(disabled.revision.0 + 1));
            assert_eq!(active.runner_ids, policy.runner_ids);
            assert_eq!(active.max_parallel, policy.max_parallel);
            s.scheduler_tick().unwrap();
            let prepared = s.pending(runner).unwrap().into_iter().find(|c| c.kind == CommandKind::PrepareWorkspace).unwrap();
            assert_ne!(prepared.stream_id, first.stream_id);
            prepare(&s, &prepared);
            s.scheduler_tick().unwrap();
            let next = s.pending(runner).unwrap().into_iter().find(is_implementer).unwrap();
            let spec = next.agent_spec.unwrap();
            assert!(!spec.discussion && !spec.read_only);
            assert!(spec.prompt.contains(followup.prompt.as_str()));
            assert_eq!(spec.user_prompt.as_deref(), Some(followup.prompt.as_str()));
            assert_eq!(spec.files, vec![file]);
            assert_eq!(s.snapshot().unwrap().tickets.len(), 1);
            continue;
        }
        if changed {
            let merger = s.pending(runner).unwrap().pop().unwrap();
            assert_eq!(merger.agent_spec.as_ref().unwrap().prompt, format!("{DIRECT_MERGE_PREFIX}{}", turn.id));
            assert!(s.set_session_manual(first.id, change_mode(true)).is_err());
            agent_reply(&s, &merger, &format!("{PUBLICATION_BLOCKED_PREFIX}\n{LOCAL_PUBLICATION_OVERLAP}"));
            s.merger_tick().unwrap();
            let retry = s.pending(runner).unwrap().into_iter().find(is_merger_recovery).unwrap();
            assert!(retry.agent_spec.as_ref().unwrap().prompt.contains("Previous publication diagnostic"));
            agent_reply(&s, &retry, &format!("{PUBLICATION_BLOCKED_PREFIX}\n{LOCAL_PUBLICATION_OVERLAP}"));
            s.merger_tick().unwrap();
            let pending = s.pending(runner).unwrap();
            assert!(!pending.iter().any(is_merger_recovery), "Retry must respect backoff: {pending:?}");
            assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::IntegrationRetry);
            factoryd::database::Connection::open_test(&path).unwrap()
                .execute("UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1",
                    [intent.id.to_string()]).unwrap();
            s.merger_tick().unwrap();
            let merger = s.pending(runner).unwrap().into_iter().find(is_merger_recovery).unwrap();
            assert_ne!(merger.id, retry.id);
            agent_reply(&s, &merger, &format!("{PUBLICATION_CONFIRMED_PREFIX}\nPublished"));
            confirm_test_main_receipt(&s,&path,intent.id,project.id,turn.id,runner);
            let waiting=s.task_payload(intent.id).unwrap();
            let accepted=s.run_intent_action(intent.id,RunIntentAction {
                request_id:RequestId::new(),expected_revision:waiting.revision,action:IntentAction::Accept,
            },None).unwrap();
            assert_eq!(accepted.status,TicketState::Accepted);
            assert_eq!(accepted.execution_command,waiting.execution_command);
            let file = PromptFile::from_bytes("notes.txt".into(), b"Prior format options").unwrap();
            let prompt = PromptSession { request_id: RequestId::new(), prompt: "Could we also support TSV?".into(),
                files: vec![file.clone()], images: vec![] };
            let reopened = s.reopen_discussion_with_prompt(intent.id, prompt.clone()).unwrap();
            assert_eq!(reopened.routing_note, DISCUSSION_OPEN_NOTE);
            assert_eq!(reopened.status, TicketState::DiscussionQueued);
            s.scheduler_tick().unwrap();
            let prepare_command = s.pending(runner).unwrap().into_iter()
                .find(|c| c.kind == CommandKind::PrepareWorkspace).unwrap();
            assert_ne!(prepare_command.stream_id, first.stream_id);
            prepare(&s, &prepare_command);
            s.scheduler_tick().unwrap();
            let discussion = s.pending(runner).unwrap().into_iter()
                .find(|c| c.agent_spec.as_ref().is_some_and(|spec| spec.discussion)).unwrap();
            let spec = discussion.agent_spec.unwrap();
            assert!(spec.discussion && spec.read_only && !spec.defer_publication);
            assert!(spec.prompt.contains("Revised goal: only decide the format"));
            assert!(spec.prompt.ends_with(&prompt.prompt));
            assert_eq!(spec.user_prompt.as_deref(), Some(prompt.prompt.as_str()));
            assert_eq!(spec.files, vec![file]);
            assert_eq!(s.snapshot().unwrap().tickets.len(), 1);
        } else {
            assert!(!s.pending(runner).unwrap().iter().any(|cmd| cmd.agent_spec.as_ref()
                .is_some_and(|spec| spec.role == MERGER_ROLE)));
            assert_eq!(s.snapshot().unwrap().tickets[0].status, TicketState::WaitingAcceptance);
        }
    }
}

#[test]
fn deleting_an_intent_with_an_open_question_hides_it_and_persists_the_stop_request() {
    check_stop_with_open_question(false);
}

#[test]
fn cancelling_an_intent_with_an_open_question_keeps_it_in_the_archive() {
    check_stop_with_open_question(true);
}

fn check_stop_with_open_question(keep_intent: bool) {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("db");
    let s = Store::open_test(&db).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Delete active".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let intent = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Work".into(),
        description: "Wait for input".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let run = s.pending(runner).unwrap().pop().unwrap();
    s.acknowledge(runner, run.id, AckCommand {
        request_id: RequestId::new(), ownership_epoch: run.ownership_epoch,
    }).unwrap();
    let snapshot = || QuestionSnapshot { ownership_epoch: run.ownership_epoch, questions: vec![ExternalQuestion {
        external_id: "request_form".into(), kind: QuestionKind::Form,
        payload: serde_json::json!({"id":"request_form","sessionID":run.session_id(),"title":"Continue?",
            "fields":[{"key":"answer","type":"string","required":true}]}),
    }] };
    let question = s.sync_questions(runner, run.id, snapshot()).unwrap().pop().unwrap();
    let request = RequestId::new();
    let revision = s.task_payload(intent.id).unwrap().revision;
    let stop = |s: &Store| if keep_intent {
        s.update_ticket(intent.id, UpdateTicket { request_id: request, expected_revision: revision,
            title: None, description: None, acceptance_criteria: None, priority: None, status: Some(TicketState::Cancelled) })
    } else { s.delete_task(intent.id, DeleteTask { request_id: request }) };
    assert_eq!(stop(&s).unwrap().status, TicketState::Cancelled);
    drop(s);
    let s = Store::open_test(&db).unwrap();
    assert_eq!(stop(&s).unwrap().status, TicketState::Cancelled);
    assert_eq!(s.task_payload(intent.id).is_ok(), keep_intent);
    assert!(s.sync_questions(runner, run.id, snapshot()).unwrap().is_empty());
    assert!(s.answer_question(question.id, AnswerQuestion {
        request_id: RequestId::new(), legacy_revision: None, answer: serde_json::json!({"answer":"yes"}),
    }).is_err());
    let control = s.runner_control(runner, run.id, run.ownership_epoch).unwrap().unwrap();
    assert_eq!(control.state, PauseState::Requested);
    assert_eq!(control.command_id, Some(run.id));
    assert_eq!(s.command_payload(run.id).unwrap().state, CommandState::Accepted,
        "Deleting must not fabricate proof that the runner stopped");
}

#[test]
fn failed_review_snapshot_resumes_validation_without_reimplementation_or_publication() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("factory.state");
    let s = Store::open_test(&path).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Snapshot recovery".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let intent = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Work".into(),
        description: "Implement a change".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let run = s.pending(runner).unwrap().pop().unwrap();
    assert!(run.agent_spec.as_ref().unwrap().defer_publication);
    agent_reply(&s, &run, &format!("{PUBLICATION_BLOCKED_PREFIX}\nSnapshot failed\n\nAgentenergebnis:\nImplemented change"));
    assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::SnapshotRetry);
    let grant_id = RequestId::new();
    assert!(!s.claim_review_snapshot_recovery(runner, run.id, grant_id).unwrap());
    assert!(s.pending_review_snapshot_recoveries(runner).unwrap().is_empty());
    s.merger_tick().unwrap();
    let blocked = s.task_payload(intent.id).unwrap();
    assert_eq!(blocked.status, TicketState::SnapshotRetry);
    assert_eq!(blocked.routing_note, SNAPSHOT_RETRY_NOTE);
    assert!(s.pending_review_snapshot_recoveries(runner).unwrap().is_empty(),
        "Queued recovery still requires a final archive");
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
        for table in ["command_agents","command_repo_skills","command_factory_skills","command_local_mcps",
            "command_mcp_arguments","command_mcp_runners","command_remote_mcps","command_attachments",
            "command_workspaces","command_harness_instructions","command_progress","command_results"] {
            let mut statement = db.prepare("SELECT column_name FROM information_schema.columns
                WHERE table_schema=current_schema() AND table_name=$1 AND column_name<>'command_id'
                ORDER BY ordinal_position").unwrap();
            let columns = statement.query_map([table],|r|r.get::<_,String>(0)).unwrap()
                .collect::<Result<Vec<_>,_>>().unwrap().join(",");
            db.execute(&format!("INSERT INTO {table}(command_id,{columns}) SELECT $1,{columns} FROM {table} WHERE command_id=$2"),
                factoryd::database::params![stale.to_string(),run.id.to_string()]).unwrap();
        }
    }
    s.merger_tick().unwrap();
    assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::SnapshotRetry);
    assert_eq!(s.pending_review_snapshot_recoveries(runner).unwrap(), vec![run.id]);
    assert!(s.pending_publication_recoveries(runner).unwrap().is_empty(),
        "Neither the current unreviewed snapshot nor older results may enter publication recovery");
    assert!(s.pending_review_snapshot_recoveries(RunnerId::new()).unwrap().is_empty());
    db.execute("DELETE FROM commands WHERE rowid BETWEEN -31 AND -1", []).unwrap();
    db.execute("UPDATE tickets SET updated_ms=0 WHERE id=$1",
        [intent.id.to_string()]).unwrap();
    s.merger_tick().unwrap();
    assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::SnapshotRetry);
    assert_eq!(s.pending_review_snapshot_recoveries(runner).unwrap(), vec![run.id],
        "Age must not park a claimable recovery");
    assert!(!s.claim_publication_recovery(runner, run.id, grant_id).unwrap());
    assert!(!s.claim_review_snapshot_recovery(RunnerId::new(), run.id, grant_id).unwrap());
    assert!(s.claim_review_snapshot_recovery(runner, run.id, grant_id).unwrap());
    let recovery_error = "Review-Snapshot fehlgeschlagen: Git add timed out after 5s in /workspace; automatic retry follows";
    s.release_failed_publication_recovery(RunnerId::new(), run.id, grant_id, Some("wrong runner")).unwrap();
    assert!(!s.task_history(intent.id, None).unwrap().entries.iter().any(|e| e.message == "wrong runner"));
    for _ in 0..2 {
        s.release_failed_publication_recovery(runner, run.id, grant_id, Some(recovery_error)).unwrap();
        assert!(s.claim_review_snapshot_recovery(runner, run.id, grant_id).unwrap());
    }
    let history = s.task_history(intent.id, None).unwrap();
    let failures = history.entries.iter().filter(|e| e.message == recovery_error).collect::<Vec<_>>();
    assert_eq!(failures.len(), 1, "Identical retries must not flood intent history");
    assert_eq!(failures[0].command_id, Some(run.id));
    assert_eq!(failures[0].level, factory_protocol::TaskHistoryLevel::Error);
    assert!(s.report_recovered_publication(runner, run.id, ReportRecoveredPublication {
        request_id: RequestId::new(), grant_id, ownership_epoch: run.ownership_epoch,
        base_branch: "main".into(), snapshot_commit: "a".repeat(40), target_commit: "b".repeat(40),
    }).is_err(), "A snapshot grant cannot authorize publication");
    let proof = ReportRecoveredReviewSnapshot {
        request_id: RequestId::new(), grant_id, ownership_epoch: run.ownership_epoch,
        snapshot_commit: "a".repeat(40), unchanged_tree: false,
    };
    s.report_recovered_review_snapshot(runner, run.id, proof.clone()).unwrap();
    s.report_recovered_review_snapshot(runner, run.id, proof).unwrap();
    assert!(s.pending_review_snapshot_recoveries(runner).unwrap().is_empty());
    assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::ValidationQueued);
    assert_eq!(s.task_payload(intent.id).unwrap().execution_command, Some(run.id));
    assert!(s.task_history(intent.id, None).unwrap().entries.iter().any(|entry|
        entry.message == "Review-Snapshot nachträglich gesichert"));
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
    db.execute("UPDATE command_agents SET role=$1,prompt_utf8=$2 WHERE command_id=$3",
        factoryd::database::params![APPROVED_PUBLICATION_ROLE, run.id.to_string().into_bytes(), publication.id.to_string()]).unwrap();
    s.merger_tick().unwrap();
    assert_eq!(s.command_payload(publication.id).unwrap().state, CommandState::Failed);
    db.execute("UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1",
        [intent.id.to_string()]).unwrap();
    s.merger_tick().unwrap();
    let publication = s.pending(runner).unwrap().pop().unwrap();
    assert_eq!(direct_merge_source(&publication), Some(run.id));

    agent_reply(&s, &publication, &format!("{PUBLICATION_BLOCKED_PREFIX}\nTarget checkout temporarily unavailable"));
    db.execute("UPDATE delivery_retries SET next_ms=0", []).unwrap();
    s.merger_tick().unwrap();
    let retry = s.pending(runner).unwrap().pop().unwrap();
    assert_eq!(direct_merge_source(&retry), Some(run.id));
    agent_reply(&s, &retry, &format!("{PUBLICATION_CONFLICT_PREFIX}\nBoth sides changed the same file"));
    assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::IntegrationRetry);
    s.merger_tick().unwrap();
    assert!(s.pending(runner).unwrap().is_empty(), "Retries must respect durable pacing");
    drop(s);
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    db.execute("UPDATE delivery_retries SET next_ms=0", []).unwrap();
    let s = Store::open_test(&path).unwrap();
    s.merger_tick().unwrap();
    s.merger_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let merger = &pending[0];
    assert!(reviewed_merger(merger));
    assert!(merger.agent_spec.as_ref().unwrap().prompt.contains(&format!("refs/yoloforge/merger-targets/{}", merger.id)));
    agent_reply(&s, merger, &format!("{PUBLICATION_BLOCKED_PREFIX}\nTarget changed during resolution"));
    assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::IntegrationRetry);
    db.execute("UPDATE delivery_retries SET next_ms=0", []).unwrap();
    s.merger_tick().unwrap();
    let newer = s.pending(runner).unwrap().pop().unwrap();
    assert!(reviewed_merger(&newer));
    assert_ne!(merger.id, newer.id);
    assert_eq!(newer.agent_spec.as_ref().unwrap().prompt.lines().next(),
        merger.agent_spec.as_ref().unwrap().prompt.lines().next());
    agent_reply(&s, &newer, PUBLICATION_CONFIRMED_PREFIX);
    assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::TargetMainPending);
    assert!(s.snapshot().unwrap().intent_problems.iter().all(|problem|
        problem.ticket_id == intent.id && problem.command_id == newer.id),
         "Old snapshot alerts are resolved; personal checkouts do not create Intent blockers");
    assert_eq!(s.snapshot().unwrap().commands.iter().filter(|c|
        c.kind == CommandKind::RunAgent && c.stream_id == run.stream_id
        && c.agent_spec.as_ref().is_some_and(|a| a.role.is_empty())).count(), 1);
}

#[test]
fn saved_publication_requires_the_current_runner_grant_and_does_not_rerun_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open_test(&dir.path().join("db")).unwrap();
    let runner = RunnerId::new();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None,
        request_id: RequestId::new(), name: "Saved result".into(),
        repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let intent = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Work".into(),
        description: "Verify publication".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let run = s.pending(runner).unwrap().pop().unwrap_or_else(|| {
        panic!("Agent did not queue: {}", s.task_payload(intent.id).unwrap().routing_note)
    });
    agent_reply(&s, &run, &format!("{PUBLICATION_BLOCKED_PREFIX}\nBlocked checkout"));
    // Model a completed local-checkout command without running a runner in this store test.
    let db = factoryd::database::Connection::open_test(dir.path().join("db")).unwrap();
    db.execute("UPDATE projects SET repository='/local/project' WHERE id=$1",
        [project.id.to_string()]).unwrap();
    db.execute("UPDATE command_workspaces SET setup_source='/local/project' WHERE command_id=$1",
        [run.id.to_string()]).unwrap();
    let grant = RequestId::new();
    assert!(!s.claim_publication_recovery(runner, run.id, grant).unwrap(), "Require a final archive");
    final_archive(&s, &run);
    assert!(!s.claim_publication_recovery(RunnerId::new(), run.id, grant).unwrap());
    assert!(!s.claim_publication_recovery(runner, run.id, grant).unwrap(),
        "A pre-review snapshot failure must not authorize publication");
    // The remainder exercises legacy recovery for a command that had
    // already been allowed to publish, rather than a review-first command.
    db.execute("UPDATE command_agents SET defer_publication=false WHERE command_id=$1",
        [run.id.to_string()]).unwrap();
    assert!(!s.claim_publication_recovery(runner, run.id, grant).unwrap(),
        "A scheduled legacy intent must recover through a review, not by publishing an unapproved result");
    db.execute("DELETE FROM scheduler_runs WHERE agent_id=$1", [run.id.to_string()]).unwrap();
    assert!(s.claim_publication_recovery(runner, run.id, grant).unwrap());
    assert!(!s.claim_publication_recovery(runner, run.id, RequestId::new()).unwrap());
    let blocked = s.task_payload(intent.id).unwrap();
    assert!(s.delete_inactive_task(intent.id, DeleteInactiveTask {
        request_id: RequestId::new(), expected_revision: blocked.revision, execution_command: Some(run.id),
    }).is_err());
    let proof = ReportRecoveredPublication {
        request_id: RequestId::new(), grant_id: grant, ownership_epoch: run.ownership_epoch,
        base_branch: "main".into(), snapshot_commit: "b".repeat(40), target_commit: "c".repeat(40),
    };
    let mut wrong = proof.clone();
    wrong.base_branch = "other".into();
    assert!(s.report_recovered_publication(runner, run.id, wrong).is_err());
    s.report_recovered_publication(runner, run.id, proof.clone()).unwrap();
    s.report_recovered_publication(runner, run.id, proof).unwrap();
    let ticket = s.task_payload(intent.id).unwrap();
    assert_eq!(ticket.status, TicketState::TargetMainPending,
        "Publication recovery cannot invent a Factory integration");
    assert_eq!(ticket.execution_command, Some(run.id));
    assert!(!s.claim_publication_recovery(runner, run.id, RequestId::new()).unwrap());
    assert!(s.pending(runner).unwrap().is_empty());
}

#[test]
fn inactive_delete_accepts_unstarted_and_publication_blocked_intents_but_not_active_work() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open_test(&dir.path().join("db")).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Delete inactive".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let create = || s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Work".into(),
        description: "Preserve worktree".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let delete = |ticket: &Ticket| s.delete_inactive_task(ticket.id, DeleteInactiveTask {
        request_id: RequestId::new(), expected_revision: ticket.revision,
        execution_command: ticket.execution_command,
    });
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
    agent_reply(&s, &run, &format!("{PUBLICATION_BLOCKED_PREFIX}\nProject checkout dirty"));
    let blocked = s.task_payload(intent.id).unwrap();
    assert_eq!(blocked.status, TicketState::SnapshotRetry);
    assert_eq!(blocked.routing_note, SNAPSHOT_RETRY_NOTE);
    assert_eq!(delete(&blocked).unwrap().status, TicketState::Cancelled);
    assert!(s.task_payload(intent.id).is_err());
    assert!(command_publication_blocked(&s.command_payload(run.id).unwrap()));
}

#[test]
fn manual_retry_starts_a_fresh_session_without_waiting_for_archive_or_routing() {
    let s = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Retry routing".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let intent = s.save_task(SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, requested_session: None, prompt: "Implement this request".into(), images: vec![],
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    route_new(&s, intent.id);
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let first = s.pending(runner).unwrap().pop().unwrap();
    complete(&s, &first, CommandOutput::Agent { agent: AgentProgress {
        session_id: first.session_id(), message_id: agent_message_id(first.id),
        phase: AgentPhase::Failed, summary: format!("{SESSION_STOPPED_PREFIX}\nNo final response"),
    }});
    let blocked = s.task_payload(intent.id).unwrap();
    let queued = s.retry_task(intent.id, RetryTask {
        request_id: RequestId::new(), expected_revision: blocked.revision, previous_command: first.id,
    }).unwrap();
    assert_eq!(queued.status, TicketState::Backlog);
    assert_eq!(queued.id, intent.id);
    assert_eq!(queued.prompt, intent.prompt);
    assert!(queued.execution_command.is_none() && queued.requested_session.is_none());
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().iter().all(|c|c.agent_spec.as_ref()
        .is_none_or(|a|a.role!="orchestrator")));
    assert!(s.pending(runner).unwrap().iter().any(|c| c.kind == CommandKind::PrepareWorkspace
        && c.stream_id != first.stream_id));
}

#[test]
fn stopped_intent_continues_the_same_session_once_then_allows_manual_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Continue stopped session".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let intent = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Finish the work".into(),
        description: "Keep existing work".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let first = s.pending(runner).unwrap().pop().unwrap();
    let stopped = |s: &Store, cmd: &RunnerCommand| {
        complete(s, cmd, CommandOutput::Agent { agent: AgentProgress {
            session_id: cmd.session_id(), message_id: agent_message_id(cmd.id),
            phase: AgentPhase::Failed, summary: format!("{SESSION_STOPPED_PREFIX}\nNo final response"),
        }});
    };
    stopped(&s, &first);
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().is_empty());
    final_archive(&s, &first);
    drop(s);
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let next = &pending[0];
    assert_eq!(next.session_id(), first.session_id());
    assert_eq!(next.workspace_spec, first.workspace_spec);
    assert_eq!(next.agent_spec.as_ref().unwrap().continuation.as_ref().unwrap().previous_command_id, first.id);
    assert_eq!(s.task_payload(intent.id).unwrap().execution_command, Some(next.id));
    stopped(&s, next);
    final_archive(&s, next);
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert!(pending.iter().all(|command| command.stream_id != first.stream_id));
    assert_eq!(s.task_payload(intent.id).unwrap().execution_command, Some(next.id));
    assert_eq!(s.task_payload(intent.id).unwrap().status, TicketState::RecoveryQueued);
}

#[test]
fn recovery_answer_restarts_diagnosis_but_does_not_authorize_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open_test(&dir.path().join("db")).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Recovery question".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let ticket = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Finish the work".into(),
        description: "Keep existing work".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let failed = s.pending(runner).unwrap().pop().unwrap();
    complete(&s, &failed, CommandOutput::Agent { agent: AgentProgress {
        session_id: failed.session_id(), message_id: agent_message_id(failed.id),
        phase: AgentPhase::Failed, summary: "The destination was not specified".into(),
    }});
    final_archive(&s, &failed);
    s.scheduler_tick().unwrap();
    let diagnosis = s.pending(runner).unwrap().pop().unwrap();
    let diagnosis = if diagnosis.kind == CommandKind::PrepareWorkspace {
        prepare(&s, &diagnosis);
        s.scheduler_tick().unwrap();
        s.pending(runner).unwrap().pop().unwrap()
    } else {
        diagnosis
    };
    assert!(diagnosis.agent_spec.as_ref().unwrap().read_only);
    agent_reply(&s, &diagnosis, r#"{"action":"clarify","question":"Which destination is intended?"}"#);
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().is_empty());
    let [question]: [Question; 1] = s.snapshot().unwrap().questions.try_into().unwrap();
    assert_eq!(s.task_payload(ticket.id).unwrap().status, TicketState::RecoveryNeedsReply);
    s.answer_question(question.id, AnswerQuestion {
        request_id: RequestId::new(), legacy_revision: None,
        answer: serde_json::json!({"response":"Use the existing destination."}),
    }).unwrap();
    s.scheduler_tick().unwrap();
    let reassessment = s.pending(runner).unwrap().pop().unwrap();
    let spec = reassessment.agent_spec.as_ref().unwrap();
    assert!(spec.read_only && spec.prompt.contains("Use the existing destination."));
    agent_reply(&s, &reassessment, r#"{"action":"continue","reason":"The user supplied the destination"}"#);
    s.scheduler_tick().unwrap();
    assert!(s.pending(runner).unwrap().is_empty());
    assert_eq!(s.task_payload(ticket.id).unwrap().execution_command, Some(failed.id));
}

#[test]
fn legacy_checkout_block_resumes_review_after_restart_without_reimplementing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Existing project".into(), repository: "/source/project".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let ticket = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Existing change".into(),
        description: "Existing change".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let implementation = s.pending(runner).unwrap().pop().unwrap();
    factoryd::database::Connection::open_test(&path).unwrap().execute(
        "UPDATE command_agents SET defer_publication=false WHERE command_id=$1",
        [implementation.id.to_string()],
    ).unwrap();
    agent_reply(&s, &implementation, &format!("{PUBLICATION_BLOCKED_PREFIX}\nErgebnis im Arbeitsbereich erhalten. Automatische Übernahme blockiert: Lokale Änderungen überschneiden sich mit dem Ergebnis; die Übernahme bleibt vorbereitet, nichts wurde überschrieben.\n\nAgentenergebnis:\nExisting result"));
    final_archive(&s, &implementation);
    drop(s);

    let s = Store::open_test(&path).unwrap();
    let current = || s.snapshot().unwrap().tickets.into_iter().find(|t| t.id == ticket.id).unwrap();
    assert_eq!(current().status, TicketState::RecoveryQueued);
    assert!(!s.claim_publication_recovery(runner, implementation.id, RequestId::new()).unwrap());
    s.scheduler_tick().unwrap();
    assert_eq!(current().status, TicketState::ValidationQueued);
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    approve_review(&s, runner);
    let [publication]: [RunnerCommand; 1] = s.pending(runner).unwrap().try_into().unwrap();
    let agent = publication.agent_spec.as_ref().unwrap();
    assert_eq!(agent.role, MERGER_ROLE);
    assert_eq!(agent.prompt, format!("{DIRECT_MERGE_PREFIX}{}", implementation.id));
    agent_reply(&s, &publication, PUBLICATION_CONFIRMED_PREFIX);
    assert_eq!(current().status, TicketState::TargetMainPending);
}

#[test]
fn unchanged_implementation_requires_a_justified_approval_or_an_actionable_blocker() {
    for read_only in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let project = s.create_project(CreateProject {
            logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
            name: "Validation".into(), repository: "factory:managed".into(), base_branch: "main".into(),
        }).unwrap();
        configure_models(&s);
        let (request, report) = if read_only {
            ("Analyze the Overview without editing it", "The Overview mixes the queue and execution statuses across six columns.")
        } else {
            ("Reduce the Overview to four columns", "I would reduce the Overview to four columns. I did not change anything.")
        };
        let intent = s.create_ticket(CreateTicket {
            request_id: RequestId::new(), project_id: project.id, title: request.into(),
            description: request.into(), acceptance_criteria: String::new(), priority: 1,
        }).unwrap();
        let runner = RunnerId::new();
        s.autostart_runner(runner).unwrap();
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let implementation = s.pending(runner).unwrap().pop().unwrap();
        assert!(implementation.agent_spec.as_ref().unwrap().prompt.contains("call the question tool"));
        agent_reply(&s, &implementation, &format!("{PUBLICATION_PREPARED_PREFIX}\n{NO_GIT_CHANGES_MARKER}\n\nAgentenergebnis:\n{report}"));
        s.scheduler_tick().unwrap();
        prepare(&s, &s.pending(runner).unwrap()[0]);
        s.scheduler_tick().unwrap();
        let reviewer = s.pending(runner).unwrap().pop().unwrap();
        assert!(reviewer.agent_spec.as_ref().unwrap().prompt.contains("a proposal"));
        agent_reply(&s, &reviewer, r#"{"action":"approve"}"#);
        s.scheduler_tick().unwrap();
        let current = || s.snapshot().unwrap().tickets.into_iter().find(|t| t.id == intent.id).unwrap();
        assert_eq!(current().status, TicketState::ValidationQueued);
        assert!(s.pending(runner).unwrap().is_empty(), "No Merger without a justified approval");
        factoryd::database::Connection::open_test(&path).unwrap().execute(
            "UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1 AND step='review'", [intent.id.to_string()],
        ).unwrap();
        s.scheduler_tick().unwrap();
        let reviewer = s.pending(runner).unwrap().pop().unwrap();
        if read_only {
            agent_reply(&s, &reviewer, r#"{"action":"approve","no_change_reason":"The report identifies how the six Overview columns mix queue and execution statuses; the request was analysis only."}"#);
            s.scheduler_tick().unwrap();
            assert_eq!(current().status, TicketState::WaitingAcceptance);
            assert!(current().state_changed_unix_ms>0);
            assert!(s.pending(runner).unwrap().is_empty(),"No publication or invented main receipt for a justified no-change result");
        } else {
            agent_reply(&s, &reviewer, r#"{"action":"rework","problem":"The requested four-column Overview was not implemented.","evidence":"The Implementer explicitly reports that nothing was changed and only proposes the reduction.","followup":"Implement the requested four-column Overview instead of only describing a proposal."}"#);
            s.scheduler_tick().unwrap();
            s.scheduler_tick().unwrap();
            assert!(matches!(current().status, TicketState::ReworkQueued | TicketState::ImplementationStarting | TicketState::InProgress));
            assert!(s.desktop_snapshot().unwrap().intent_problems.is_empty());
        }
    }
}

#[test]
fn reviewer_requeues_the_same_intent_and_session_ahead_of_new_work() {
    reviewer_requeues_remaining_work(false);
}

#[test]
fn interrupted_snapshot_resumes_before_review_on_the_same_worktree() {
    reviewer_requeues_remaining_work(true);
}

fn reviewer_requeues_remaining_work(interrupted: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Validation".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    s.set_session_limit(project.id, SetSessionLimit {
        request_id: RequestId::new(), expected_revision: project.revision, max_sessions: 1,
    }).unwrap();
    configure_models(&s);
    let create = |s: &Store, text: &str, priority| s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: text.into(),
        description: text.into(), acceptance_criteria: String::new(), priority,
    }).unwrap();
    let intent = create(&s, "Implement all three steps", 1);
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let first = s.pending(runner).unwrap().pop().unwrap();
    assert!(first.agent_spec.as_ref().unwrap().defer_publication);
    let sample = |s: &Store, command: &RunnerCommand, revision, text: &str| {
        s.report_excerpt(command.runner_id, command.id, ReportExcerpt {
            ownership_epoch: command.ownership_epoch,
            excerpt: SessionExcerpt {
                session_title: None, session_id: command.session_id(), revision: Revision(revision),
                captured_unix_ms: revision, older_omitted: false, messages: vec![], activity: Some(text.into()),
            },
        }).unwrap();
    };
    let evidence = if interrupted { SESSION_STOPPED_PREFIX } else { NO_GIT_CHANGES_MARKER };
    agent_reply(&s, &first, &format!("{PUBLICATION_PREPARED_PREFIX}\n{evidence}\n\nAgentenergebnis:\nI implemented step one."));
    sample(&s, &first, 1, "Implementer response");
    assert_eq!(s.desktop_snapshot().unwrap().intent_session_activity[&intent.id], "Implementer response");
    assert!(s.snapshot().unwrap().intent_session_activity.is_empty());
    let current = |s: &Store, id| s.snapshot().unwrap().tickets.into_iter().find(|t| t.id == id).unwrap();
    if interrupted {
        assert_eq!(current(&s, intent.id).status, TicketState::RecoveryQueued);
        let failed = s.snapshot().unwrap().commands.into_iter().find(|c| c.id == first.id).unwrap();
        assert_eq!(failed.state, CommandState::Failed, "A snapshot must not turn an interruption into success");
        assert!(resumable_interrupted_implementation(&failed));
        s.scheduler_tick().unwrap();
        assert!(!s.pending(runner).unwrap().iter().any(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer")));
        final_archive(&s, &first);
        factoryd::database::Connection::open_test(&path).unwrap().execute(
            "UPDATE commands SET created_ms=1 WHERE id=$1", [first.id.to_string()]).unwrap();
        drop(s);
        let s = Store::open_test(&path).unwrap();
        s.scheduler_tick().unwrap();
        let resumed = s.pending(runner).unwrap().into_iter()
            .find(|c| is_intent_recovery(c)).expect("Automatically continue after restart");
        assert_eq!(resumed.workspace_spec, first.workspace_spec);
        assert_eq!(resumed.session_id(), first.session_id());
        assert_eq!(resumed.agent_spec.as_ref().unwrap().continuation.as_ref().unwrap().previous_command_id, first.id);
        assert_eq!(current(&s, intent.id).execution_command, Some(resumed.id));
        assert!(!implementation_complete(&resumed));
        agent_reply(&s, &resumed, &format!("{PUBLICATION_PREPARED_PREFIX}\nAll steps implemented and tested."));
        assert_eq!(current(&s, intent.id).status, TicketState::ValidationQueued);
        return;
    }
    assert_eq!(current(&s, intent.id).status, TicketState::ValidationQueued);
    let owner = s.snapshot().unwrap().streams.into_iter().find(|w| w.id == first.stream_id).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let review = s.pending(runner).unwrap().pop().unwrap();
    let spec = review.agent_spec.as_ref().unwrap();
    assert_eq!(spec.role, "reviewer");
    assert_eq!(spec.review_of, Some(intent.id));
    assert!(spec.read_only && spec.images.is_empty() && spec.files.is_empty());
    assert!(spec.prompt.contains("Implement all three steps"));
    assert!(spec.prompt.contains("I implemented step one."));
    assert!(spec.prompt.contains("auch bei bereits zuvor fehlgeschlagenen Tests"));
    assert!(spec.prompt.contains("Review policy: evidenced-defects-v1"));
    assert!(spec.prompt.contains("Verlange keine vorsorglichen Prüfungen oder Wiederholungen erfolgreicher Tests"));
    assert!(spec.prompt.contains("Fehlende oder gekürzte Ausschnitte rechtfertigen keine Nacharbeit"));
    assert!(spec.prompt.contains(&format!("\"runner_reports_unchanged_git_tree\":{}", !interrupted)));
    assert!(!spec.prompt.contains("implementer_stopped_without_final_response"),
        "Interrupted executions are recovered before Review, not offered as review evidence");
    assert!(!s.desktop_snapshot().unwrap().intent_session_activity.contains_key(&intent.id));
    agent_reply(&s, &review, r#"{"action":"rework","problem":"Steps two and three are missing.","evidence":"The Implementer reports only step one complete.","followup":"Implement steps two and three."}"#);
    final_archive(&s, &review);
    sample(&s, &review, 1, "Review in progress");
    assert_eq!(s.desktop_snapshot().unwrap().intent_session_activity[&intent.id], "Review in progress");
    sample(&s, &review, 2, "Review update");
    assert_eq!(s.desktop_snapshot().unwrap().intent_session_activity[&intent.id], "Review update");
    s.scheduler_tick().unwrap();
    assert_eq!(current(&s, intent.id).status, TicketState::ReworkQueued);
    assert!(s.pending(runner).unwrap().is_empty(), "Do not resume before the final archive");
    final_archive(&s, &first);
    assert!(s.continue_agent(first.stream_id, ContinueAgent {
        request_id: RequestId::new(), expected_revision: owner.revision,
        previous_command_id: first.id, prompt: "Unrelated work".into(),
    }).is_err(), "Only the queued Reviewer handoff may resume this session");
    let fresh = create(&s, "A high-priority new intent", 3);
    drop(s);
    let s = Store::open_test(&path).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let pending = s.pending(runner).unwrap();
    assert_eq!(pending.len(), 1);
    let rework = &pending[0];
    assert_eq!(rework.stream_id, first.stream_id);
    assert_eq!(rework.workspace_spec, first.workspace_spec);
    assert_eq!(rework.session_id(), first.session_id());
    assert_eq!(rework.agent_spec.as_ref().unwrap().continuation.as_ref().unwrap().previous_command_id, first.id);
    assert!(rework.agent_spec.as_ref().unwrap().prompt.contains("Implement steps two and three."));
    assert!(rework.agent_spec.as_ref().unwrap().prompt.contains("call the question tool"));
    assert_eq!(current(&s, intent.id).execution_command, Some(rework.id));
    assert_eq!(current(&s, fresh.id).execution_command, None);
    assert!(rework.agent_spec.as_ref().unwrap().defer_publication);
    agent_reply(&s, rework, &format!("{PUBLICATION_PREPARED_PREFIX}\nI implemented steps two and three."));
    s.scheduler_tick().unwrap();
    let reviewer = s.pending(runner).unwrap().into_iter().find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer")).unwrap();
    let spec = reviewer.agent_spec.as_ref().unwrap();
    assert_eq!(reviewer.session_id(), review.session_id());
    assert_eq!(spec.continuation.as_ref().unwrap().previous_command_id, review.id);
    assert_eq!(spec.review_source, Some(rework.id));
    assert!(spec.read_only);
    let prompt = &spec.prompt;
    assert!(prompt.contains("I implemented step one.") && prompt.contains("I implemented steps two and three."));
    agent_reply(&s, &reviewer, r#"{"action":"rework","followup":"The visible diff is incomplete. Check the draft preview call sites and repeat the UI tests."}"#);
    final_archive(&s, &reviewer);
    s.scheduler_tick().unwrap();
    let retried = current(&s, intent.id);
    assert_eq!(retried.status, TicketState::ValidationQueued);
    assert_eq!(retried.execution_command, Some(rework.id), "A request merely to check/test must retry only the Reviewer, not the Implementer");
    factoryd::database::Connection::open_test(&path).unwrap().execute(
        "UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1 AND step='review'", [intent.id.to_string()]).unwrap();
    s.scheduler_tick().unwrap();
    let new_review = s.pending(runner).unwrap().into_iter().find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer")).unwrap();
    assert_ne!(new_review.id, reviewer.id);
    assert_eq!(new_review.session_id(), review.session_id());
    assert_eq!(new_review.agent_spec.as_ref().unwrap().continuation.as_ref().unwrap().previous_command_id, reviewer.id);
    assert!(s.snapshot().unwrap().commands.iter().any(|c| c.id == reviewer.id));
    let current_project = s.snapshot().unwrap().projects.into_iter()
        .find(|p| p.id == project.id).unwrap();
    s.update_profile(project.id, UpdateProfile {
        request_id: RequestId::new(),
        expected_revision: current_project.revision,
        profile: ExecutionProfile {
            provider_id: String::new(),
            model_id: String::new(),
            ..current_project.profile
        },
    }).unwrap();
    agent_reply(&s, &new_review, r#"{"action":"approve"}"#);
    s.scheduler_tick().unwrap();
    let publication = s.pending(runner).unwrap().into_iter()
        .find(|c| direct_merge_source(c).is_some()).unwrap();
    assert_eq!(direct_merge_source(&publication), Some(rework.id));
    assert_eq!(publication.workspace_spec, rework.workspace_spec);
    assert_eq!(current(&s, intent.id).status, TicketState::IntegrationQueued);
    agent_reply(&s, &publication, PUBLICATION_CONFIRMED_PREFIX);
    assert_eq!(current(&s, intent.id).status, TicketState::TargetMainPending,
        "A Runner publication alone cannot invent the Factory integration record");
    let history = s.task_history(intent.id, None).unwrap();
    assert!(history.entries.iter().any(|e| e.message.contains("Nacharbeit")));
    assert!(history.entries.iter().any(|e| e.message == "Reviewer hat die Erfüllung anhand des Textes bestätigt"
        && e.command_id == Some(new_review.id)));
    for command in [first.id, rework.id, reviewer.id, new_review.id] {
        assert!(history.entries.iter().any(|e| e.command_id == Some(command)), "Missing {command}");
        assert!(!s.task_history(fresh.id, None).unwrap().entries.iter().any(|e| e.command_id == Some(command)));
    }
}

fn decide(s: &Store, c: &RunnerCommand, text: &str) {
    assert_eq!(c.agent_spec.as_ref().unwrap().role, "orchestrator");
    assert!(c.agent_spec.as_ref().unwrap().read_only);
    complete(
        s,
        c,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: c.session_id(),
                message_id: agent_message_id(c.id),
                phase: AgentPhase::Succeeded,
                summary: text.into(),
            },
        },
    );
}
fn route_new(s: &Store, task: TicketId) {
    for _ in 0..5 {
        s.scheduler_tick().unwrap();
        let snap = s.snapshot().unwrap();
        if snap
            .streams
            .iter()
            .any(|stream| stream.ticket_ids.contains(&task))
        {
            return;
        }
        let pending = || snap.commands.iter().filter(|c| c.state == CommandState::Pending);
        let c = pending().find(|c| snap.streams.iter()
            .any(|s| s.id == c.stream_id && s.goal == "Orchestrator"))
            .or_else(|| pending().next()).unwrap();
        if c.kind == CommandKind::PrepareWorkspace {
            prepare(s, c);
        } else if c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer") {
            agent_reply(s, c, r#"{"action":"approve"}"#);
        } else {
            decide(s, c, r#"{"intent_title":"Independent task"}"#);
        }
    }
    panic!("routing did not assign task");
}

fn approve_review(s: &Store, runner: RunnerId) {
    s.scheduler_tick().unwrap();
    for preparation in s.pending(runner).unwrap().iter().filter(|c|c.kind==CommandKind::PrepareWorkspace) {
        prepare(s,preparation);
    }
    s.scheduler_tick().unwrap();
    let review = s.pending(runner).unwrap().into_iter()
        .find(|c| c.agent_spec.as_ref().is_some_and(|a| a.role == "reviewer")).unwrap();
    agent_reply(s, &review, r#"{"action":"approve"}"#);
    s.scheduler_tick().unwrap();
}

fn finish_publication(s: &Store, runner: RunnerId) {
    if let Some(publication) = s.pending(runner).unwrap().into_iter()
        .find(|c| direct_merge_source(c).is_some())
    {
        agent_reply(s, &publication, PUBLICATION_CONFIRMED_PREFIX);
    }
}

#[test]
fn fresh_git_requests_preserve_the_whole_prompt_without_model_authorized_target_git() {
    for mixed in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("store");
        let store = Store::open_test(&db).unwrap();
        let project = store.create_project(CreateProject {
            key: None, logo: None, runner_mapping: None, request_id: RequestId::new(),
            name: "Release routing".into(), repository: dir.path().join("project").display().to_string(),
            base_branch: "main".into(),
        }).unwrap();
        configure_models(&store);
        let runner = RunnerId::new();
        let original = if mixed { "Implement X, then commit, tag, push" } else { "commit, tag, push" };
        let task = store.save_task(SaveTask {
            request_id: RequestId::new(), id: None, expected_revision: Revision(0),
            project_id: project.id, requested_session: None, prompt: original.into(), images: vec![],
        }).unwrap();
        store.autostart_runner(runner).unwrap();
        route_new(&store, task.id);
        prepare(&store, &store.pending(runner).unwrap()[0]);
        store.scheduler_tick().unwrap();
        let first = store.pending(runner).unwrap().pop().unwrap();
        assert!(is_implementer(&first));
        assert!(first.agent_spec.as_ref().unwrap().prompt.starts_with(original));
        assert!(first.workspace_spec.as_ref().unwrap().target_git.is_none());
        drop(store);
        let store = Store::open_test(&db).unwrap();
        store.scheduler_tick().unwrap();
        let pending = store.pending(runner).unwrap();
        assert_eq!(pending.len(), 1);
        let command = &pending[0];
        assert_eq!(command.intent_key.as_deref(), Some(task.key.as_str()));
        assert_eq!(first.id, command.id);
        assert_eq!(command.kind,CommandKind::RunAgent);
        assert!(command.agent_spec.as_ref().unwrap().prompt.starts_with(original));
        assert!(command.workspace_spec.as_ref().unwrap().target_git.is_none());
        store.require_target_git_support(runner, command.id, 1, false).unwrap();
        assert_eq!(store.snapshot().unwrap().tickets.iter().find(|t| t.id == task.id).unwrap().execution_command, Some(command.id));
    }
}

#[test]
fn committed_intent_wakes_scheduler_and_remapping_moves_future_intents_not_assigned_sessions() {
    use futures_util::FutureExt;
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store.create_project(CreateProject {
        key: None, logo: None, runner_mapping: None, request_id: RequestId::new(),
        name: "Wakeup".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    let old = RunnerId::new();
    let new = RunnerId::new();
    configure_models(&store);
    let wakeup = store.scheduler_wakeup();
    let submission = |prompt: &str| SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, requested_session: None, prompt: prompt.into(), images: vec![],
    };
    store.submit_task(SubmitTask {
        runner_selection: None,
        include_project_knowledge: Some(false),
        grill_me: None,
        task: submission("Draft only"), draft: true, files: vec![], edit_token: None,
    }).unwrap();
    assert!(wakeup.notified().now_or_never().is_some(),
        "Saving a draft wakes the independent title generator, not implementation");
    assert!(store.save_task(submission("")).is_err());
    assert!(wakeup.notified().now_or_never().is_none());
    let task = store.save_task(submission("Route this intent")).unwrap();
    assert!(wakeup.notified().now_or_never().is_some());
    assert!(store.snapshot().unwrap().tickets.iter().any(|ticket| ticket.id == task.id));
    store.autostart_runner(old).unwrap();
    route_new(&store, task.id);
    let prep = store.pending(old).unwrap().into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace).unwrap();
    prepare(&store, &prep);
    let project = store.snapshot().unwrap().projects.into_iter().find(|p| p.id == project.id).unwrap();
    store.update_project(project.id, UpdateProject {
        request_id: RequestId::new(), expected_revision: project.revision,
        runner_mapping: Some(ProjectRunnerMapping::Runner(new)), name: None, key: None,
        repository: None, base_branch: None, logo: None,
    }).unwrap();
    store.scheduler_tick().unwrap();
    let existing=store.task_payload(task.id).unwrap();
    assert!(store.pending(old).unwrap().iter().any(|c|Some(c.id)==existing.execution_command));
    let next=store.save_task(submission("Use the new runner")).unwrap();
    route_new(&store, next.id);
    let prep = store.pending(new).unwrap().into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace).unwrap();
    prepare(&store, &prep);
    store.scheduler_tick().unwrap();
    assert!(store.pending(new).unwrap().iter()
        .any(|c| is_implementer(c) && Some(c.id)==store.task_payload(next.id).unwrap().execution_command));
}

#[test]
fn manual_prompt_reopens_a_normally_closed_worker_only_after_valid_admission() {
    let s = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = s.create_project(CreateProject {
        logo: None, runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Closed worker chat".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&s);
    let intent = s.create_ticket(CreateTicket {
        request_id: RequestId::new(), project_id: project.id, title: "Interview".into(),
        description: "Continue the interview".into(), acceptance_criteria: String::new(), priority: 1,
    }).unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepare(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let first = s.pending(runner).unwrap().pop().unwrap();
    s.set_session_manual(first.id, SetSessionManual {
        request_id: RequestId::new(), manual: true,
    }).unwrap();
    agent_reply(&s, &first, &format!("{PUBLICATION_PREPARED_PREFIX}\nInterview response"));
    final_archive(&s, &first);
    let owner = s.snapshot().unwrap().streams.into_iter().find(|w| w.id == first.stream_id).unwrap();
    s.close_session(first.id, CloseSession {
        request_id: RequestId::new(), expected_stream_revision: owner.revision,
        reason: "The session succeeded.".into(),
    }).unwrap();
    let prompt = |text: &str| PromptSession {
        request_id: RequestId::new(), prompt: text.into(), images: vec![], files: vec![],
    };
    assert!(s.prompt_manual_session(first.id, prompt("")).is_err());
    assert!(s.session_closure(first.id).unwrap().is_some(), "Invalid input must not reopen");
    let body = prompt("Weiter mit dem Interview.");
    let next = s.prompt_manual_session(first.id, body.clone()).unwrap();
    assert_eq!(next.session_root(), first.id);
    assert_eq!(next.stream_id, first.stream_id);
    assert_eq!(s.task_payload(intent.id).unwrap().execution_command, Some(next.id));
    assert!(s.session_closure(first.id).unwrap().is_none());
    assert_eq!(s.prompt_manual_session(first.id, body).unwrap().id, next.id);
}

#[test]
fn published_session_cannot_be_reused_even_after_reopening_it() {
    let store = Store::open_test(std::path::Path::new(":memory:")).unwrap();
    let project = store.create_project(CreateProject {
        logo: None,
        runner_mapping: None, key: None, request_id: RequestId::new(),
        name: "Archived".into(), repository: "factory:managed".into(), base_branch: "main".into(),
    }).unwrap();
    configure_models(&store);
    let runner = RunnerId::new();
    let first = store.save_task(SaveTask {
        request_id: RequestId::new(), id: None, expected_revision: Revision(0),
        project_id: project.id, prompt: "Initial request".into(), images: vec![], requested_session: None,
    }).unwrap();
    configure_models(&store);
    store.autostart_runner(runner).unwrap();
    route_new(&store, first.id);
    let prep = store.pending(runner).unwrap().into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace).unwrap();
    prepare(&store, &prep);
    store.scheduler_tick().unwrap();
    let original = store.pending(runner).unwrap().into_iter()
        .find(|c| c.agent_spec.as_ref().is_some_and(|a| !a.read_only)).unwrap();
    assert!(original.agent_spec.as_ref().unwrap().repo_skills.is_none());
    complete(&store, &original, CommandOutput::Agent { agent: AgentProgress {
        session_id: original.session_id(), message_id: agent_message_id(original.id),
        phase: AgentPhase::Succeeded, summary: format!("{PUBLICATION_PREPARED_PREFIX}\nDone"),
    }});
    store.report_archive(runner, original.id, ReportArchive {
        ownership_epoch: original.ownership_epoch, batch: ArchiveBatch {
            session_id: original.session_id(), revision: 1, captured_unix_ms: 1,
            final_scan_complete: true, messages: vec![],
        },
    }).unwrap();
    approve_review(&store, runner);
    finish_publication(&store, runner);
    let owner = store.snapshot().unwrap().streams.into_iter()
        .find(|w| w.id == original.stream_id).unwrap();
    store.close_session(original.id, CloseSession {
        request_id: RequestId::new(), expected_stream_revision: owner.revision, reason: "Archived".into(),
    }).unwrap();
    store.set_project_skills(project.id, SetProjectSkills {
        request_id: RequestId::new(), expected_revision: Revision(0),
        repo_skills: vec!["new-skill".into()], factory_skills: vec![],
    }).unwrap();
    assert!(store.prompt_session(original.id, PromptSession {
        request_id: RequestId::new(), prompt: "Follow up in this session".into(), images: vec![], files: vec![],
    }).is_err());
    assert!(store.session_closure(original.id).unwrap().is_some());
    let snapshot = store.desktop_snapshot().unwrap();
    assert!(snapshot.commands.iter().all(|c| c.id == original.id || c.session_root() != original.id));
}

#[tokio::test]
async fn direct_session_prompt_remains_pinned_but_new_intent_does_not_wait_for_missing_context() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s
        .create_project(CreateProject {
            logo: None,
            runner_mapping: None,
            key: None,
            request_id: RequestId::new(),
            name: "Fixed".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let runner = RunnerId::new();
    configure_models(&s);
    s.autostart_runner(runner).unwrap();
    let task = |text: &str, session| SaveTask {
        request_id: RequestId::new(),
        id: None,
        expected_revision: Revision(0),
        project_id: p.id,
        prompt: text.into(),
        images: vec![],
        requested_session: session,
    };
    let first = s.save_task(task("Build calculator", None)).unwrap();
    configure_models(&s);
    s.autostart_runner(runner).unwrap();
    route_new(&s, first.id);
    assert!(s.supervisor_policy(p.id).unwrap().is_none(),
        "A new intent no longer requires a routing controller");
    let prep = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    prepare(&s, &prep);
    s.scheduler_tick().unwrap();
    let c = s
        .pending(runner)
        .unwrap()
        .into_iter()
        .find(|c| c.kind == CommandKind::RunAgent)
        .unwrap();
    let direct = PromptSession {
        request_id: RequestId::new(), prompt: format!("Add multiplication\n{}End of follow-up.", "Details: ä, ö, ü.\n".repeat(3_000)), images: vec![],
        files: vec![PromptFile::from_bytes("details.txt".into(), b"Direct session details").unwrap()],
    };
    let follow = post_prompt(&s, &format!("/v1/commands/{}/prompt", c.id), &direct).await;
    assert_eq!(follow.id, first.id);
    assert_eq!(follow.prompt, first.prompt);
    assert_eq!(follow.project_id, p.id);
    assert_eq!(s.prompt_session(c.id, direct.clone()).unwrap().id, follow.id);
    let controller = s.snapshot().unwrap().commands.into_iter().find(|c|
        c.agent_spec.as_ref().is_some_and(|spec| spec.role == "orchestrator")).unwrap();
    assert!(s.prompt_session(controller.id, PromptSession { request_id: RequestId::new(), ..direct.clone() }).is_err());
    assert!(s.prompt_session(CommandId::new(), PromptSession { request_id: RequestId::new(), ..direct.clone() }).is_err());
    s.scheduler_tick().unwrap();
    assert!(s.desktop_snapshot().unwrap().intent_problems.iter().all(|problem| problem.ticket_id != follow.id),
        "Waiting for an active session is not an Intent problem");
    let orphan = s.save_task(task("A formerly fixed follow-up", Some(c.id))).unwrap();
    let missing = CommandId::new();
    let historical = s.create_stream(CreateStream {request_id:RequestId::new(),project_id:p.id,
        runner_id:runner,goal:"Historical missing context".into(),ticket_ids:vec![]}).unwrap();
    {
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        // The referenced command identity is retained by FK; its usable session
        // context may still be absent (for example after historical recovery).
        db.execute("INSERT INTO commands(id,stream_id,runner_id,ownership_epoch,kind,state,created_ms)
            SELECT $1,$3,runner_id,ownership_epoch,'run_agent','failed',created_ms FROM commands WHERE id=$2",
            factoryd::database::params![missing.to_string(),c.id.to_string(),historical.id.to_string()]).unwrap();
        db.execute("UPDATE tickets SET requested_session=$1 WHERE id=$2",
            factoryd::database::params![missing.to_string(), orphan.id.to_string()]).unwrap();
    }
    route_new(&s, orphan.id);
    let problems = s.desktop_snapshot().unwrap().intent_problems;
    assert!(problems.iter().all(|p| p.ticket_id != orphan.id),
        "A missing context reference is not a blocker for a new intent");
    let before = s.task_payload(orphan.id).unwrap();
    assert_eq!(before.requested_session, Some(missing));
    assert_eq!(before.prompt, orphan.prompt);
    let separate = before.execution_command.and_then(|id| s.snapshot().unwrap().commands.into_iter().find(|run| run.id == id)).unwrap();
    assert_eq!(separate.kind, CommandKind::PrepareWorkspace);
    assert_ne!(separate.stream_id, c.stream_id);
    s.delete_task(orphan.id, DeleteTask { request_id: RequestId::new() }).unwrap();
    complete(
        &s,
        &c,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: c.session_id(),
                message_id: agent_message_id(c.id),
                phase: AgentPhase::Succeeded,
                summary: format!("{PUBLICATION_PREPARED_PREFIX}\nCalculator done"),
            },
        },
    );
    s.scheduler_tick().unwrap();
    s.report_archive(
        runner,
        c.id,
        ReportArchive {
            ownership_epoch: 1,
            batch: ArchiveBatch {
                session_id: c.session_id(),
                revision: 1,
                captured_unix_ms: 1,
                final_scan_complete: true,
                messages: vec![],
            },
        },
    )
    .unwrap();
    s.scheduler_tick().unwrap();
    let continuing = s.pending(runner).unwrap().into_iter().find(|run| run.id != c.id && run.session_root() == c.id).unwrap();
    assert_eq!(continuing.stream_id, c.stream_id);
    assert_eq!(continuing.agent_spec.as_ref().unwrap().files, direct.files);
    assert_eq!(s.task_payload(first.id).unwrap().execution_command, Some(continuing.id));
    let automatic = s.save_task(task("Add division", None)).unwrap();
    route_new(&s, automatic.id);
    let automatic_command = s.task_payload(automatic.id).unwrap().execution_command;
    let preparation = s.pending(runner).unwrap().into_iter().find(|c| Some(c.id) == automatic_command).unwrap();
    assert_eq!(preparation.kind, CommandKind::PrepareWorkspace);
    assert_ne!(preparation.stream_id, c.stream_id);
    assert_eq!(s.task_payload(automatic.id).unwrap().execution_command, Some(preparation.id));
    let p = s.snapshot().unwrap().projects[0].clone();
    let limit = SetSessionLimit {
        request_id: RequestId::new(),
        expected_revision: p.revision,
        max_sessions: 3,
    };
    let changed = s.set_session_limit(p.id, limit.clone()).unwrap();
    assert_eq!(changed.max_sessions, 3);
    assert_eq!(
        s.set_session_limit(p.id, limit).unwrap().revision,
        changed.revision
    );
    assert!(s
        .set_session_limit(
            p.id,
            SetSessionLimit {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                max_sessions: 2
            }
        )
        .is_err());
    drop(s);
    let s = Store::open_test(&path).unwrap();
    assert_eq!(s.scheduler_policy(p.id).unwrap().unwrap().max_parallel, 3);
    assert_eq!(s.snapshot().unwrap().projects[0].max_sessions, 3);
}

#[test]
fn independent_title_replies_cannot_wait_discard_or_reassign_an_intent() {
    for answer in [
        r#"{"action":"wait","reason":"Need a related result"}"#,
        r#"{"action":"wait","reason":"Start source missing","question":"Start main or a session?"}"#,
        r#"{"action":"defer","reason":"Unsupported target operation"}"#,
        r#"{"action":"discard","reason":"Repeated text without an intent"}"#,
        r#"{"action":"session","session_id":"00000000-0000-0000-0000-000000000000","reason":"invalid candidate"}"#,
        "not JSON",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open_test(&path).unwrap();
        let p = s
            .create_project(CreateProject {
                logo: None,
                runner_mapping: None,
                key: None,
                request_id: RequestId::new(),
                name: "Waiting".into(),
                repository: "factory:managed".into(),
                base_branch: "main".into(),
            })
            .unwrap();
        let runner = RunnerId::new();
        configure_models(&s);
        s.autostart_runner(runner).unwrap();
        let t = s
            .save_task(SaveTask {
                request_id: RequestId::new(),
                id: None,
                expected_revision: Revision(0),
                project_id: p.id,
                prompt: "Follow up".into(),
                images: vec![],
                requested_session: None,
            })
            .unwrap();
        configure_models(&s);
        s.autostart_runner(runner).unwrap();
        let c = title_request(&s, runner);
        decide(&s, &c, answer);
        s.scheduler_tick().unwrap();
        let db = factoryd::database::Connection::open_test(&path).unwrap();
        assert_waiting_for_title(&s, t.id);
        db.execute("UPDATE task_title_runs SET after_ms=0 WHERE ticket_id=$1",[t.id.to_string()]).unwrap();
        drop(s);
        let s = Store::open_test(&path).unwrap();
        s.scheduler_tick().unwrap();
        let retry=s.pending(runner).unwrap().into_iter().find(|run|run.agent_spec.as_ref()
            .is_some_and(|spec|spec.role=="orchestrator" && spec.read_only)).unwrap();
        assert_ne!(retry.id,c.id);
        decide(&s,&retry,r#"{"intent_title":"Follow up"}"#);
        s.scheduler_tick().unwrap();
        let titled=s.task_payload(t.id).unwrap();
        assert_eq!(titled.intent_title.as_deref(),Some("Follow up"));
        assert_eq!(titled.status, TicketState::ImplementationPreparing);
        assert_eq!(titled.prompt,t.prompt);
        assert!(s.snapshot().unwrap().questions.is_empty());
    }
}

#[test]
fn legacy_missing_folder_failure_gets_one_fenced_replacement_and_scheduler_continues() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s
        .create_project(CreateProject {
            logo: None,
            runner_mapping: None,
            key: None,
            request_id: RequestId::new(),
            name: "Legacy".into(),
            repository: "/new/project".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    s.create_ticket(CreateTicket {
        request_id: RequestId::new(),
        project_id: p.id,
        title: "Build it".into(),
        description: "Legacy task".into(),
        acceptance_criteria: String::new(),
        priority: 1,
    })
    .unwrap();
    let runner = RunnerId::new();
    configure_models(&s);
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    let old = s.snapshot().unwrap().commands[0].clone();
    s.acknowledge(
        runner,
        old.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(runner,old.id,CommandResult{request_id:RequestId::new(),ownership_epoch:1,result:CommandOutput::WorkspaceError{workspace_error:"Repository import failed; check runner Git access. Retry preparation after fixing access; no files deleted".into()}}).unwrap();
    drop(s);
    let db = factoryd::database::Connection::open_test(&path).unwrap();
    // The standalone import supplies the recovery marker for legacy commands.
    db.execute("INSERT INTO local_project_recovery(command_id) VALUES($1)", [old.id.to_string()]).unwrap();
    drop(db);
    let s = Store::open_test(&path).unwrap();
    s.recover_local_projects(RunnerId::new()).unwrap();
    assert_eq!(s.snapshot().unwrap().commands.len(), 1);
    let p = s.snapshot().unwrap().projects[0].clone();
    let p = s
        .pause_project(
            p.id,
            PauseProject {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                paused: true,
            },
        )
        .unwrap();
    s.recover_local_projects(runner).unwrap();
    assert_eq!(s.snapshot().unwrap().commands.len(), 1);
    s.pause_project(
        p.id,
        PauseProject {
            request_id: RequestId::new(),
            expected_revision: p.revision,
            paused: false,
        },
    )
    .unwrap();
    s.recover_local_projects(runner).unwrap();
    s.recover_local_projects(runner).unwrap();
    let commands = s.snapshot().unwrap().commands;
    assert_eq!(commands.len(), 2);
    let new = commands.iter().find(|c| c.id != old.id).unwrap();
    assert_eq!(new.workspace_spec, old.workspace_spec);
    s.acknowledge(
        runner,
        new.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(
        runner,
        new.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: 1,
            result: CommandOutput::Workspace {
                workspace: Workspace {
                    path: "/work/recovered".into(),
                    branch: new.workspace_spec.as_ref().unwrap().branch.clone(),
                    base_commit: "a".repeat(40),
                },
            },
        },
    )
    .unwrap();
    drop(s);
    let s = Store::open_test(&path).unwrap();
    s.recover_local_projects(runner).unwrap();
    s.scheduler_tick().unwrap();
    s.scheduler_tick().unwrap();
    let commands = s.snapshot().unwrap().commands;
    assert_eq!(commands.len(), 3);
    assert_eq!(
        commands
            .iter()
            .filter(|c| c.kind == CommandKind::RunAgent)
            .count(),
        1
    );
    let agent = commands
        .iter()
        .find(|c| c.kind == CommandKind::RunAgent)
        .unwrap();
    s.acknowledge(
        runner,
        agent.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(
        runner,
        agent.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: 1,
            result: CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: agent_session_id(agent.id),
                    message_id: agent_message_id(agent.id),
                    phase: AgentPhase::Succeeded,
                    summary: "Done".into(),
                },
            },
        },
    )
    .unwrap();
    let next = s
        .save_task(SaveTask {
            requested_session: None,
            request_id: RequestId::new(),
            id: None,
            expected_revision: Revision(0),
            project_id: p.id,
            prompt: "Follow-up".into(),
            images: vec![],
        })
        .unwrap();
    s.scheduler_tick().unwrap();
    route_new(&s, next.id);
    assert!(s
        .snapshot()
        .unwrap()
        .streams
        .iter()
        .any(|s| s.ticket_ids.contains(&next.id)));
}

#[test]
fn prompt_images_autostart_pause_restart_and_capability_fencing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s
        .create_project(CreateProject {
            logo: None,
            runner_mapping: None,
            key: None,
            request_id: RequestId::new(),
            name: "Auto".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let image = PromptImage::from_bytes("example.png".into(), b"\x89PNG\r\n\x1a\nfixture").unwrap();
    let b = SaveTask {
        requested_session: None,
        request_id: RequestId::new(),
        id: None,
        expected_revision: Revision(0),
        project_id: p.id,
        prompt: "Implement this exactly\nwith tests".into(),
        images: vec![image.clone()],
    };
    let t = s.save_task(b.clone()).unwrap();
    assert_eq!(s.save_task(b.clone()).unwrap().id, t.id);
    let p = s
        .pause_project(
            p.id,
            PauseProject {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                paused: true,
            },
        )
        .unwrap();
    let runner = RunnerId::new();
    configure_models(&s);
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    assert!(s.snapshot().unwrap().commands.is_empty());
    let p = s
        .snapshot()
        .unwrap()
        .projects
        .into_iter()
        .find(|v| v.id == p.id)
        .unwrap();
    s.pause_project(
        p.id,
        PauseProject {
            request_id: RequestId::new(),
            expected_revision: p.revision,
            paused: false,
        },
    )
    .unwrap();
    s.scheduler_tick().unwrap();
    let c = s.snapshot().unwrap().commands[0].clone();
    let p = s.snapshot().unwrap().projects[0].clone();
    let p = s
        .pause_project(
            p.id,
            PauseProject {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                paused: true,
            },
        )
        .unwrap();
    assert!(s.pending(runner).unwrap().is_empty());
    assert!(s
        .acknowledge(
            runner,
            c.id,
            AckCommand {
                request_id: RequestId::new(),
                ownership_epoch: 1
            }
        )
        .is_err());
    s.pause_project(
        p.id,
        PauseProject {
            request_id: RequestId::new(),
            expected_revision: p.revision,
            paused: false,
        },
    )
    .unwrap();
    s.acknowledge(
        runner,
        c.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(
        runner,
        c.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: 1,
            result: CommandOutput::Workspace {
                workspace: Workspace {
                    path: "/work/auto".into(),
                    branch: c.workspace_spec.unwrap().branch,
                    base_commit: "a".repeat(40),
                },
            },
        },
    )
    .unwrap();
    drop(s);
    let s = Store::open_test(&path).unwrap();
    let title = title_request(&s, runner);
    assert_eq!(title.agent_spec.as_ref().unwrap().images, vec![image.clone()]);
    decide(&s, &title, r#"{"intent_title":"Implement with tests"}"#);
    s.scheduler_tick().unwrap();
    let preparation = s.pending(runner).unwrap().pop().unwrap();
    prepare(&s, &preparation);
    s.scheduler_tick().unwrap();
    let commands = s.snapshot().unwrap().commands;
    let execution=s.task_payload(t.id).unwrap().execution_command.unwrap();
    assert_eq!(commands.iter().filter(|c|c.stream_id != title.stream_id).count(), 2);
    let c = commands.iter().find(|c| c.id == execution).unwrap().clone();
    assert_eq!(
        c.agent_spec.as_ref().unwrap().images,
        vec![image.clone()]
    );
    assert_ne!(title.id,c.id);
    let spec = c.agent_spec.as_ref().unwrap();
    assert!(spec.prompt.starts_with(&b.prompt));
    assert_eq!(spec.images, vec![image]);
    assert!(s.require_image_support(runner, c.id, 1, false).is_err());
    assert!(s.require_image_support(runner, c.id, 1, true).is_ok());
    s.acknowledge(
        runner,
        c.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: 1,
        },
    )
    .unwrap();
    s.complete(
        runner,
        c.id,
        CommandResult {
            request_id: RequestId::new(),
            ownership_epoch: 1,
            result: CommandOutput::Agent {
                agent: AgentProgress {
                    session_id: agent_session_id(c.id),
                    message_id: agent_message_id(c.id),
                    phase: AgentPhase::Succeeded,
                    summary: "result".into(),
                },
            },
        },
    )
    .unwrap();
    let mut next = b.clone();
    next.request_id = RequestId::new();
    next.prompt = "Next task".into();
    let next = s.save_task(next).unwrap();
    s.scheduler_tick().unwrap();
    route_new(&s, next.id);
    assert!(s
        .snapshot()
        .unwrap()
        .streams
        .iter()
        .any(|s| s.ticket_ids.contains(&next.id)));
    let mut edit = b;
    edit.id = Some(t.id);
    edit.request_id = RequestId::new();
    edit.expected_revision = s.snapshot().unwrap().tickets[0].revision;
    assert!(s.save_task(edit).is_err());
}
