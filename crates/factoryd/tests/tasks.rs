use factory_core::*;
use factory_protocol::*;
use factoryd::store::Store;

// Delivery is mocked like Runner command/archive outcomes in this file.
// Seed the exact relational receipt, not a forged public Ticket.status update.
// The main-delivery suite separately tests leases and rejected/stale receipts.
fn confirm_test_main_receipt(
    s: &Store,
    path: &std::path::Path,
    ticket: TicketId,
    project: ProjectId,
    source: CommandId,
    runner: RunnerId,
) {
    let db = factoryd::database::Connection::open_test(path).unwrap();
    // Memorizer reads a verified Git diff, not a publication marker.
    let repo = std::path::PathBuf::from(format!("{}.project-sync", path.display()))
        .join(project.to_string());
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(&repo)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    if !repo.join(".git").exists() {
        git(&["init", "-b", "main"]);
        git(&["commit", "--allow-empty", "-m", "Initial main"]);
    }
    let base = git(&["rev-parse", "HEAD"]);
    let filename = format!("change-{source}");
    std::fs::write(repo.join(&filename), format!("Implemented {source}\n")).unwrap();
    git(&["add", "--", &filename]);
    git(&["commit", "-m", "Integrate test implementation"]);
    let oid = git(&["rev-parse", "HEAD"]);
    db.execute(
        "INSERT INTO runner_identities(id,name) VALUES($1,'test-target')
        ON CONFLICT(id) DO NOTHING",
        [runner.to_string()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO project_main_targets(project_id,runner_id,path,branch,revision)
        VALUES($1,$2,'/test/target-main','main',1)
        ON CONFLICT(project_id) DO NOTHING",
        factoryd::database::params![project.to_string(), runner.to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE project_sync SET head=$1 WHERE project_id=$2",
        factoryd::database::params![oid, project.to_string()],
    )
    .unwrap();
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
    db.execute(
        "UPDATE delivery_retries SET next_ms=0 WHERE ticket_id=$1",
        [ticket.to_string()],
    )
    .unwrap();
    drop(db);
    s.merger_tick().unwrap();
    assert_eq!(
        s.task_payload(ticket).unwrap().status,
        TicketState::TargetMainConfirmed
    );
}

fn handoff_fixture() -> (tempfile::TempDir, Store, Ticket, RunnerCommand) {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open_test(&dir.path().join("db")).unwrap();
    let project = s
        .create_project(CreateProject {
            logo: None,
            key: None,
            request_id: RequestId::new(),
            name: "Tool handoff".into(),
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    configure_models(&s);
    let ticket = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: project.id,
            title: "Implement, then hand over".into(),
            description: "Preserve roles".into(),
            acceptance_criteria: String::new(),
            priority: 1,
        })
        .unwrap();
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
    s.acknowledge(
        command.runner_id,
        command.id,
        AckCommand {
            request_id: RequestId::new(),
            ownership_epoch: command.ownership_epoch,
        },
    )
    .unwrap();
    s.observe_agent(
        command.runner_id,
        command.id,
        ObserveAgent {
            ownership_epoch: command.ownership_epoch,
            progress: AgentProgress {
                session_id: command.session_id(),
                message_id: agent_message_id(command.id),
                phase: AgentPhase::Running,
                summary: "Working".into(),
            },
        },
    )
    .unwrap();
}

fn handoff_question(command: &RunnerCommand, id: &str) -> QuestionSnapshot {
    let tool = format!("call_{id}");
    QuestionSnapshot {
        family: false,
        ownership_epoch: command.ownership_epoch,
        questions: vec![ExternalQuestion {
            kind: QuestionKind::Permission,
            external_id: id.into(),
            payload: serde_json::json!({
                "id":id,"sessionID":command.session_id(),"action":FACTORY_HANDOFF_ACTION,
                "source":{"type":"tool","id":tool,"messageID":agent_message_id(command.id)},
                "resources":[tool],"metadata":{"factory_handoff":{}}
            }),
        }],
    }
}

fn handoff_ack(s: &Store, command: &RunnerCommand, question: &Question) {
    assert_eq!(question.answer.as_ref().unwrap()["decision"], "once");
    s.answer_delivery(
        command.runner_id,
        question.id,
        AnswerDelivery {
            request_id: RequestId::new(),
            ownership_epoch: command.ownership_epoch,
            answer_request: question.answer_request.unwrap(),
            state: QuestionState::Answered,
        },
    )
    .unwrap();
}

// Exercise explicit review actions at their supported decision point. Automatic
// queued reviews intentionally do not offer Validate/Merge in the state contract.
fn blocked_review_fixture(path: &std::path::Path, ticket: TicketId) {
    let db = factoryd::database::Connection::open_test(path).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE tickets SET status='validation_blocked'
        WHERE id=$1 AND status='validation_queued'",
            [ticket.to_string()]
        )
        .unwrap(),
        1
    );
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

fn final_archive(s: &Store, c: &RunnerCommand) {
    s.report_archive(
        c.runner_id,
        c.id,
        ReportArchive {
            ownership_epoch: c.ownership_epoch,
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
}

#[path = "tasks/actions.rs"]
mod actions;
#[path = "tasks/discussions.rs"]
mod discussions;
#[path = "tasks/dispatch.rs"]
mod dispatch;
#[path = "tasks/handoff.rs"]
mod handoff;
#[path = "tasks/manual_sessions.rs"]
mod manual_sessions;
#[path = "tasks/memory.rs"]
mod memory;
#[path = "tasks/preparation.rs"]
mod preparation;
#[path = "tasks/prompt_images.rs"]
mod prompt_images;
#[path = "tasks/questions.rs"]
mod questions;
#[path = "tasks/retries.rs"]
mod retries;
#[path = "tasks/review.rs"]
mod review;
#[path = "tasks/scheduling.rs"]
mod scheduling;
#[path = "tasks/snapshots.rs"]
mod snapshots;
#[path = "tasks/titles.rs"]
mod titles;
use review::approve_review;
use review::decide;
use review::finish_publication;
use review::route_new;
use titles::assert_waiting_for_title;
use titles::title_request;
