#[test]
fn integrator_cleanup_discards_cached_rows_and_rejects_late_pages() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    receive(
        &mut app,
        project,
        Ok(MergerView {
            integration_events: vec![event(1, MergerIntegrationStep::Handoff)],
            ..Default::default()
        }),
    );
    assert_eq!(app.tabs[0].merger_events.len(), 1);
    let ctx = app.backend.context().clone();
    let order = egui::Id::new(("integrator-task-order", project));
    ctx.data_mut(|d| d.insert_temp(order, vec!["integration/5".to_string()]));
    receive(
        &mut app,
        project,
        Ok(MergerView {
            cleared_through_ms: Some(100),
            ..Default::default()
        }),
    );
    assert!(app.tabs[0].merger_events.is_empty());
    assert!(app.tabs[0].merger_git.is_empty());
    assert!(app.tabs[0].merger_tasks.is_empty());
    assert!(app.tabs[0].merger_validations.is_empty());
    assert!(app.tabs[0].merger_handoffs.is_empty());
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            show_tasks(ui, &mut app, 0, &[]);
        });
    });
    assert!(ctx
        .data(|d| d.get_temp::<Vec<String>>(order))
        .unwrap()
        .is_empty());
    assert!(
        !output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(_))),
        "cleared history must not render stale rows or cleanup notices"
    );
    receive(
        &mut app,
        project,
        Ok(MergerView {
            integration_events: vec![event(1, MergerIntegrationStep::Handoff)],
            ..Default::default()
        }),
    );
    assert!(app.tabs[0].merger_events.is_empty());
    receive(
        &mut app,
        project,
        Ok(MergerView {
            cleared_through_ms: Some(100),
            integration_events: vec![event(2, MergerIntegrationStep::Handoff)],
            ..Default::default()
        }),
    );
    assert_eq!(app.tabs[0].merger_events.len(), 1);
}

#[test]
fn merger_timeline_keeps_exact_arguments_and_ignores_late_pages() {
    assert_eq!(shell_argument("a b'c"), "'a b'\\''c'");
    assert_eq!(shell_argument("--is-ancestor"), "--is-ancestor");
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    app.tabs[0].merger_git_before = Some(40);
    let entry = factory_protocol::project_sync::MergerGitOperation {
        sequence: 39,
        batch: None,
        batch_failed: false,
        integration: Some(5),
        started_ms: 100,
        finished_ms: 101,
        directory: "/factory/repo".into(),
        arguments: vec![
            "merge-base".into(),
            "--is-ancestor".into(),
            "a".repeat(40),
            "b".repeat(40),
        ],
        exit_code: Some(1),
        spawn_failed: false,
    };
    receive(
        &mut app,
        project,
        Ok(MergerView {
            git_before: Some(40),
            git_operations: vec![entry.clone()],
            ..Default::default()
        }),
    );
    receive(
        &mut app,
        project,
        Ok(MergerView {
            git_before: None,
            git_operations: vec![],
            ..Default::default()
        }),
    );
    assert_eq!(app.tabs[0].merger_git[0].sequence, 39);
    assert_eq!(app.tabs[0].merger_git[0].arguments, entry.arguments);
}

fn event(sequence: u64, step: MergerIntegrationStep) -> MergerIntegrationEvent {
    MergerIntegrationEvent {
        sequence,
        integration: 5,
        at_ms: sequence * 10,
        step,
        commit: "a".repeat(40),
        branch: Some("main".into()),
        directory: Some("/work/main".into()),
        blocker: None,
    }
}

#[test]
fn current_progress_distinguishes_running_work_from_waiting() {
    let mut progress = MergerIntegrationProgress {
        integration: 505,
        status: IntegrationStatus::Conflict,
        branch: None,
        commit: Some("a".repeat(40)),
        validation_state: None,
        target_confirmed: false,
        working: true,
        blocker: None,
        delivery_reason: None,
    };
    assert_eq!(
        progress_status(&progress),
        crate::tr!("Factory arbeitet am Git-Konflikt")
    );
    progress.working = false;
    assert_eq!(
        progress_status(&progress),
        crate::tr!("Wartet auf Bearbeitung des Git-Konflikts")
    );
    progress.status = IntegrationStatus::Proposed;
    progress.validation_state = Some("queued".into());
    assert_eq!(
        progress_status(&progress),
        crate::tr!("Validierung wartet auf geeigneten Projekt-Runner")
    );
    progress.validation_state = Some("running".into());
    assert_eq!(progress_status(&progress), crate::tr!("Validierung läuft"));
}

#[test]
fn merger_timeline_orders_factory_steps_between_native_rows_and_keeps_real_confirmation() {
    use crate::conversation::{DisplayRow, TranscriptRow};
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    open(&mut app, project);
    let command = app.tabs[0].root;
    let message = |sequence, time| {
        TranscriptRow::Message(
            command,
            std::sync::Arc::new(factory_core::ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: 999,
                message: serde_json::json!({"id":format!("message-{sequence}"),"type":"shell","time":{"created":time}}),
            }),
        )
    };
    let progress = MergerIntegrationProgress {
        integration: 5,
        status: IntegrationStatus::Integrated,
        branch: Some("main".into()),
        target_confirmed: false,
        working: false,
        blocker: Some("target_main".into()),
        delivery_reason: Some("Ziel-Runner starten".into()),
        commit: None,
        validation_state: None,
    };
    let staged = event(2, MergerIntegrationStep::FactoryMerged);
    let confirmed = event(4, MergerIntegrationStep::TargetConfirmed);
    receive(
        &mut app,
        project,
        Ok(MergerView {
            integration_events: vec![staged.clone()],
            integration_progress: Some(progress.clone()),
            ..Default::default()
        }),
    );
    let steps = timeline_steps(&app.tabs[0]);
    assert!(
        matches!(steps.as_slice(), [TimelineStep::Integration(_)]),
        "The Factory merge completes integration without any Runner checkout receipt"
    );
    receive(
        &mut app,
        project,
        Ok(MergerView {
            integration_events: vec![confirmed, staged],
            integration_progress: Some(MergerIntegrationProgress {
                target_confirmed: true,
                ..progress
            }),
            ..Default::default()
        }),
    );
    let rows = crate::conversation::interleave_factory_steps(
        vec![message(1, 10), message(3, 30)],
        timeline_steps(&app.tabs[0]),
    );
    assert!(
        matches!(rows.as_slice(),[TranscriptRow::Message(..),TranscriptRow::Factory(TimelineStep::Integration(a)),
        TranscriptRow::Message(..),TranscriptRow::Factory(TimelineStep::Integration(b))] if a.sequence==2 && b.sequence==4)
    );
    assert!(matches!(
        crate::conversation::display_rows(&rows, false).as_slice(),
        [
            DisplayRow::Activity(_),
            DisplayRow::Original(TranscriptRow::Factory(_)),
            DisplayRow::Activity(_),
            DisplayRow::Original(TranscriptRow::Factory(_))
        ]
    ));
}

#[test]
fn project_script_uses_tool_start_between_factory_events_without_duplicate_inline_output() {
    use crate::conversation::{DisplayRow, TranscriptRow};
    let command = CommandId::new();
    let entry = std::sync::Arc::new(factory_core::ArchivedMessage {
        sequence: 8,
        sample_revision: 1,
        captured_unix_ms: 90,
        message: serde_json::json!({"id":"m","role":"assistant","time":{"created":10},"parts":[{
            "type":"tool","tool":"bash","state":{"status":"running","time":{"start":25},
                "input":{"command":"bash .factory/validate.sh"},"output":"long live log"}
        }]}),
    });
    let mut steps = crate::conversation::project_script_steps(&[(command, entry.clone())]);
    assert_eq!(steps[0].order().0, 25);
    steps.extend(
        [
            event(3, MergerIntegrationStep::FactoryMerged),
            event(2, MergerIntegrationStep::Handoff),
        ]
        .into_iter()
        .map(|event| TimelineStep::Integration(std::sync::Arc::new(event))),
    );
    let rows = crate::conversation::interleave_factory_steps(
        vec![TranscriptRow::Message(command, entry)],
        steps,
    );
    let visible = crate::conversation::display_rows(&rows, false);
    assert!(visible
        .iter()
        .all(|row| !matches!(row, DisplayRow::Activity(_))));
    assert!(matches!(
        visible.as_slice(),
        [
            DisplayRow::Original(TranscriptRow::Factory(TimelineStep::Integration(_))),
            DisplayRow::Original(TranscriptRow::Factory(TimelineStep::NativeScript(..))),
            DisplayRow::Original(TranscriptRow::Factory(TimelineStep::Integration(_)))
        ]
    ));
}

#[test]
fn merger_timeline_block_is_collapsed_then_shows_details_at_both_widths() {
    for size in [egui::vec2(520.0, 400.0), egui::vec2(1440.0, 900.0)] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let step = TimelineStep::Integration(std::sync::Arc::new(event(
            4,
            MergerIntegrationStep::TargetConfirmed,
        )));
        let frame = |events| {
            let out = ctx.run(crate::tests::frame_input(size, events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    step.show(ui);
                });
            });
            crate::tests::frame_text(&out).join("\n")
        };
        let closed = frame(vec![]);
        assert!(
            closed.contains("Factory · Integration in main · Im Zielbranch bestätigt"),
            "{closed}"
        );
        assert!(!closed.contains("/work/main"), "{closed}");
        let pos = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-step-header")))
            .unwrap()
            .center();
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(frame(vec![]).contains("/work/main"));
    }
}

#[test]
fn intent_git_history_row_expands_and_opens_unabridged_log() {
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    ctx.style_mut(|style| style.animation_time = 0.0);
    let log = "Git output\n".repeat(21) + "End of recorded output";
    let entry = factory_protocol::TaskHistoryEntry {
        sequence: 17,
        created_unix_ms: 5,
        message: "Git Merge abgeschlossen".into(),
        level: factory_protocol::TaskHistoryLevel::Success,
        command_id: None,
        factory_order: None,
        command_state: None,
        log: Some(log.clone()),
    };
    let time = std::cell::Cell::new(0.0);
    let draw = |events| {
        time.set(time.get() + 0.25);
        ctx.run(
            egui::RawInput {
                time: Some(time.get()),
                ..crate::tests::frame_input(egui::vec2(520.0, 800.0), events)
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::conversation::intent_log_step(ui, &entry);
                });
                crate::conversation::show_transcript_dialog(ctx);
            },
        )
    };
    let text = |output: egui::FullOutput| crate::tests::frame_text(&output);
    let click = |widget| {
        let pos = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(widget)))
            .unwrap()
            .center();
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
    };
    draw(vec![]);
    assert!(ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-full-log-link")))
        .is_none());
    click("test-factory-step-header");
    let preview = text(draw(vec![]));
    assert!(preview.iter().any(|line| line.starts_with("Git output")));
    assert!(preview
        .iter()
        .any(|line| line == crate::tr!("… Vollständiges Log anzeigen")));
    assert!(!preview
        .iter()
        .any(|line| line.contains("End of recorded output")));
    assert!(!preview.iter().any(|line| line == crate::tr!("Factory-Log")));
    click("test-factory-full-log-link");
    let dialog = text(draw(vec![]));
    let header = dialog
        .iter()
        .position(|line| line == crate::tr!("Factory-Log"))
        .unwrap_or_else(|| panic!("Missing Factory log dialog: {dialog:?}"));
    let title = "Git Merge abgeschlossen";
    assert!(
        dialog[header + 1..].iter().any(|line| line == title),
        "{dialog:?}"
    );
    assert!(
        dialog[header + 1..].iter().any(|line| line == &log),
        "The dialog must render the complete log: {dialog:?}"
    );
}

#[test]
fn integration_git_preview_links_to_the_exact_invocation_even_when_short() {
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let step = TimelineStep::Git(std::sync::Arc::new(MergerGitOperation {
        sequence: 42,
        integration: Some(9),
        batch: None,
        batch_failed: false,
        started_ms: 1,
        finished_ms: 1,
        directory: "/factory".into(),
        arguments: vec!["git".into(), "log".into()],
        exit_code: Some(0),
        spawn_failed: false,
    }));
    let draw = |events| {
        ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    step.show(ui);
                });
            },
        )
    };
    let click = |widget| {
        let pos = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(widget)))
            .unwrap()
            .center();
        for pressed in [true, false] {
            draw(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
    };
    draw(vec![]);
    click("test-factory-step-header");
    for _ in 0..3 {
        draw(vec![]);
    }
    click("test-factory-full-log-link");
    let (sequence, title) = ctx
        .data(|d| d.get_temp::<(u64, String)>(egui::Id::new("merger-git-log-selected")))
        .unwrap();
    assert_eq!(sequence, 42);
    assert!(title.contains("Git"));
}

#[test]
fn project_merger_reuses_one_named_tab_and_keeps_draft_when_native_session_changes() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0].key = "RUFL".into();
    app.settings
        .merger_drafts
        .push(crate::persistence::MergerDraft {
            server: app.server.clone(),
            project,
            prompt: "Bitte Konflikt prüfen".into(),
        });
    open(&mut app, project);
    open(&mut app, project);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].title, "RUFL Integrator");
    assert_eq!(app.tabs[0].merger_draft, "Bitte Konflikt prüfen");
    let first = CommandId::new();
    receive(
        &mut app,
        project,
        Ok(MergerView {
            root: Some(first),
            ..Default::default()
        }),
    );
    let second = CommandId::new();
    receive(
        &mut app,
        project,
        Ok(MergerView {
            root: Some(second),
            ..Default::default()
        }),
    );
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].root, second);
    assert_eq!(app.tabs[0].merger_draft, "Bitte Konflikt prüfen");
    assert_eq!(
        app.tabs[0].display_title(app.snapshot.as_deref()),
        "RUFL Integrator"
    );
}

#[test]
fn integrator_blocker_belongs_to_a_task_without_a_detached_notice_or_composer() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        open(&mut app, project);
        app.tabs[0].merger_blocker = Some("model_missing".into());
        let root = app.tabs[0].root;
        let ctx = app.backend.context().clone();
        let mut output = egui::FullOutput::default();
        for _ in 0..3 {
            output = crate::tests::shell_frame(&mut app, size, vec![]);
        }
        assert!(ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root))))
            .is_none());
        let text = crate::tests::frame_text(&output);
        assert!(!text
            .iter()
            .any(|text| text.contains("Factory-Agent") || text.contains("Factory agent")));
        assert!(
            text.iter()
                .any(|text| text.contains(crate::tr!("Sync durchführen"))),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|text| text.contains(blocker_label("model_missing"))),
            "{text:?}"
        );
    }
}
#[test]
fn slow_merger_reads_do_not_overlap_or_repeat_the_same_error_toast() {
    let mut app = crate::tests::fixture();
    let project = app.settings.project.unwrap();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
        .server_capabilities
        .push(factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY.into());
    open(&mut app, project);
    assert!(app.tabs[0].merger_reading);
    app.tabs[0].merger_poll = Instant::now() - Duration::from_secs(30);
    let before = app.tabs[0].merger_poll;
    tick(&mut app);
    open(&mut app, project);
    assert_eq!(
        app.tabs[0].merger_poll, before,
        "an in-flight read must not be queued again"
    );
    let error = Failure {
        message: "Factory request timed out".into(),
        uncertain: false,
    };
    receive(&mut app, project, Err(error.clone()));
    receive(&mut app, project, Err(error));
    assert!(!app.tabs[0].merger_reading);
    assert_eq!(app.action_errors.len(), 1);
    assert_eq!(
        app.tabs[0].merger_read_error.as_deref(),
        Some("Factory request timed out")
    );
    receive(&mut app, project, Ok(MergerView::default()));
    assert!(app.tabs[0].merger_read_error.is_none());
    app.tabs[0].merger_poll = Instant::now() - Duration::from_secs(30);
    tick(&mut app);
    assert!(app.tabs[0].merger_reading);
}
