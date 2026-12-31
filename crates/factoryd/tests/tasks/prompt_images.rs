#[path = "../support/task_submission.rs"]
mod task_submission_support;
use super::*;
use task_submission_support::task_submission;

#[test]
pub(super) fn prompt_images_autostart_pause_restart_and_capability_fencing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let s = Store::open_test(&path).unwrap();
    let p = s
        .create_project(CreateProject {
            logo: None,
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
    let t = s.submit_task(task_submission(b.clone())).unwrap();
    assert_eq!(s.submit_task(task_submission(b.clone())).unwrap().id, t.id);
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
    assert_eq!(
        title.agent_spec.as_ref().unwrap().images,
        vec![image.clone()]
    );
    decide(&s, &title, r#"{"intent_title":"Implement with tests"}"#);
    s.scheduler_tick().unwrap();
    let preparation = s.pending(runner).unwrap().pop().unwrap();
    prepare(&s, &preparation);
    s.scheduler_tick().unwrap();
    let commands = s.snapshot().unwrap().commands;
    let execution = s.task_payload(t.id).unwrap().execution_command.unwrap();
    assert_eq!(
        commands
            .iter()
            .filter(|c| c.stream_id != title.stream_id)
            .count(),
        2
    );
    let c = commands.iter().find(|c| c.id == execution).unwrap().clone();
    assert_eq!(c.agent_spec.as_ref().unwrap().images, vec![image.clone()]);
    assert_ne!(title.id, c.id);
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
    let next = s.submit_task(task_submission(next)).unwrap();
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
    assert!(s.submit_task(task_submission(edit)).is_err());
}
