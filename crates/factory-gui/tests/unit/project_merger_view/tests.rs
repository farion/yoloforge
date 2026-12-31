use super::*;
#[test]
fn sync_queue_distinguishes_waiting_from_running_and_finished_work() {
    use crate::conversation::TaskStatus;
    let mut job = task(7, CommandId::new());
    job.progress.status = IntegrationStatus::Queued;
    job.progress.working = false;
    assert_eq!(progress_task_status(&job.progress), TaskStatus::Waiting);
    assert_eq!(
        progress_status(&job.progress),
        crate::tr!("Wartet auf Git Merge")
    );
    job.progress.working = true;
    assert_eq!(progress_task_status(&job.progress), TaskStatus::Running);
    for validation in ["queued", "succeeded", "interrupted"] {
        job.progress.status = IntegrationStatus::Proposed;
        job.progress.validation_state = Some(validation.into());
        job.progress.working = false;
        assert_eq!(progress_task_status(&job.progress), TaskStatus::Waiting);
    }
    job.progress.validation_state = Some("running".into());
    job.progress.working = true;
    assert_eq!(progress_task_status(&job.progress), TaskStatus::Running);
    job.progress.blocker = Some("git_failed".into());
    assert_eq!(progress_task_status(&job.progress), TaskStatus::Failed);
    job.progress.status = IntegrationStatus::Integrated;
    assert_eq!(progress_task_status(&job.progress), TaskStatus::Succeeded);
}

#[test]
fn sync_queue_renders_waiting_clock_and_status_in_yellow() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    let mut running = task(7, CommandId::new());
    running.title = None;
    running.source = "desktop/id".into();
    running.source_name = Some("Desktop".into());
    running.progress.status = IntegrationStatus::Proposed;
    running.progress.validation_state = Some("running".into());
    let mut waiting = running.clone();
    waiting.integration = 8;
    waiting.progress.integration = 8;
    waiting.progress.status = IntegrationStatus::Queued;
    waiting.progress.working = false;
    waiting.commands.clear();
    assert_ne!(task_title(&running), task_title(&waiting));
    app.tabs[0].merger_tasks = vec![running, waiting];
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            show_tasks(ui, &mut app, 0, &[]);
        });
    });
    for label in [
        egui_phosphor::regular::CLOCK,
        crate::tr!("Wartet auf Git Merge"),
    ] {
        assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text)
            if text.galley.job.text.contains(label)
            && text.galley.job.sections.iter().all(|section|section.format.color==crate::app::AMBER))),
            "waiting clock and label must be yellow: {label}");
    }
}

#[test]
fn validation_task_titles_name_the_intent_without_claiming_a_repair() {
    let mut job = task(7, CommandId::new());
    job.intent_key = Some("YOLO-123".into());
    for state in ["queued", "running"] {
        job.progress.validation_state = Some(state.into());
        assert_eq!(task_title(&job), "YOLO-123 für die Integration validieren");
    }
    job.intent_key = None;
    assert_eq!(task_title(&job), "Integration #7 validieren");
    assert_eq!(
        fallback_task_title("integration/7", &[]),
        "Integration #7 verarbeiten"
    );
    assert_eq!(
        fallback_task_title("command/test", &[]),
        "Integrator-Auftrag"
    );
    assert_eq!(fallback_task_title("workspace", &[]), "Sync durchführen");
}

#[test]
fn standalone_successful_validation_renders_as_validation_not_sync_repair() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    let run = factory_protocol::project_checks::Run {
        id: RequestId::new(),
        integration: 1232,
        project,
        commit: "a".repeat(40),
        state: "succeeded".into(),
        runner: None,
        started_ms: 10,
        queued_ms: Some(10),
        finished_ms: Some(20),
        exit_code: Some(0),
        log: String::new(),
        engineer: None,
        next_action: String::new(),
    };
    let rows = vec![crate::conversation::TranscriptRow::Factory(
        TimelineStep::Validation(std::sync::Arc::new(run)),
    )];
    assert_eq!(
        fallback_task_title("integration/1232", &rows),
        "Integration #1232 validieren"
    );
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            show_tasks(ui, &mut app, 0, &rows);
        });
    });
    assert!(output
        .shapes
        .iter()
        .any(|shape| matches!(&shape.shape,egui::Shape::Text(text)
        if text.galley.text().contains("Integration #1232 validieren"))));
    assert!(!output
        .shapes
        .iter()
        .any(|shape| matches!(&shape.shape,egui::Shape::Text(text)
        if text.galley.text().contains("Sync reparieren"))));
}

#[test]
fn concise_task_titles_use_server_intent_numbers_and_named_sync_endpoints() {
    let mut job = task(7, CommandId::new());
    job.intent_key = Some("YOLO-123".into());
    job.title = Some("foobar".into());
    assert_eq!(task_title(&job), "YOLO-123 „foobar“ integrieren");
    job.title = None;
    job.intent_key = None;
    job.source = "personal/id".into();
    job.source_name = Some("Laptop".into());
    assert_eq!(task_title(&job), "Sync reparieren · Laptop · #7");
    job.progress.status = IntegrationStatus::Integrated;
    job.source = "desktop/id".into();
    job.source_name = Some("Desktop (Linux)".into());
    assert_eq!(task_title(&job), "Sync durchführen · Desktop (Linux) · #7");
    job.source = "release/id".into();
    job.source_name = None;
    assert_eq!(task_title(&job), "Release-Ergebnis integrieren · #7");
}

#[test]
fn intent_git_pages_finish_without_a_project_tab_and_have_independent_cursors() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    let intent = app.snapshot.as_ref().unwrap().tickets[0].id;
    open(&mut app, project);
    app.tabs[0].merger = false;
    app.tabs[0].intent = Some(intent);
    app.tabs[0].merger_tasks = vec![task(7, CommandId::new())];
    let ctx = app.backend.context().clone();
    ctx.data_mut(|d| {
        d.insert_temp(
            task_cache_id("task-git-loading", project, 7, Some(intent)),
            true,
        );
        d.insert_temp(
            task_cache_id("task-git-next", project, 7, None),
            Some(100u64),
        );
    });
    for sequence in [11, 10, 10] {
        receive_task(
            &mut app,
            project,
            7,
            Some(intent),
            Ok(MergerView {
                git_integration: Some(7),
                git_next_before: Some(sequence),
                git_operations: vec![MergerGitOperation {
                    sequence,
                    batch: None,
                    batch_failed: false,
                    integration: Some(7),
                    started_ms: sequence,
                    finished_ms: sequence,
                    directory: "/factory".into(),
                    arguments: vec!["merge-tree".into()],
                    exit_code: Some(0),
                    spawn_failed: false,
                }],
                ..Default::default()
            }),
        );
    }
    assert_eq!(
        app.tabs[0].merger_git.len(),
        2,
        "older pages append without duplicating invocations"
    );
    assert_eq!(
        ctx.data(|d| d.get_temp::<bool>(task_cache_id(
            "task-git-loading",
            project,
            7,
            Some(intent)
        ))),
        Some(false)
    );
    assert_eq!(
        ctx.data(|d| d.get_temp::<bool>(task_cache_id(
            "task-git-loaded",
            project,
            7,
            Some(intent)
        ))),
        Some(true)
    );
    assert_eq!(
        ctx.data(|d| d.get_temp::<Option<u64>>(task_cache_id(
            "task-git-next",
            project,
            7,
            Some(intent)
        ))),
        Some(Some(10))
    );
    assert_eq!(
        ctx.data(|d| d.get_temp::<Option<u64>>(task_cache_id("task-git-next", project, 7, None))),
        Some(Some(100))
    );
}

#[test]
fn task_git_pages_merge_without_changing_the_global_cursor_or_other_tasks() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    app.tabs[0].merger_git_next = Some(100);
    app.tabs[0].merger_reading = true;
    let git = MergerGitOperation {
        sequence: 11,
        batch: None,
        batch_failed: false,
        integration: Some(7),
        started_ms: 10,
        finished_ms: 11,
        directory: "/factory".into(),
        arguments: vec!["merge-tree".into()],
        exit_code: Some(0),
        spawn_failed: false,
    };
    for _ in 0..2 {
        receive_task(
            &mut app,
            project,
            7,
            None,
            Ok(MergerView {
                git_integration: Some(7),
                git_next_before: Some(11),
                git_operations: vec![git.clone()],
                ..Default::default()
            }),
        );
    }
    assert_eq!(app.tabs[0].merger_git.len(), 1);
    assert_eq!(app.tabs[0].merger_git_next, Some(100));
    assert!(app.tabs[0].merger_reading);
    assert_eq!(
        row_owner(
            &crate::conversation::TranscriptRow::Factory(TimelineStep::Git(
                app.tabs[0].merger_git[0].clone()
            )),
            &[]
        ),
        "integration/7"
    );
}

#[test]
fn intent_timeline_shows_each_command_and_native_agent_reply_without_parent_groups() {
    use crate::conversation::TranscriptRow;
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    app.tabs[0].intent = Some(app.snapshot.as_ref().unwrap().tickets[0].id);
    app.tabs[0].merger_tasks = vec![task(7, command)];
    let git = |sequence, action: &str| {
        TranscriptRow::Factory(TimelineStep::Git(std::sync::Arc::new(MergerGitOperation {
            sequence,
            batch: Some(1),
            batch_failed: false,
            integration: Some(7),
            started_ms: sequence,
            finished_ms: sequence + 1,
            directory: "/factory".into(),
            arguments: vec![action.into()],
            exit_code: Some(0),
            spawn_failed: false,
        })))
    };
    let reply = TranscriptRow::Message(
        command,
        std::sync::Arc::new(factory_core::ArchivedMessage {
            sequence: 1,
            sample_revision: 1,
            captured_unix_ms: 3,
            message: serde_json::json!({"id":"agent-reply","role":"assistant","text":"Native repair reply"}),
        }),
    );
    let rows = vec![
        git(1, "fetch"),
        git(2, "status"),
        reply,
        git(4, "merge-tree"),
    ];
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            show_tasks(ui, &mut app, 0, &rows);
        });
    });
    let text = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => Some((t.pos, t.galley.text().to_owned())),
            _ => None,
        })
        .collect::<Vec<_>>();
    let git = text
        .iter()
        .filter(|(_, t)| t.contains(egui_phosphor::regular::FACTORY))
        .collect::<Vec<_>>();
    assert_eq!(
        git.len(),
        3,
        "each deterministic command is visible, including commands in the same batch"
    );
    for action in ["Git fetch", "Git status", "Git Merge"] {
        assert_eq!(
            text.iter().filter(|(_, t)| t.contains(action)).count(),
            1,
            "each command caption is rendered once"
        );
    }
    assert!(
        git.iter().all(|(pos, _)| (pos.x - git[0].0.x).abs() < 0.1),
        "commands have the same top-level indentation"
    );
    let reply = text
        .iter()
        .find(|(_, t)| t.contains("Native repair reply"))
        .expect("native answer is visible without expanding an agent");
    assert!(
        git[1].0.y < reply.0.y && reply.0.y < git[2].0.y,
        "agent output stays between its commands"
    );
    assert!(!text
        .iter()
        .any(|(_, t)| t.contains("Factory ·") || t.contains("Task 7") || t.contains("OpenCode")));
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new((
            "test-integrator-task",
            project,
            "integration/7"
        ))))
        .is_none());
}

#[test]
fn expanded_git_rows_are_indented_without_a_factory_prompt_marker() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    app.tabs[0].merger_tasks = vec![task(7, CommandId::new())];
    app.tabs[0].merger_tasks[0].intent_key = Some("YOLO-123".into());
    let git = MergerGitOperation {
        sequence: 11,
        batch: None,
        batch_failed: false,
        integration: Some(7),
        started_ms: 10,
        finished_ms: 11,
        directory: "/factory".into(),
        arguments: vec!["merge-tree".into()],
        exit_code: Some(0),
        spawn_failed: false,
    };
    app.tabs[0].merger_git.push(std::sync::Arc::new(git));
    let ctx = app.backend.context().clone();
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(("integrator-task", project, "integration/7")),
            true,
        )
    });
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(("factory-step", (0_u8, "11".to_owned()))),
            true,
        )
    });
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let rows = timeline_steps(&app.tabs[0])
                .into_iter()
                .map(crate::conversation::TranscriptRow::Factory)
                .collect::<Vec<_>>();
            show_tasks(ui, &mut app, 0, &rows);
        });
    });
    let parent = ctx
        .data(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new((
                "test-integrator-task",
                project,
                "integration/7",
            )))
        })
        .unwrap();
    let child = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-header")))
        .unwrap();
    let block = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-block")))
        .unwrap();
    let text = output
        .shapes
        .iter()
        .filter_map(|s| {
            if let egui::Shape::Text(t) = &s.shape {
                Some(t)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let parent_text = text
        .iter()
        .find(|t| t.galley.text().starts_with("- YOLO-123"))
        .unwrap();
    let command = text
        .iter()
        .find(|t| t.galley.text().starts_with("$ git"))
        .unwrap();
    let header = text
        .iter()
        .find(|t| t.galley.text().starts_with("- Factory"))
        .unwrap();
    let glyph = ctx.fonts_mut(|f| {
        f.glyph_width(
            &egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE),
            '+',
        )
    });
    assert!(
        (block.left() - (parent_text.pos.x + 2.0 * glyph)).abs() < 1.0,
        "block starts at the parent's caption"
    );
    assert!(
        (command.pos.x - (header.pos.x + 2.0 * glyph)).abs() < 1.0,
        "command starts at its own caption"
    );
    assert!(child.left() > parent.left() + 40.0);
    assert!(!output
        .shapes
        .iter()
        .any(|shape| matches!(&shape.shape,egui::Shape::Rect(rect)
        if rect.fill==crate::app::PETROL && rect.rect.width()<=6.0)));
}
fn task(id: u64, command: CommandId) -> factory_protocol::project_sync::MergerTask {
    factory_protocol::project_sync::MergerTask {
        integration: id,
        source: "intent/test".into(),
        title: Some(format!("Task {id}")),
        intent_key: None,
        source_name: None,
        commands: vec![command],
        progress: MergerIntegrationProgress {
            integration: id,
            status: IntegrationStatus::Conflict,
            commit: None,
            validation_state: None,
            branch: None,
            target_confirmed: false,
            working: true,
            blocker: None,
            delivery_reason: None,
        },
    }
}

include!("hierarchical_tasks.rs");
include!("integration_timeline.rs");
