use super::*;
use factory_protocol::{ClientPresence, OpenCodeInstance};
use std::sync::Arc;

#[test]
fn infrastructure_runner_role_text_and_icon_are_visible_without_changing_status() {
    for no_intents in [false, true] {
        for online in [false, true] {
            let mut app = live_fixture();
            app.online = online;
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            let runner = &mut snapshot.runners[0];
            runner.capabilities = if no_intents {
                vec![factory_protocol::NO_INTENTS_CAPABILITY.into()]
            } else {
                vec![]
            };
            let node = workers(&app, None, false, now_ms()).columns[0].1.remove(0);
            let role = crate::design::runner_role_label(no_intents);
            let icon = crate::design::runner_icon(no_intents);
            assert_eq!(node.role.as_deref(), Some(role));
            assert_eq!(node.icon, icon);
            let ctx = app.backend.context().clone();
            let mut frame = None;
            for _ in 0..2 {
                frame = Some(ctx.run(
                    crate::tests::frame_input(Vec2::new(1360.0, 900.0), vec![]),
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
                    },
                ));
            }
            let shapes = frame.unwrap().shapes;
            assert!(shapes
                .iter()
                .any(|shape| matches!(&shape.shape,egui::Shape::Text(text)
                if text.galley.job.text==icon)));
            let role_text = shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.job.text == role => Some(text),
                    _ => None,
                })
                .expect("Runner role is painted as text in Infrastructure");
            let version_text = shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text)
                        if text.galley.job.text == node.version
                            && text.pos.x == role_text.pos.x
                            && text.pos.y < role_text.pos.y =>
                    {
                        Some(text)
                    }
                    _ => None,
                })
                .expect("version stays above role");
            assert!(version_text.pos.y + version_text.galley.size().y < role_text.pos.y);
        }
    }
}

#[test]
fn infrastructure_rows_follow_content_height_without_overlap_on_the_first_frame() {
    for scale in [1.0, 1.25, 2.0] {
        for width in [820.0, 1360.0] {
            for state in [
                CompatibilityState::Compatible,
                CompatibilityState::Limited,
                CompatibilityState::Blocked,
                CompatibilityState::Unknown,
            ] {
                let app = live_fixture();
                let mut topology = workers(&app, None, false, now_ms());
                topology.columns.truncate(1);
                topology.columns.push(("Server", vec![]));
                topology.columns.push(("Remote", vec![]));
                let node = &mut topology.columns[0].1[0];
                node.version = "v0.2.131 · OpenCode 2.4.1".into();
                node.compatibility = Some(Compatibility {
                    state,
                    label: "Server kompatibel",
                    detail: "Server-Funktionen unterstützt".into(),
                });
                node.resources = Some(resource_display(Some(&resource_sample()), true));
                let key = node.id.clone();
                let ctx = app.backend.context().clone();
                for frame in 0..2 {
                    let mut input = crate::tests::frame_input(Vec2::new(width, 600.0), vec![]);
                    input
                        .viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    let _output = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            graph(ui, "role-layout", &topology, &[], &[]);
                        });
                    });
                    let card: Rect = ctx
                        .data_mut(|d| {
                            d.get_temp(egui::Id::new(("test-overview-node", "role-layout", &key)))
                        })
                        .unwrap();
                    let badge: Option<Rect> = ctx.data_mut(|d| {
                        d.get_temp(egui::Id::new(("test-infrastructure-compatibility", &key)))
                    });
                    assert!(
                        badge.is_none(),
                        "Compatibility stays on the connection, outside the ordered card rows"
                    );
                    let mut previous = card.top() + 35.0;
                    for row in [
                        "address",
                        "availability",
                        "version",
                        "runner-type",
                        "sync",
                        "problems",
                        "resources",
                        "host-resources",
                    ] {
                        let bounds: Rect = ctx
                            .data(|d| {
                                d.get_temp(egui::Id::new(("test-infrastructure-row", &key, row)))
                            })
                            .unwrap();
                        assert!(
                            card.contains_rect(bounds),
                            "scale {scale}, width {width}, frame {frame}: {row}"
                        );
                        assert!(
                            bounds.top() > previous,
                            "Rows must keep the requested order without overlap: {row}"
                        );
                        previous = bounds.bottom();
                    }
                }
            }
        }
    }
}

fn resource_sample() -> factory_core::resources::ResourceUsage {
    factory_core::resources::ResourceUsage {
        logical_cpus: None,
        workspace_error: None,
        captured_unix_ms: now_ms(),
        host_cpu_percent: Some(79.0),
        host_memory_used_bytes: 6 * 1024 * 1024 * 1024,
        host_memory_total_bytes: 16 * 1024 * 1024 * 1024,
        process_cpu_percent: Some(125.0),
        process_memory_bytes: 358 * 1024 * 1024,
        own_process_memory_bytes: Some(98 * 1024 * 1024),
    }
}

#[test]
fn resource_labels_distinguish_service_host_missing_and_offline_values() {
    let usage = resource_sample();
    let display = resource_display(Some(&usage), true);
    assert_eq!(display.lines[0], "CPU 125 % · RAM 358 MiB");
    assert_eq!(display.lines[1], "Host: CPU 79 % · RAM 6.0 GiB / 16.0 GiB");
    let missing = resource_display(None, true);
    assert_eq!(missing.lines[0], crate::tr!("CPU / RAM: nicht verfügbar"));
    let offline = resource_display(Some(&usage), false);
    assert_eq!(offline.lines[0], crate::tr!("CPU / RAM: Stand veraltet"));
    assert!(!offline.lines.iter().any(|line| line.contains("125")));
    let mut initial = usage;
    initial.process_cpu_percent = None;
    initial.host_cpu_percent = None;
    assert_eq!(
        resource_display(Some(&initial), true).lines[0],
        "CPU — · RAM 358 MiB"
    );
    initial.own_process_memory_bytes = None;
    assert_eq!(
        resource_display(Some(&initial), true).lines[0],
        "CPU — · RAM 358 MiB"
    );
    initial.process_memory_bytes = 1536 * 1024 * 1024;
    assert_eq!(
        resource_display(Some(&initial), true).lines[0],
        "CPU — · RAM 1536 MiB"
    );
}

#[test]
fn factory_and_runner_resource_lines_are_visible_inside_their_nodes() {
    for size in [Vec2::new(820.0, 560.0), Vec2::new(1360.0, 900.0)] {
        let mut app = live_fixture();
        let sample = resource_sample();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_resources = Some(sample.clone());
        snapshot.runners[0].resources = Some(sample.clone());
        let runner = runner_key(snapshot.runners[0].id);
        let lines = resource_display(Some(&sample), true).lines;
        let ctx = app.backend.context().clone();
        for _ in 0..3 {
            let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app));
            });
        }
        for node in ["server", runner.as_str()] {
            let card: Rect = ctx
                .data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", node))))
                .unwrap();
            let resources: Rect = ctx
                .data(|d| {
                    d.get_temp(egui::Id::new((
                        "test-infrastructure-row",
                        node,
                        "resources",
                    )))
                })
                .unwrap();
            let previous: Rect = ctx
                .data(|d| {
                    d.get_temp(egui::Id::new((
                        "test-infrastructure-row",
                        node,
                        if node == "server" {
                            "version"
                        } else {
                            "problems"
                        },
                    )))
                })
                .unwrap();
            assert!(
                resources.top() > previous.bottom(),
                "Resources stay last, below availability and problems"
            );
            let mut bottom = previous.bottom();
            for line in &lines {
                let rect: Rect = ctx
                    .data(|d| {
                        d.get_temp(egui::Id::new(("test-infrastructure-resource", node, line)))
                    })
                    .unwrap();
                assert!(
                    card.contains_rect(rect),
                    "{size:?}: {line}: {card:?} / {rect:?}"
                );
                assert!(
                    rect.top() > bottom,
                    "Service CPU/RAM must precede host CPU/RAM without overlap"
                );
                bottom = rect.bottom();
            }
        }
    }
}

fn live_fixture() -> App {
    let mut app = crate::tests::fixture();
    app.online = true;
    let now = now_ms();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.runners[0].last_seen_unix_ms = now;
    app.instances = vec![OpenCodeInstance {
        id: "instance-one".into(),
        runner_id: s.runners[0].id,
        commands: vec![s.commands[0].id],
        observed_unix_ms: now,
    }];
    app.clients = vec![ClientPresence {
        ping_ms: None,
        operating_system: None,
        version: Some(env!("CARGO_PKG_VERSION").into()),
        protocol_version: Some(factory_protocol::PROTOCOL_VERSION),
        ip: Some("192.0.2.10".parse().unwrap()),
        reported_internet: false,
        id: "client-test".into(),
        name: "Desktop".into(),
        device_id: None,
        observed_unix_ms: now,
    }];
    app
}

#[test]
fn runner_details_summarize_duplicate_opencode_read_failures_and_keep_other_errors() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.runners[0].id;
    snapshot.runners[0].issues = vec![
        factory_protocol::RunnerIssue {
            retrying: Some(true),
            operation: "Command 123".into(),
            message: "OpenCode read transport unavailable".into(),
        },
        factory_protocol::RunnerIssue {
            retrying: Some(true),
            operation: "Command polling and maintenance".into(),
            message: "Reading session: OpenCode read transport unavailable".into(),
        },
        factory_protocol::RunnerIssue {
            retrying: Some(true),
            operation: "Result delivery 123".into(),
            message: "Snapshot upload failed: HTTP 500".into(),
        },
        factory_protocol::RunnerIssue {
            retrying: Some(true),
            operation: "Result delivery 456".into(),
            message: "Uploading snapshot bundle for command 123: Factory nicht erreichbar".into(),
        },
    ];
    assert_eq!(
        runner_issue_lines(&snapshot.runners[0].issues).collect::<Vec<_>>(),
        [
            opencode_read_notice(),
            &format!(
                "{}: {}",
                crate::tr!("Ergebnisübertragung ausstehend"),
                result_delivery_notice()
            ),
        ]
    );
    crate::dialogs::RunnerEditor::open(&mut app, id, "Laptop".into(), "Online".into());
    let ctx = app.backend.context().clone();
    let render = |app: &mut App| {
        ctx.run(
            crate::tests::frame_input(Vec2::new(1360.0, 900.0), vec![]),
            |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            },
        )
    };
    let _ = render(&mut app); // Modal sizing pass.
    let output = render(&mut app);
    let visible = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        visible
            .iter()
            .filter(|&&line| line == opencode_read_notice())
            .count(),
        1,
        "{visible:?}"
    );
    assert!(
        visible.contains(&crate::tr!("Ergebnisübertragung ausstehend")),
        "{visible:?}"
    );
    assert!(visible.contains(&result_delivery_notice()), "{visible:?}");
    assert!(
        !visible
            .iter()
            .any(|line| line.contains("Snapshot upload failed")),
        "{visible:?}"
    );
    assert!(!visible.contains(&crate::tr!("Fehlerhaft")), "{visible:?}");
    assert!(
        !visible
            .iter()
            .any(|line| line.contains("OpenCode read transport unavailable")),
        "{visible:?}"
    );
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
        .issues
        .retain(|issue| !is_result_delivery_issue(issue));
    let output = render(&mut app);
    let visible = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        !visible
            .iter()
            .any(|line| line.contains(crate::tr!("Ergebnisübertragung ausstehend"))),
        "{visible:?}"
    );
    assert!(!visible.contains(&result_delivery_notice()), "{visible:?}");
    assert!(visible.contains(&opencode_read_notice()), "{visible:?}");
}

#[test]
fn runner_operational_failure_preserves_the_reason_without_changing_availability() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.runners[0].id;
    snapshot.runners[0].issues = vec![factory_protocol::RunnerIssue {
        retrying: Some(false),
        operation: "Command 123".into(),
        message: "Workspace storage full".into(),
    }];
    let graph = workers(&app, app.settings.project, false, now_ms());
    let node = graph
        .columns
        .iter()
        .flat_map(|(_, nodes)| nodes)
        .find(|node| node.id == runner_key(id))
        .unwrap();
    assert_eq!(node.color, GREEN);
    assert_eq!(node.status, "Online");
    assert!(node
        .problems
        .iter()
        .any(|(problem, _)| problem.contains("Workspace storage full")));
    assert!(node.detail.contains("Command 123: Workspace storage full"));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
        .issues
        .clear();
    let graph = workers(&app, app.settings.project, false, now_ms());
    let node = graph
        .columns
        .iter()
        .flat_map(|(_, nodes)| nodes)
        .find(|node| node.id == runner_key(id))
        .unwrap();
    assert_eq!(node.status, "Online");
}

#[test]
fn pending_delivery_preserves_availability_and_clears_only_its_diagnostics() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.runners[0].id;
    snapshot.runners[0].issues = vec![
        RunnerIssue {
            retrying: None,
            operation: "Result delivery 123".into(),
            message: "Factory nicht erreichbar".into(),
        },
        RunnerIssue {
            retrying: None,
            operation: "Command 123".into(),
            message: "Uploading snapshot bundle for command 123: Factory nicht erreichbar".into(),
        },
    ];
    let read = |app: &App| {
        let graph = workers(app, app.settings.project, false, now_ms());
        graph
            .columns
            .iter()
            .flat_map(|(_, nodes)| nodes)
            .find(|node| node.id == runner_key(id))
            .unwrap()
            .clone()
    };
    let node = read(&app);
    assert_eq!(node.color, GREEN);
    assert_eq!(node.status, "Online");
    assert!(node
        .problems
        .iter()
        .any(|(problem, _)| problem.contains("Result delivery 123: Factory nicht erreichbar")));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
        .issues
        .push(RunnerIssue {
            retrying: Some(false),
            operation: "Command 456".into(),
            message: "Workspace storage full".into(),
        });
    assert_eq!(read(&app).color, GREEN);
    assert!(read(&app).detail.contains("Workspace storage full"));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
        .issues
        .remove(0);
    assert_eq!(read(&app).color, GREEN);
    assert!(read(&app).detail.contains("Workspace storage full"));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
        .issues
        .clear();
    assert_eq!(read(&app).color, GREEN);
    assert_eq!(read(&app).status, "Online");
}

#[test]
fn automatic_runner_retries_and_stopped_errors_keep_their_diagnostics() {
    let mut issues = vec![
        RunnerIssue {
            retrying: None,
            operation: "Direct cleanup".into(),
            message: "HTTP 503".into(),
        },
        RunnerIssue {
            retrying: None,
            operation: "Command 123".into(),
            message: "OpenCode read transport unavailable".into(),
        },
    ];
    assert!(runner_issue_lines(&issues).any(|line| line.contains("Direct cleanup: HTTP 503")));
    issues.push(RunnerIssue {
        retrying: Some(false),
        operation: "Command 456".into(),
        message: "Workspace storage full".into(),
    });
    assert!(runner_issue_lines(&issues)
        .any(|line| line.contains("Command 456: Workspace storage full")));
    issues.clear();
    assert_eq!(runner_issue_lines(&issues).count(), 0);
    for (operation, message) in [
        ("Result delivery 123", "Factory nicht erreichbar"),
        ("Command 123", "OpenCode read transport unavailable"),
    ] {
        let issue = RunnerIssue {
            operation: operation.into(),
            message: message.into(),
            retrying: Some(false),
        };
        assert!(!is_result_delivery_issue(&issue));
        assert!(!is_opencode_read_transport_issue(&issue));
        assert_eq!(
            runner_issue_lines(&[issue]).collect::<Vec<_>>(),
            [format!("{operation}: {message}")]
        );
    }
}

#[test]
fn retry_recovery_cycles_never_show_a_red_runner() {
    let mut app = live_fixture();
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    let read = |app: &App| {
        let graph = workers(app, app.settings.project, false, now_ms());
        graph
            .columns
            .iter()
            .flat_map(|(_, nodes)| nodes)
            .find(|node| node.id == runner_key(id))
            .unwrap()
            .color
    };
    for (operation, retrying) in [
        ("Command receive", None),
        ("Command wait 123", None),
        ("Command 123", None),
        ("New retry operation", Some(true)),
    ] {
        for _ in 0..10 {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues = vec![RunnerIssue {
                operation: operation.into(),
                message: "Factory nicht erreichbar".into(),
                retrying,
            }];
            assert_eq!(read(&app), GREEN);
            Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0]
                .issues
                .clear();
            assert_eq!(read(&app), GREEN);
        }
    }
}

#[test]
fn runner_storage_failure_is_a_diagnostic_not_a_connection_state() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.runners[0].id;
    let project = app.settings.project;
    let mut usage = resource_sample();
    usage.workspace_error = Some("Workspace storage full: No space left on device".into());
    snapshot.runners[0].resources = Some(usage);
    let graph = workers(&app, project, false, now_ms());
    let node = graph
        .columns
        .iter()
        .flat_map(|(_, nodes)| nodes)
        .find(|node| node.id == runner_key(id))
        .unwrap();
    assert_eq!(node.color, GREEN);
    assert_eq!(node.status, "Online");
    assert!(node
        .problems
        .iter()
        .any(|(problem, _)| problem.contains("No space left on device")));
    assert!(node.detail.contains("No space left on device"));
}
