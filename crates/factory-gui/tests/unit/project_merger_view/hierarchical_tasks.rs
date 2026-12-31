#[test]
fn hierarchical_tasks_keep_parallel_repairs_and_failed_steps_with_their_owner() {
    use crate::conversation::TranscriptRow;
    let a = CommandId::new();
    let b = CommandId::new();
    let tasks = vec![task(7, a), task(8, b)];
    let message = std::sync::Arc::new(factory_core::ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 20,
        message: serde_json::json!({"id":"answer","role":"assistant","text":"Repair output"}),
    });
    assert_eq!(
        row_owner(&TranscriptRow::Message(a, message.clone()), &tasks),
        "integration/7"
    );
    assert_eq!(
        row_owner(&TranscriptRow::Message(b, message), &tasks),
        "integration/8"
    );
    let run = factory_protocol::project_checks::Run {
        id: RequestId::new(),
        integration: 7,
        project: ProjectId::new(),
        commit: "a".repeat(40),
        state: "failed".into(),
        runner: None,
        started_ms: 15,
        queued_ms: Some(10),
        finished_ms: Some(20),
        exit_code: Some(1),
        log: "validation FAILED".into(),
        engineer: None,
        next_action: "repair_product".into(),
    };
    let failed = TimelineStep::Validation(std::sync::Arc::new(run.clone()));
    assert_eq!(
        failed.completion(),
        (true, true),
        "checked means finished, not successful"
    );
    assert_eq!(
        row_owner(&TranscriptRow::Factory(failed.clone()), &tasks),
        "integration/7"
    );
    let mut repaired = tasks.clone();
    repaired[0].progress.status = IntegrationStatus::Integrated;
    assert_eq!(
        row_owner(&TranscriptRow::Factory(failed.clone()), &repaired),
        "integration/7"
    );
    assert_eq!(
        failed.completion(),
        (true, true),
        "repair must not rewrite a historical failure"
    );
    let mut retry = run;
    retry.id = RequestId::new();
    retry.state = "running".into();
    retry.finished_ms = None;
    assert_eq!(
        TimelineStep::Validation(std::sync::Arc::new(retry)).completion(),
        (false, false)
    );
}

#[test]
fn failed_validation_without_a_repair_does_not_invent_an_agent_handoff() {
    for state in ["failed", "script_error"] {
        let run = factory_protocol::project_checks::Run {
            id: RequestId::new(),
            integration: 7,
            project: ProjectId::new(),
            commit: "a".repeat(40),
            state: state.into(),
            runner: None,
            started_ms: 10,
            queued_ms: Some(10),
            finished_ms: Some(20),
            exit_code: Some(2),
            log: "validation failed".into(),
            engineer: None,
            next_action: "validation_failed".into(),
        };
        let steps = validation_steps(std::iter::once(std::sync::Arc::new(run))).collect::<Vec<_>>();
        assert_eq!(steps.len(), 1);
        assert!(matches!(steps[0], TimelineStep::Validation(_)));
        assert_eq!(
            blocker_label("validation_failed"),
            crate::tr!("Validierung fehlgeschlagen")
        );
    }
}

#[test]
fn hierarchical_task_order_appends_without_sorting_on_completion_or_page_updates() {
    let mut order = Vec::new();
    retain_task_order(
        &mut order,
        ["integration/7", "integration/8"]
            .map(str::to_owned)
            .into_iter(),
    );
    retain_task_order(
        &mut order,
        ["integration/8", "integration/7", "integration/9"]
            .map(str::to_owned)
            .into_iter(),
    );
    retain_task_order(
        &mut order,
        ["integration/1", "integration/8"]
            .map(str::to_owned)
            .into_iter(),
    );
    assert_eq!(
        order,
        [
            "integration/7",
            "integration/8",
            "integration/9",
            "integration/1"
        ]
    );
}

#[test]
fn hierarchical_git_capture_is_one_task_even_across_pages() {
    use crate::conversation::TranscriptRow;
    let git = MergerGitOperation {
        sequence: 11,
        batch: Some(10),
        batch_failed: true,
        integration: None,
        started_ms: 10,
        finished_ms: 11,
        directory: "/factory".into(),
        arguments: vec!["fetch".into()],
        exit_code: Some(0),
        spawn_failed: false,
    };
    let step = TimelineStep::Git(std::sync::Arc::new(git.clone()));
    assert_eq!(
        row_owner(&TranscriptRow::Factory(step.clone()), &[]),
        "git-batch/10"
    );
    assert_eq!(
        step.completion(),
        (true, false),
        "a successful step stays successful when another subprocess failed"
    );
    let mut earlier = git.clone();
    earlier.sequence = 10;
    earlier.exit_code = Some(1);
    assert_eq!(
        row_owner(
            &TranscriptRow::Factory(TimelineStep::Git(std::sync::Arc::new(earlier))),
            &[]
        ),
        "git-batch/10"
    );
    let mut parallel = git;
    parallel.batch = Some(12);
    assert_eq!(
        row_owner(
            &TranscriptRow::Factory(TimelineStep::Git(std::sync::Arc::new(parallel))),
            &[]
        ),
        "git-batch/12"
    );
}

#[test]
fn legacy_git_reads_are_sync_children_not_individual_tasks() {
    use crate::conversation::TranscriptRow;
    for (sequence, operation) in [
        (1, "symbolic-ref"),
        (2, "status"),
        (3, "rev-parse"),
        (4, "fetch"),
    ] {
        let git = MergerGitOperation {
            sequence,
            batch: None,
            batch_failed: false,
            integration: None,
            started_ms: sequence,
            finished_ms: sequence,
            directory: "/factory".into(),
            arguments: vec![operation.into()],
            exit_code: Some(0),
            spawn_failed: false,
        };
        assert_eq!(
            row_owner(
                &TranscriptRow::Factory(TimelineStep::Git(std::sync::Arc::new(git))),
                &[]
            ),
            "sync/legacy"
        );
    }
}

#[test]
fn task_header_uses_transcript_disclosure_and_keeps_result_visible_with_long_titles() {
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.set_width(480.0);
            crate::conversation::task_header(
                ui,
                &"Long title ".repeat(100),
                "Commit abcdef123456",
                crate::app::GREEN,
                false,
            );
        });
    });
    let texts = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(texts.iter().any(|text| text.starts_with("+ Long title")));
    assert!(texts
        .iter()
        .any(|text| text.contains("Commit abcdef123456")));
    assert!(!texts
        .iter()
        .any(|text| text.contains("Ergebnis:")
            || text.contains(egui_phosphor::regular::CHECK_SQUARE)));
}

#[test]
fn hierarchical_task_rows_have_equal_width_and_keep_result_at_the_same_position() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    let root = app.snapshot.as_ref().unwrap().commands[0].id;
    let mut a = task(7, root);
    a.title = Some("A very long task title ".repeat(20));
    let b = task(8, CommandId::new());
    receive(
        &mut app,
        project,
        Ok(MergerView {
            root: Some(root),
            tasks: vec![a.clone(), b.clone()],
            ..Default::default()
        }),
    );
    let ctx = app.backend.context().clone();
    let render = |app: &mut App| {
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(640.0, 480.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show_tasks(ui, app, 0, &[]);
                });
            },
        );
        [7, 8].map(|id| {
            ctx.data(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new((
                    "test-integrator-task",
                    project,
                    format!("integration/{id}"),
                )))
            })
            .unwrap()
        })
    };
    let before = render(&mut app);
    assert_eq!(before[0].width(), before[1].width());
    assert!(
        before[0].height() < 32.0,
        "one transcript line, not a navigation row plus a separate result"
    );
    assert!(before[0].bottom() < before[1].top());
    a.progress.status = IntegrationStatus::Integrated;
    a.title = Some("Completed".into());
    receive(
        &mut app,
        project,
        Ok(MergerView {
            root: Some(root),
            tasks: vec![b, a],
            ..Default::default()
        }),
    );
    let after = render(&mut app);
    assert_eq!(
        before, after,
        "completion does not reorder or resize the parent rows"
    );
    assert!(!ctx
        .data(|d| d.get_temp::<bool>(egui::Id::new(("integrator-task", project, "integration/7"))))
        .unwrap_or_default());
    let pos = after[0].center();
    for pressed in [true, false] {
        let _ = ctx.run(
            egui::RawInput {
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..crate::tests::frame_input(egui::vec2(640.0, 480.0), vec![])
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show_tasks(ui, &mut app, 0, &[]);
                });
            },
        );
    }
    assert!(ctx
        .data(|d| d.get_temp::<bool>(egui::Id::new(("integrator-task", project, "integration/7"))))
        .unwrap_or_default());
}
#[test]
fn validation_steps_have_their_own_identity_and_show_real_script_output() {
    let run = factory_protocol::project_checks::Run {
        id: RequestId::new(),
        integration: 7,
        project: ProjectId::new(),
        commit: "a".repeat(40),
        state: "failed".into(),
        runner: None,
        started_ms: 15,
        queued_ms: Some(10),
        finished_ms: Some(20),
        exit_code: Some(1),
        log: "test unit::actual_product_contract ... FAILED".into(),
        engineer: None,
        next_action: "repair_product".into(),
    };
    let step = TimelineStep::Validation(std::sync::Arc::new(run.clone()));
    assert_eq!(step.order(), (10, 2, 7));
    assert_eq!(step.key(), (3, run.id.to_string()));
    assert_eq!(validation_status(&run.state), crate::tr!("Fehlgeschlagen"));
    assert_eq!(
        validation_action(&run.next_action),
        crate::tr!("Integrator repariert die fehlgeschlagene Validierung")
    );
    assert_ne!(
        step.key(),
        TimelineStep::Progress(MergerIntegrationProgress {
            integration: 7,
            status: IntegrationStatus::Proposed,
            branch: None,
            target_confirmed: false,
            working: false,
            blocker: None,
            delivery_reason: None,
            commit: None,
            validation_state: None
        })
        .key()
    );
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let output = ctx.run(
        egui::RawInput {
            time: Some(0.0),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                step.show(ui);
            });
        },
    );
    let text = crate::tests::frame_text(&output);
    assert!(text
        .iter()
        .any(|text| text.contains(crate::tr!("Integrationsvalidierung"))));
    assert!(text
        .iter()
        .any(|text| text.contains(crate::tr!("Fehlgeschlagen"))));
    assert!(!text.iter().any(|text| text.contains(&run.log)));
    ctx.data_mut(|d| d.insert_temp(script_dialog_id(), run.clone()));
    let app = crate::tests::fixture();
    let _ = ctx.run(
        egui::RawInput {
            time: Some(1.0),
            ..Default::default()
        },
        |ctx| show_script_dialog(ctx, &app),
    );
    let output = ctx.run(
        egui::RawInput {
            time: Some(2.0),
            ..Default::default()
        },
        |ctx| {
            show_script_dialog(ctx, &app);
        },
    );
    let text = crate::tests::frame_text(&output);
    assert!(text.iter().any(|text| text.contains(&run.log)), "{text:?}");
}
#[test]
fn long_validation_log_opens_without_a_transcript_discard_loop() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open_validation(&mut app, project, 7);
    let root = app.snapshot.as_ref().unwrap().commands[0].id;
    let run = factory_protocol::project_checks::Run {
        id: RequestId::new(),
        integration: 7,
        project,
        commit: "a".repeat(40),
        state: "running".into(),
        runner: None,
        started_ms: 10,
        queued_ms: None,
        finished_ms: None,
        exit_code: None,
        log: "Compiling factory-runner: checking validation output\n".repeat(4000),
        engineer: None,
        next_action: "running".into(),
    };
    let run_id = run.id;
    let unrelated = factory_protocol::project_checks::Run {
        id: RequestId::new(),
        integration: 8,
        started_ms: 99,
        log: "unrelated validation".into(),
        ..run.clone()
    };
    receive(
        &mut app,
        project,
        Ok(MergerView {
            root: Some(root),
            validations: vec![unrelated, run],
            ..Default::default()
        }),
    );
    let ctx = app.backend.context().clone();
    let mut discarded_frames = 0;
    for frame in 0..24 {
        let passes = ctx.cumulative_pass_nr();
        let _ = ctx.run(
            egui::RawInput {
                time: Some(frame as f64 / 10.0),
                ..crate::tests::frame_input(egui::vec2(820.0, 720.0), vec![])
            },
            |ctx| app.draw_shell(ctx),
        );
        if frame > 8 && ctx.cumulative_pass_nr() > passes + 1 {
            discarded_frames += 1;
        }
    }
    assert!(
        discarded_frames <= 1,
        "large script output keeps discarding settled frames: {discarded_frames}"
    );
    assert_eq!(
        ctx.data(|d| d.get_temp::<factory_protocol::project_checks::Run>(script_dialog_id()))
            .map(|selected| selected.id),
        Some(run_id)
    );
}
