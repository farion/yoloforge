#[path = "support/task_submission.rs"]
mod task_submission_support;
use factory_core::*;
use factory_protocol::*;
use factoryd::store::Store;
use task_submission_support::task_submission;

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

fn prepared(s: &Store, c: &RunnerCommand) {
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

fn decision(s: &Store, c: &RunnerCommand, json: &str) {
    complete(
        s,
        c,
        CommandOutput::Agent {
            agent: AgentProgress {
                session_id: c.session_id(),
                message_id: agent_message_id(c.id),
                phase: AgentPhase::Succeeded,
                summary: json.into(),
            },
        },
    );
}

fn fixture(path: &std::path::Path) -> (Store, TicketId, RunnerCommand, RunnerCommand) {
    let s = Store::open_test(path).unwrap();
    let p = s
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Recovery".into(),
            repository: "/repo".into(),
            base_branch: "main".into(),
            key: None,
            logo: None,
        })
        .unwrap();
    s.update_profile(
        p.id,
        UpdateProfile {
            request_id: RequestId::new(),
            expected_revision: p.revision,
            profile: ExecutionProfile {
                provider_id: "openai".into(),
                model_id: "test".into(),
                ..Default::default()
            },
        },
    )
    .unwrap();
    let t = s
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: p.id,
            title: "Original task".into(),
            description: "implement".into(),
            acceptance_criteria: "tests".into(),
            priority: 1,
        })
        .unwrap();
    s.set_scheduler(
        p.id,
        SetScheduler {
            request_id: RequestId::new(),
            expected_revision: Revision(0),
            enabled: true,
            runner_ids: vec![RunnerId::new()],
            max_parallel: 1,
        },
    )
    .unwrap();
    s.scheduler_tick().unwrap();
    let c = s
        .snapshot()
        .unwrap()
        .commands
        .into_iter()
        .find(|c| c.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    complete(
        &s,
        &c,
        CommandOutput::WorkspaceError {
            workspace_error: "Git operation failed; inspect repository/worktree before retrying"
                .into(),
        },
    );
    s.scheduler_tick().unwrap();
    let controller = s
        .snapshot()
        .unwrap()
        .commands
        .into_iter()
        .find(|other| other.id != c.id && other.kind == CommandKind::PrepareWorkspace)
        .unwrap();
    prepared(&s, &controller);
    s.scheduler_tick().unwrap();
    let evaluation = s
        .snapshot()
        .unwrap()
        .commands
        .into_iter()
        .find(|c| {
            c.agent_spec.as_ref().is_some_and(|a| {
                a.role == "orchestrator" && a.prompt.contains("recovery orchestrator")
            })
        })
        .unwrap();
    (s, t.id, c, evaluation)
}

fn failed_git(path: &std::path::Path) -> (Store, Ticket, RunnerCommand) {
    let s = Store::open_test(path).unwrap();
    let p = s
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Git recovery".into(),
            repository: path.with_file_name("project").display().to_string(),
            base_branch: "main".into(),
            key: None,
            logo: None,
        })
        .unwrap();
    s.update_profile(
        p.id,
        UpdateProfile {
            request_id: RequestId::new(),
            expected_revision: p.revision,
            profile: ExecutionProfile {
                provider_id: "openai".into(),
                model_id: "test".into(),
                ..Default::default()
            },
        },
    )
    .unwrap();
    let t = s
        .submit_task(task_submission(SaveTask {
            request_id: RequestId::new(),
            id: None,
            project_id: p.id,
            expected_revision: Revision(0),
            requested_session: None,
            prompt: "commit tag push".into(),
            images: vec![],
        }))
        .unwrap();
    let db = factoryd::database::Connection::open_test(path).unwrap();
    db.execute(
        "UPDATE tickets SET intent_title='Git-Auftrag' WHERE id=$1",
        [t.id.to_string()],
    )
    .unwrap();
    let runner = RunnerId::new();
    s.autostart_runner(runner).unwrap();
    s.scheduler_tick().unwrap();
    prepared(&s, &s.pending(runner).unwrap()[0]);
    s.scheduler_tick().unwrap();
    let work = s.pending(runner).unwrap().pop().unwrap();
    // Retained pre-cutover TargetGit command. Fresh intents no longer ask a
    // routing model to authorize Git operations; recovery must still preserve
    // the already stored plan and owner of historical executions.
    db.execute(
        "DELETE FROM command_agents WHERE command_id=$1",
        [work.id.to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE commands SET kind='target_git' WHERE id=$1",
        [work.id.to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE command_workspaces SET git_present=true,git_resume=false,git_commit=true,
        git_tag_kind='patch',git_push=true WHERE command_id=$1",
        [work.id.to_string()],
    )
    .unwrap();
    let controller = s
        .create_stream(CreateStream {
            request_id: RequestId::new(),
            project_id: p.id,
            runner_id: runner,
            goal: "Recovery controller".into(),
            ticket_ids: vec![],
        })
        .unwrap();
    let prep = s
        .enqueue(
            controller.id,
            EnqueueCommand {
                request_id: RequestId::new(),
                expected_revision: controller.revision,
                kind: CommandKind::PrepareWorkspace,
                prompt: None,
            },
        )
        .unwrap();
    prepared(&s, &prep);
    db.execute(
        "INSERT INTO orchestrators(project_id,stream_id) VALUES($1,$2)",
        factoryd::database::params![p.id.to_string(), controller.id.to_string()],
    )
    .unwrap();
    let git = s.command_payload(work.id).unwrap();
    assert_eq!(git.kind, CommandKind::TargetGit);
    complete(
        &s,
        &git,
        CommandOutput::TargetGit {
            git_succeeded: false,
            git_summary: "Push not confirmed".into(),
        },
    );
    let ticket = s
        .snapshot()
        .unwrap()
        .tickets
        .into_iter()
        .find(|ticket| ticket.id == t.id)
        .unwrap();
    (s, ticket, git)
}

#[path = "workspace_recovery/agent_recovery.rs"]
mod agent_recovery;
#[path = "workspace_recovery/automatic.rs"]
mod automatic;
#[path = "workspace_recovery/manual.rs"]
mod manual;
