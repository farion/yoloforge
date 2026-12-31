use super::*;
use crate::{backend::Event, persistence::LocalCopy};
use factory_protocol::DesktopPresence;

#[test]
fn runner_role_icons_in_headers_follow_capability_not_location_or_health() {
    for location in [
        factory_core::RunnerLocation::Local,
        factory_core::RunnerLocation::Server,
    ] {
        for no_intents in [false, true] {
            for online in [false, true] {
                let mut app = crate::tests::fixture();
                app.online = online;
                let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
                let runner = &mut snapshot.runners[0];
                runner.location = location;
                runner.capabilities = if no_intents {
                    vec![factory_protocol::NO_INTENTS_CAPABILITY.into()]
                } else {
                    vec![]
                };
                let expected = if no_intents {
                    icons::CHAT_CIRCLE_TEXT
                } else {
                    icons::CPU
                };
                let details = runners(&app, None).next().unwrap();
                assert_eq!(details.icon(), expected);
                assert!(details
                    .tooltip()
                    .plain_text()
                    .contains(design::runner_role_label(no_intents)));
                let ctx = app.backend.context().clone();
                let frame = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (_, item) = header_runners(ui, &app, None).remove(0);
                        assert_eq!(item.icon, expected);
                        assert!(!item
                            .name
                            .job
                            .text
                            .contains(design::runner_role_label(no_intents)));
                        assert!(!item
                            .detail
                            .job
                            .text
                            .contains(design::runner_role_label(no_intents)));
                        item.show(ui);
                    });
                });
                assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Text(text) if text.galley.job.text==expected)));
            }
        }
    }
}

#[test]
fn personal_header_icon_is_green_only_for_a_current_local_copy() {
    let mut app = crate::tests::fixture();
    let project = app.project().unwrap().clone();
    let head = "a".repeat(40);
    let path = "local-copy".to_owned();
    app.settings.local_copies.push(LocalCopy {
        import_existing: false,
        server: app.server.clone(),
        project: project.id,
        path: path.clone(),
    });
    app.backend.emit_for_test(Event::Presence(DesktopPresence {
        connected_desktops: None,
        runner_work: None,
        server_resources: None,
        instances: vec![],
        clients: vec![],
        runners: vec![],
        runner_activity: None,
        project_sync: Some(
            [(
                project.id,
                project_sync::HeaderProject {
                    head: Some(head.clone()),
                    ..Default::default()
                },
            )]
            .into(),
        ),
    }));
    app.receive();
    let ctx = egui::Context::default();
    let mut check = |phase, commit, online, expected_sync, expected_color| {
        app.online = online;
        app.local_copy_status.insert(
            project.id,
            project_sync::TargetReport {
                auto_submit_at_ms: None,
                name: "Local".into(),
                path: path.clone(),
                commit,
                phase,
            },
        );
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let item = header_personal(ui, &app, &project, 120.0);
                assert_eq!(item.icon, icons::HARD_DRIVE);
                assert_eq!(item.sync, Some(expected_sync));
                assert_eq!(item.icon_color, expected_color);
            });
        });
    };
    use project_sync::TargetPhase;
    check(
        TargetPhase::Current,
        Some(head.clone()),
        true,
        SyncBar::Current,
        GREEN,
    );
    check(
        TargetPhase::Current,
        Some("b".repeat(40)),
        true,
        SyncBar::Technical,
        MUTED,
    );
    check(TargetPhase::Current, None, true, SyncBar::Technical, MUTED);
    check(
        TargetPhase::Syncing,
        Some(head.clone()),
        true,
        SyncBar::Syncing,
        MUTED,
    );
    check(
        TargetPhase::LocalChanges,
        Some(head.clone()),
        true,
        SyncBar::Action,
        MUTED,
    );
    check(
        TargetPhase::Unavailable,
        Some(head.clone()),
        true,
        SyncBar::Failed,
        MUTED,
    );
    check(
        TargetPhase::Current,
        Some(head),
        false,
        SyncBar::Unknown,
        MUTED,
    );
    app.online = true;
    let report = app.local_copy_status.get_mut(&project.id).unwrap();
    report.phase = TargetPhase::LocalChanges;
    report.auto_submit_at_ms = Some(crate::overview::now_ms() + 300_000);
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let item = header_personal(ui, &app, &project, 120.0);
            assert_eq!(item.sync.unwrap().color(ctx), BLUE);
        });
    });
}

#[test]
fn component_tooltips_keep_status_version_sync_resources_and_optional_activity_separate() {
    let mut app = crate::tests::fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    snapshot.questions.clear();
    snapshot.runners[0].release_running = false;
    snapshot.runners[0].project_sync_status.clear();
    let details = runners(&app, None).next().unwrap();
    let info = details.tooltip();
    assert_eq!(info.status_color, GREEN);
    assert!(info.activity.is_empty());
    assert!(info.sync.is_empty());
    assert!(info.resources.is_empty());
    assert!(!info.plain_text().contains(crate::tr!("Aktion")));
    assert!(!info.plain_text().contains(crate::tr!("Leerlauf")));
    app.online = false;
    assert_eq!(
        runners(&app, None).next().unwrap().tooltip().status_color,
        MUTED
    );
    let ctx = egui::Context::default();
    app.connecting = true;
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let info = header_factory(ui, &app, None, connecting_label(), BLUE, 120.0).tooltip;
            assert_eq!(info.status_color, BLUE);
            assert!(!info.version.is_empty());
            assert!(info.activity.is_empty());
            let project = app.project().unwrap();
            let personal = header_personal(ui, &app, project, 120.0).tooltip;
            assert!(personal.version.is_empty());
            assert!(personal.resources.is_empty());
            assert!(!personal.sync.is_empty());
        });
    });
}

#[test]
fn component_tooltip_layout_keeps_only_component_name_bold_without_section_headings() {
    for width in [280.0, 900.0] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let info = ComponentTooltip {
            name: "Test Runner".into(),
            status: "Online".into(),
            status_color: GREEN,
            version: "v1.2.3".into(),
            sync: "Sync aktuell".into(),
            resources: vec!["CPU 12 % · Host 30 %".into(), "RAM 358 MiB".into()],
            activity: "Reviewer".into(),
            notes: "Example notice".into(),
        };
        let draw = |ctx: &egui::Context| {
            egui::CentralPanel::default().show(ctx, |ui| {
                info.ui(ui);
                assert!(ui.min_rect().right() <= width);
            });
        };
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(width, 600.0), vec![]),
            draw,
        );
        let output = ctx.run(Default::default(), draw);
        let text: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        let find = |label: &str| *text.iter().find(|t| t.galley.text() == label).unwrap();
        let title = find("Test Runner");
        let version = find("v1.2.3");
        let status = find("Online");
        assert!(status.pos.x > title.pos.x);
        assert!(version.pos.y > title.pos.y);
        assert!(find("Sync aktuell").pos.y > version.pos.y);
        assert!(version
            .galley
            .job
            .sections
            .iter()
            .all(|s| s.format.color == MUTED));
        assert!(
            version.galley.job.sections[0].format.font_id.size
                < title.galley.job.sections[0].format.font_id.size
        );
        let mut previous = version;
        assert!(title
            .galley
            .job
            .sections
            .iter()
            .all(|s| s.format.font_id.family == egui::FontFamily::Name("factory-bold".into())));
        for heading in [
            crate::tr!("Sync"),
            crate::tr!("Ressourcen"),
            crate::tr!("Aktivität"),
            crate::tr!("Hinweise"),
        ] {
            assert!(!text.iter().any(|t| t.galley.text() == heading));
            assert!(!info.plain_text().lines().any(|line| line == heading));
        }
        for body in info.sections() {
            let body = find(&body);
            assert!(body.pos.y >= previous.pos.y + previous.galley.size().y + 8.0);
            assert!(body
                .galley
                .job
                .sections
                .iter()
                .all(|s| s.format.font_id.family
                    != title.galley.job.sections[0].format.font_id.family));
            previous = body;
        }
        assert_eq!(info.plain_text(),
            "Test Runner\nOnline\nv1.2.3\n\nSync aktuell\n\nCPU 12 % · Host 30 %\nRAM 358 MiB\n\nReviewer\n\nExample notice");
    }
}

#[test]
fn component_tooltip_omits_empty_sections_in_visible_and_accessible_content() {
    let info = ComponentTooltip {
        name: "Factory".into(),
        status: "Online".into(),
        status_color: GREEN,
        version: "v1.2.3".into(),
        sync: String::new(),
        resources: Vec::new(),
        activity: String::new(),
        notes: String::new(),
    };
    assert_eq!(info.plain_text(), "Factory\nOnline\nv1.2.3");
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let output = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| info.ui(ui));
    });
    for shape in output.shapes {
        if let egui::Shape::Text(text) = shape.shape {
            assert!(![
                crate::tr!("Sync"),
                crate::tr!("Ressourcen"),
                crate::tr!("Aktivität"),
                crate::tr!("Hinweise")
            ]
            .contains(&text.galley.text()));
        }
    }
}

#[test]
fn component_resources_reuse_infrastructure_and_never_present_offline_samples_as_live() {
    let usage = factory_core::resources::ResourceUsage {
        logical_cpus: None,
        captured_unix_ms: 1000,
        host_cpu_percent: Some(30.0),
        host_memory_used_bytes: 6 * 1024 * 1024 * 1024,
        host_memory_total_bytes: 16 * 1024 * 1024 * 1024,
        process_cpu_percent: Some(12.0),
        process_memory_bytes: 358 * 1024 * 1024,
        own_process_memory_bytes: Some(98 * 1024 * 1024),
        workspace_error: None,
    };
    assert_eq!(
        resource_lines(Some(&usage), true),
        crate::infrastructure::resource_display(Some(&usage), true).lines
    );
    assert_eq!(
        resource_lines(Some(&usage), false),
        [crate::tr!("CPU / RAM: Stand veraltet")]
    );
    assert!(resource_lines(None, true).is_empty());
}

include!("runner_header_status.rs");
