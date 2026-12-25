use super::*;
use factory_protocol::{ClientPresence, OpenCodeInstance};
use std::sync::Arc;

#[test]
fn infrastructure_runner_role_text_and_icon_are_visible_without_changing_status() {
    for no_intents in [false,true] {
        for online in [false,true] {
            let mut app=live_fixture();
            app.online=online;
            let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
            let runner=&mut snapshot.runners[0];
            runner.capabilities=if no_intents {
                vec![factory_protocol::NO_INTENTS_CAPABILITY.into()]
            } else {vec![]};
            let node=workers(&app,None,false,now_ms()).columns[0].1.remove(0);
            let role=crate::design::runner_role_label(no_intents);
            let icon=crate::design::runner_icon(no_intents);
            assert_eq!(node.role.as_deref(),Some(role));
            assert_eq!(node.icon,icon);
            let ctx=app.backend.context().clone();
            let mut frame=None;
            for _ in 0..2 {
                frame=Some(ctx.run(egui::RawInput {
                    screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(1360.0,900.0))),
                    ..Default::default()
                },|ctx| {egui::CentralPanel::default().show(ctx,|ui|show(ui,&mut app));}));
            }
            let shapes=frame.unwrap().shapes;
            assert!(shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text)
                if text.galley.job.text==icon)));
            let role_text=shapes.iter().find_map(|shape|match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text==role=>Some(text),
                _=>None,
            }).expect("Runner role is painted as text in Infrastructure");
            let version_text=shapes.iter().find_map(|shape|match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text==node.version
                    && text.pos.x==role_text.pos.x && text.pos.y<role_text.pos.y=>Some(text),
                _=>None,
            }).expect("version stays above role");
            assert!(version_text.pos.y+version_text.galley.size().y<role_text.pos.y);
        }
    }
}

#[test]
fn runner_role_does_not_overlap_compatibility_or_other_card_rows() {
    for scale in [1.0, 1.25, 2.0] {
        for width in [820.0, 1360.0] {
            for state in [CompatibilityState::Compatible, CompatibilityState::Limited,
                CompatibilityState::Blocked, CompatibilityState::Unknown] {
                let app = live_fixture();
                let mut topology = workers(&app, None, false, now_ms());
                topology.columns.truncate(1);
                topology.columns.push(("Server", vec![]));
                topology.columns.push(("Remote", vec![]));
                let node = &mut topology.columns[0].1[0];
                node.version = "v0.2.131 · OpenCode 2.4.1".into();
                node.compatibility = Some(Compatibility {
                    state, label: "Server kompatibel", detail: "Server-Funktionen unterstützt".into(),
                });
                node.resources = Some(resource_display(Some(&resource_sample()), true));
                let rows: Vec<_> = [&node.version, &node.status, &node.activity]
                    .into_iter().chain(node.service.iter())
                    .chain(node.sync.iter().map(|(text, _)| text))
                    .chain(node.resources.iter().flat_map(|resources| resources.lines.iter()))
                    .cloned().chain(["Server kompatibel".into()]).collect();
                let key = node.id.clone();
                let ctx = app.backend.context().clone();
                for frame in 0..2 {
                    let mut input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0))),
                        ..Default::default()
                    };
                    input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                        .native_pixels_per_point = Some(scale);
                    let mut role_bounds = Vec::new();
                    let output = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            graph(ui, "role-layout", &topology, &[], &[]);
                            let card: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new((
                                "test-overview-node", "role-layout", &key,
                            )))).unwrap();
                            // The role slot is at y=123 in 12 pt. Measure both
                            // roles/locales against the actual painted details.
                            for role in ["Nur Chats", "Chats & Intents", "Chats only"] {
                                let galley = ui.painter().layout_no_wrap(
                                    role.into(), FontId::proportional(12.0), MUTED);
                                let position = card.left_top() + Vec2::new(14.0, 123.0 - galley.size().y / 2.0);
                                role_bounds.push(galley.mesh_bounds.translate(position.to_vec2()));
                            }
                        });
                    });
                    let card: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new((
                        "test-overview-node", "role-layout", &key,
                    )))).unwrap();
                    let badge: Option<Rect> = ctx.data_mut(|d| d.get_temp(egui::Id::new((
                        "test-infrastructure-compatibility", &key,
                    ))));
                    if state != CompatibilityState::Unknown {
                        let badge = badge.expect("Compatibility retains its tooltip hit target");
                        assert!(card.contains_rect(badge));
                        assert!(role_bounds.iter().all(|role| !badge.intersects(*role)),
                            "Role and compatibility tooltip must have separate hit areas");
                    } else {
                        assert!(badge.is_none());
                    }
                    let mut checked = 0;
                    let mut row_bounds = Vec::new();
                    for shape in &output.shapes {
                        if let egui::Shape::Text(text) = &shape.shape {
                            if rows.iter().any(|row| row == text.galley.text()) {
                                let bounds = text.galley.mesh_bounds.translate(text.pos.to_vec2());
                                assert!(card.contains_rect(bounds), "Card must contain {:?}", text.galley.text());
                                assert!(role_bounds.iter().all(|role| !bounds.intersects(*role)),
                                    "scale {scale}, width {width}, frame {frame}, state {state:?}: {:?} overlaps runner role",
                                    text.galley.text());
                                assert!(row_bounds.iter().all(|other| !bounds.intersects(*other)),
                                    "Following rows must not overlap: {:?}", text.galley.text());
                                row_bounds.push(bounds);
                                checked += 1;
                            }
                        }
                    }
                    assert!(checked >= 7, "Check actual version, service, activity, sync and resource text");
                }
            }
        }
    }
}

fn resource_sample() -> factory_core::resources::ResourceUsage {
    factory_core::resources::ResourceUsage {
        logical_cpus: None,
        workspace_error: None,
        captured_unix_ms: now_ms(), host_cpu_percent: Some(79.0),
        host_memory_used_bytes: 6 * 1024 * 1024 * 1024,
        host_memory_total_bytes: 16 * 1024 * 1024 * 1024,
        process_cpu_percent: Some(125.0), process_memory_bytes: 358 * 1024 * 1024,
        own_process_memory_bytes: Some(98 * 1024 * 1024),
    }
}

#[test]
fn resource_labels_distinguish_service_host_missing_and_offline_values() {
    let usage = resource_sample();
    let display = resource_display(Some(&usage), true);
    assert_eq!(display.lines[0], "CPU 125 % · Host 79 %");
    assert_eq!(display.lines[1], "RAM 358 MiB");
    assert_eq!(display.lines[2], crate::tr!("Host-RAM: {} / {}", "6.0 GiB", "16.0 GiB"));
    let missing = resource_display(None, true);
    assert_eq!(missing.lines[0], crate::tr!("CPU / RAM: nicht verfügbar"));
    let offline = resource_display(Some(&usage), false);
    assert_eq!(offline.lines[0], crate::tr!("CPU / RAM: Stand veraltet"));
    assert!(!offline.lines.iter().any(|line| line.contains("125")));
    let mut initial = usage;
    initial.process_cpu_percent = None;
    initial.host_cpu_percent = None;
    assert_eq!(resource_display(Some(&initial), true).lines[0], "CPU — · Host —");
    initial.own_process_memory_bytes=None;
    assert_eq!(resource_display(Some(&initial), true).lines[1], "RAM 358 MiB");
    initial.process_memory_bytes = 1536 * 1024 * 1024;
    assert_eq!(resource_display(Some(&initial), true).lines[1], "RAM 1536 MiB");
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
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default()
            }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut app)); });
        }
        for node in ["server", runner.as_str()] {
            let card: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", node)))).unwrap();
            let mut previous_bottom = card.top() + 200.0;
            for line in &lines {
                let rect: Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-infrastructure-resource", node, line)))).unwrap();
                assert!(card.contains_rect(rect), "{size:?}: {line}: {card:?} / {rect:?}");
                assert!(rect.top() > previous_bottom, "Resource rows must not overlap");
                previous_bottom = rect.bottom();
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
        version:Some(env!("CARGO_PKG_VERSION").into()),
        protocol_version:Some(factory_protocol::PROTOCOL_VERSION),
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
    snapshot.runners[0].issues = vec![factory_protocol::RunnerIssue {
        retrying: None,
        operation: "Command 123".into(),
        message: "OpenCode read transport unavailable".into(),
    }, factory_protocol::RunnerIssue {
        retrying: None,
        operation: "Command polling and maintenance".into(),
        message: "Reading session: OpenCode read transport unavailable".into(),
    }, factory_protocol::RunnerIssue {
        retrying: None,
        operation: "Result delivery 123".into(),
        message: "Snapshot upload failed: HTTP 500".into(),
    }, factory_protocol::RunnerIssue {
        retrying: None,
        operation: "Command 123".into(),
        message: "Uploading snapshot bundle for command 123: Factory nicht erreichbar".into(),
    }];
    assert_eq!(runner_issue_lines(&snapshot.runners[0].issues).collect::<Vec<_>>(), [
        opencode_read_notice(), &format!("{}: {}", crate::tr!("Ergebnisübertragung ausstehend"), result_delivery_notice()),
    ]);
    crate::dialogs::RunnerEditor::open(&mut app, id, "Laptop".into(), "Online".into());
    let ctx = app.backend.context().clone();
    let render = |app: &mut App| ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
    let _ = render(&mut app); // Modal sizing pass.
    let output = render(&mut app);
    let visible = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => Some(text.galley.job.text.as_str()), _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(visible.iter().filter(|&&line| line == opencode_read_notice()).count(), 1, "{visible:?}");
    assert!(visible.contains(&crate::tr!("Ergebnisübertragung ausstehend")), "{visible:?}");
    assert!(visible.contains(&result_delivery_notice()), "{visible:?}");
    assert!(!visible.iter().any(|line| line.contains("Snapshot upload failed")), "{visible:?}");
    assert!(!visible.contains(&crate::tr!("Fehlerhaft")), "{visible:?}");
    assert!(!visible.iter().any(|line| line.contains("OpenCode read transport unavailable")), "{visible:?}");
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues
        .retain(|issue| !is_result_delivery_issue(issue));
    let output = render(&mut app);
    let visible = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(text) => Some(text.galley.job.text.as_str()), _ => None,
    }).collect::<Vec<_>>();
    assert!(!visible.iter().any(|line| line.contains(crate::tr!("Ergebnisübertragung ausstehend"))), "{visible:?}");
    assert!(!visible.contains(&result_delivery_notice()), "{visible:?}");
    assert!(visible.contains(&opencode_read_notice()), "{visible:?}");
}

#[test]
fn runner_operational_failure_is_red_and_preserves_the_reason() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.runners[0].id;
    snapshot.runners[0].issues = vec![factory_protocol::RunnerIssue {
        retrying: Some(false),
        operation: "Command 123".into(), message: "Workspace storage full".into(),
    }];
    let graph = workers(&app, app.settings.project, false, now_ms());
    let node = graph.columns.iter().flat_map(|(_, nodes)| nodes)
        .find(|node| node.id == runner_key(id)).unwrap();
    assert_eq!(node.color, RED);
    assert_eq!(node.status, crate::tr!("Fehlerhaft"));
    assert!(node.service.as_ref().unwrap().contains("Workspace storage full"));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.clear();
    let graph = workers(&app, app.settings.project, false, now_ms());
    let node = graph.columns.iter().flat_map(|(_, nodes)| nodes)
        .find(|node| node.id == runner_key(id)).unwrap();
    assert_eq!(node.status, "Online");
}

#[test]
fn pending_delivery_is_yellow_and_clears_after_recovery_without_hiding_other_errors() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.runners[0].id;
    snapshot.runners[0].issues = vec![RunnerIssue {
        retrying: None,
        operation: "Result delivery 123".into(), message: "Factory nicht erreichbar".into(),
    }, RunnerIssue {
        retrying: None,
        operation: "Command 123".into(),
        message: "Uploading snapshot bundle for command 123: Factory nicht erreichbar".into(),
    }];
    let read = |app: &App| {
        let graph = workers(app, app.settings.project, false, now_ms());
        graph.columns.iter().flat_map(|(_, nodes)| nodes)
            .find(|node| node.id == runner_key(id)).unwrap().clone()
    };
    let node = read(&app);
    assert_eq!(node.color, AMBER);
    assert_eq!(node.status, crate::tr!("Ergebnisübertragung ausstehend"));
    assert!(node.service.as_ref().unwrap().contains(result_delivery_notice()));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.push(RunnerIssue {
        retrying: Some(false),
        operation: "Command 456".into(), message: "Workspace storage full".into(),
    });
    assert_eq!(read(&app).color, RED);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.remove(0);
    assert_eq!(read(&app).color, RED);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.clear();
    assert_eq!(read(&app).color, GREEN);
    assert_eq!(read(&app).status, "Online");
}

#[test]
fn automatic_runner_retries_are_yellow_but_stopped_recovery_stays_red() {
    let mut issues = vec![RunnerIssue { retrying: None, operation: "Direct cleanup".into(), message: "HTTP 503".into() },
        RunnerIssue { retrying: None, operation: "Command 123".into(), message: "OpenCode read transport unavailable".into() }];
    assert_eq!(runner_issue_status(&issues).unwrap().1, AMBER);
    issues.push(RunnerIssue { retrying: Some(false), operation: "Command 456".into(), message: "Workspace storage full".into() });
    assert_eq!(runner_issue_status(&issues).unwrap().1, RED);
    issues.clear();
    assert!(runner_issue_status(&issues).is_none());
    for (operation, message) in [("Result delivery 123", "Factory nicht erreichbar"),
        ("Command 123", "OpenCode read transport unavailable")] {
        let issue = RunnerIssue { operation: operation.into(), message: message.into(), retrying: Some(false) };
        assert!(!is_result_delivery_issue(&issue));
        assert!(!is_opencode_read_transport_issue(&issue));
        assert_eq!(runner_issue_status(&[issue]).unwrap().1, RED);
    }
}

#[test]
fn retry_recovery_cycles_never_show_a_red_runner() {
    let mut app = live_fixture();
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    let read = |app: &App| {
        let graph = workers(app, app.settings.project, false, now_ms());
        graph.columns.iter().flat_map(|(_, nodes)| nodes)
            .find(|node| node.id == runner_key(id)).unwrap().color
    };
    for (operation, retrying) in [("Command receive", None), ("Command wait 123", None),
        ("Command 123", None), ("New retry operation", Some(true))] {
        for _ in 0..10 {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues = vec![RunnerIssue {
                operation: operation.into(), message: "Factory nicht erreichbar".into(), retrying,
            }];
            assert_eq!(read(&app), AMBER);
            Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].issues.clear();
            assert_eq!(read(&app), GREEN);
        }
    }
}

#[test]
fn runner_storage_failure_is_red_and_preserves_the_concrete_error() {
    let mut app = live_fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let id = snapshot.runners[0].id;
    let project = app.settings.project;
    let mut usage = resource_sample();
    usage.workspace_error = Some("Workspace storage full: No space left on device".into());
    snapshot.runners[0].resources = Some(usage);
    let graph = workers(&app, project, false, now_ms());
    let node = graph.columns.iter().flat_map(|(_, nodes)| nodes)
        .find(|node| node.id == runner_key(id)).unwrap();
    assert_eq!(node.color, RED);
    assert_eq!(node.status, crate::tr!("Arbeitsbereich nicht verfügbar"));
    assert!(node.service.as_ref().unwrap().contains("No space left on device"));
}

#[test]
fn runner_sync_labels_and_header_color_follow_confirmed_project_state() {
    use factory_protocol::project_sync::{ProjectStatus, RunnerStatus};
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let ctx = app.backend.context().clone();
    // Check the base color; the separate header animation test checks pulsing.
    ctx.style_mut(|style| style.animation_time = 0.0);
    let mut slot = None;
    use egui_phosphor::regular::CPU;
    let id = app.snapshot.as_ref().unwrap().runners[0].id;
    let project = app.settings.project.unwrap();
    for (frame, (behind, blocked, syncing, color, label)) in [
        (3, 0, false, AMBER, "3 Projekte hinterher"),
        (3, 1, false, AMBER, "3 Projekte hinterher · Sync blockiert"),
        (3, 1, true, BLUE, "3 Projekte hinterher · Sync blockiert · Andere Syncs laufen"),
        (3, 0, true, BLUE, "3 Projekte hinterher · Sync läuft"),
        (0, 0, false, GREEN, "Sync aktuell"),
    ].into_iter().enumerate() {
        let runner = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0];
        runner.project_sync = Some(RunnerStatus {
            projects: 3, behind, blocked, syncing,
        });
        runner.project_sync_status.insert(project, ProjectStatus {
            confirmed: behind == 0, repair_pending: blocked > 0, syncing, ..Default::default()
        });
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            time: Some((frame as f64 + 0.5) * 0.085),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let rect: Rect = ctx.data(|data| data.get_temp(egui::Id::new(("test-header-runner", id)))).unwrap();
        assert_eq!(rect, *slot.get_or_insert(rect), "Sync changes must not reflow the header");
        let painted = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if rect.contains(text.pos) && text.galley.job.text == CPU =>
                Some(text.galley.job.sections[0].format.color),
            _ => None,
        });
        assert_eq!(painted, Some(color), "{label}");
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
            if text.galley.job.text == label)), "{label}");
    }
    let runner = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0];
    runner.connection = ConnectionState::Unreachable;
    assert_eq!(workers(&app, None, false, now_ms()).columns[0].1[0].sync.as_ref().unwrap().0,
        crate::tr!("Sync zuletzt aktuell"));
}

#[test]
fn server_address_remains_visible_online_and_offline() {
    let mut app = live_fixture();
    for address in ["http://192.168.1.20:8080", "http://[::1]:8080"] {
        app.server = address.into();
        for online in [true, false] {
            app.online = online;
            let graph = infrastructure(&app, now_ms());
            let server = &graph.columns[1].1[0];
            assert_eq!(server.address.as_deref(), Some(address));
            assert_eq!(server.status, if online { "Verbunden" } else { "Offline" });
        }
    }
}

#[test]
fn infrastructure_marks_this_desktops_internet_link_behind_a_reverse_proxy() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    app.server = "https://yoloforge.trigon-media.com".into();
    app.server_peer = Some("8.8.8.8".parse().unwrap());
    let desktop_id = RequestId::new();
    app.backend.desktop_id = Some(desktop_id);
    app.clients[0].id = format!("legacy:{desktop_id}");
    app.clients[0].ip = Some("192.168.64.4".parse().unwrap());
    let mut other = app.clients[0].clone();
    other.id = format!("legacy:{}", RequestId::new());
    app.clients.push(other);
    let own_key = format!("client:legacy:{desktop_id}");
    let ctx = app.backend.context().clone();
    let input = || egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
        ..Default::default()
    };
    assert_eq!(infrastructure(&app, now_ms()).internet_client.as_deref(), Some(own_key.as_str()));
    for online in [true, false] {
        app.online = online;
        let output = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let globes = output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::epaint::Shape::Text(text)
                if text.galley.job.text == crate::connection_info::INTERNET_ICON
        ));
        assert_eq!(globes.count(), usize::from(online));
        if online {
            let compatibility = ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new((
                "test-infrastructure-compatibility-edge", &own_key, "server",
            ))));
            assert!(compatibility.is_none(), "The globe replaces the duplicate edge status");
        }
    }
    app.online = true;
    app.server_peer = Some("192.168.1.20".parse().unwrap());
    assert!(infrastructure(&app, now_ms()).internet_client.is_none());
}

#[test]
fn infrastructure_marks_the_fresh_android_internet_edge_without_a_public_ip() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let mut android = app.clients[0].clone();
    android.id = "android-test".into();
    android.name = "Android".into();
    android.ip = None;
    android.reported_internet = true;
    app.clients.push(android);
    let ctx = app.backend.context().clone();
    let input = || egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
        ..Default::default()
    };
    let badge_id = egui::Id::new(("test-infrastructure-internet-edge", "client:android-test", "server"));
    for (online, age, reported, expected) in [
        (true, 0, true, true), (true, 0, false, false),
        (true, 30_000, true, false), (false, 0, true, false),
    ] {
        app.online = online;
        app.clients[1].observed_unix_ms = now_ms() - age;
        app.clients[1].reported_internet = reported;
        ctx.data_mut(|d| d.remove::<Pos2>(badge_id));
        let output = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let globes = output.shapes.iter().filter(|shape| matches!(
            &shape.shape, egui::epaint::Shape::Text(text)
                if text.galley.job.text == crate::connection_info::INTERNET_ICON
        ));
        assert_eq!(globes.count(), usize::from(expected));
        assert_eq!(ctx.data_mut(|d| d.get_temp::<Pos2>(badge_id)).is_some(), expected);
    }
}

#[test]
fn runner_columns_and_ports_preserve_remote_and_local_routes() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    app.server = "https://factory.example".into();
    app.server_peer = Some("8.8.8.8".parse().unwrap());
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut hosted = snapshot.runners[0].clone();
    hosted.id = RunnerId::new();
    hosted.location = RunnerLocation::Server;
    hosted.connection = ConnectionState::Online;
    let hosted_key = runner_key(hosted.id);
    let mut remote = hosted.clone();
    remote.id = RunnerId::new();
    remote.location = RunnerLocation::Local;
    let remote_key = runner_key(remote.id);
    let desktop = &mut snapshot.runners[0];
    desktop.location = RunnerLocation::Local;
    desktop.connection = ConnectionState::Online;
    let desktop_key = runner_key(desktop.id);
    app.local_runners.push(crate::local_runners::fixture(desktop.id, &app.server));
    let pending = RunnerId::new();
    app.local_runners.push(crate::local_runners::fixture(pending, &app.server));
    let pending_key = runner_key(pending);
    snapshot.runners.push(remote);
    snapshot.runners.push(hosted);
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let headings: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::epaint::Shape::Text(text) => match text.galley.job.text.as_str() {
            heading @ ("Local" | "Server" | "Remote") => Some(heading),
            _ => None,
        },
        _ => None,
    }).collect();
    assert_eq!(headings, ["Local", "Server", "Remote"]);
    let route = |key: &String| ctx.data_mut(|d| d.get_temp::<Vec<Pos2>>(
        egui::Id::new(("test-infrastructure-edge-route", "server", key)),
    )).unwrap();
    let card = |key: &str| ctx.data_mut(|d| d.get_temp::<Rect>(
        egui::Id::new(("test-overview-node", "all", key)),
    )).unwrap();
    let server = card("server");
    let local = card(&desktop_key);
    for key in ["server", "client:client-test", &desktop_key, &pending_key, &remote_key, &hosted_key] {
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
            if r.rect == card(key) && r.fill == NODE_FILL.gamma_multiply(0.8))),
            "Idle infrastructure tile {key} must have a translucent fill");
    }
    assert_eq!(local.center().x, card("client:client-test").center().x);
    assert_eq!(local.center().x, card(&pending_key).center().x);
    assert!(local.right() < server.left());
    assert!(server.right() < card(&remote_key).left());
    assert_eq!(card(&remote_key).center().x, card(&hosted_key).center().x);
    let cloud = |key: &String| ctx.data_mut(|d| d.get_temp::<Rect>(
        egui::Id::new(("test-infrastructure-cloud", key)),
    ));
    assert!(cloud(&remote_key).is_some());
    assert!(cloud(&hosted_key).is_some());
    assert!(cloud(&desktop_key).is_none());
    assert!(ctx.data_mut(|d| d.get_temp::<Rect>(
        egui::Id::new(("test-infrastructure-cloud", "server")),
    )).is_some());
    let direct = route(&hosted_key);
    let remote = route(&remote_key);
    let local_route = route(&desktop_key);
    assert!(card(&hosted_key).height() > server.height(), "Runner role has its own vertical space");
    assert!(direct.iter().all(|point| point.y == direct[0].y));
    assert_eq!(direct[3].x, card(&hosted_key).left());
    assert!(card(&hosted_key).contains(direct[3]));
    assert_eq!(remote[0].x, server.right());
    assert_eq!(remote[3], card(&remote_key).left_center());
    assert_eq!(local_route[0].x, server.right());
    assert!(local_route[0].y > remote[0].y);
    assert!(local_route[1].x > server.right() && local_route[1].x < remote[1].x);
    assert!(local_route[2].y > server.bottom());
    assert_eq!(local_route[2].y, local.right_center().y);
    assert_eq!(local_route[3], local.right_center());
    assert_eq!(route(&pending_key)[3], card(&pending_key).right_center());
    let globe = |key: &String| ctx.data_mut(|d| d.get_temp::<Pos2>(
        egui::Id::new(("test-infrastructure-internet-edge", "server", key)),
    ));
    assert_eq!(globe(&hosted_key), None);
    assert_eq!(globe(&remote_key), None);
    assert_eq!(globe(&desktop_key), Some(local_route[2].lerp(local_route[3], 0.5)));
}

#[test]
fn registered_local_runner_stays_left_when_factory_is_opened_at_another_url() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    app.server = "https://factory.example".into();
    let alternate_url = "http://192.168.1.20:7432";
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let local = snapshot.runners[0].id;
    let mut remote = snapshot.runners[0].clone();
    remote.id = RunnerId::new();
    let remote_key = runner_key(remote.id);
    snapshot.runners.push(remote);
    let unregistered = RunnerId::new();
    app.local_runners.push(crate::local_runners::fixture(local, alternate_url));
    app.local_runners.push(crate::local_runners::fixture(unregistered, alternate_url));
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let card = |key: &str| ctx.data_mut(|d| d.get_temp::<Rect>(
        egui::Id::new(("test-overview-node", "all", key)),
    ));
    let local_key = runner_key(local);
    let local_card = card(&local_key).unwrap();
    let server = card("server").unwrap();
    assert!(local_card.right() < server.left());
    assert!(card(&remote_key).unwrap().left() > server.right());
    assert!(card(&runner_key(unregistered)).is_none());
    let route = ctx.data_mut(|d| d.get_temp::<Vec<Pos2>>(
        egui::Id::new(("test-infrastructure-edge-route", "server", &local_key)),
    )).unwrap();
    assert_eq!(route[0].x, server.right());
    assert_eq!(route.len(), 4);
    assert!(route[1].x > route[0].x);
    assert_eq!(route[1].y, route[0].y);
    assert_eq!(route[1].x, route[2].x);
    assert_eq!(route[2].y, local_card.center().y);
    assert_eq!(route.last(), Some(&local_card.right_center()));
    assert!(ctx.data_mut(|d| d.get_temp::<Rect>(
        egui::Id::new(("test-local-runner-remove", local)),
    )).is_none(), "Placement must not grant management on another URL");
}

#[test]
fn lower_branches_never_cross_the_earlier_branches() {
    let card = |x, row| Rect::from_center_size(
        Pos2::new(x, 136.0 + row as f32 * ROW_HEIGHT), Vec2::new(200.0, NODE_HEIGHT),
    );
    for row in 1..5 {
        let a = edge_route(card(0.0, 0), card(240.0, row), true, row, 6);
        let b = edge_route(card(0.0, 0), card(240.0, row + 1), true, row + 1, 6);
        assert!(b[0].y > a[0].y && b[1].x < a[1].x && b[3].y > a[3].y);
        let a = edge_route(card(0.0, row), card(240.0, 0), false, row, 6);
        let b = edge_route(card(0.0, row + 1), card(240.0, 0), false, row + 1, 6);
        assert!(b[0].y > a[0].y && b[1].x > a[1].x && b[3].y > a[3].y);
    }
    let col = MIN_NODE_WIDTH + LOCAL_RETURN_COLUMN_GAP;
    let server = card(col, 0);
    let nearest_remote = edge_route(server, card(2.0 * col, 5), true, 5, 6);
    for row in 0..5 {
        let a = local_runner_route(server, card(0.0, row + 2), row, 6);
        let b = local_runner_route(server, card(0.0, row + 3), row + 1, 6);
        assert!(b[0].y < a[0].y && b[1].x > a[1].x && b[2].y > a[2].y);
        assert!(a[1].x - server.right() >= 24.0);
        assert!(b[1].x < nearest_remote[1].x);
        assert_eq!(a[2].y, a[3].y);
        assert_eq!(b[2].y, b[3].y);
        assert!(b[3].y > a[3].y);
    }
}

#[test]
fn desktop_clients_show_their_own_operating_system() {
    let mut app = live_fixture();
    for os in ["Linux", "Windows", "macOS"] {
        app.clients[0].operating_system = Some(os.into());
        let graph = infrastructure(&app, now_ms());
        assert_eq!(graph.columns[0].1[0].title, format!("Desktop ({os})"));
        assert_eq!(graph.columns[0].1[0].icon, egui_phosphor::regular::DESKTOP);
    }
    app.clients[0].operating_system = None;
    assert_eq!(infrastructure(&app, now_ms()).columns[0].1[0].title, "Desktop");
    app.clients.clear();
    assert!(infrastructure(&app, now_ms()).columns[0].1[0].title
        .ends_with(&format!("({})", factory_protocol::client_operating_system())));
}

#[test]
fn runner_and_desktop_show_ips_without_desktop_id_and_leave_name_clearance() {
    let mut app = live_fixture();
    app.settings.page = crate::model::Page::Infrastructure;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.runners[0].ip = Some("2001:db8::42".parse().unwrap());
    let runner = runner_key(s.runners[0].id);
    let graph = infrastructure(&app, now_ms());
    assert_eq!(graph.columns[0].1[0].title, "Desktop");
    assert_eq!(graph.columns[0].1[0].address.as_deref(), Some("192.0.2.10 · Ping unbekannt"));
    assert!(graph.columns[0].1[0].detail.contains("client-test"));
    let worker = workers(&app, None, false, now_ms());
    assert_eq!(worker.columns[0].1[0].address.as_deref(), Some("2001:db8::42 · Ping unbekannt"));
    let ctx = app.backend.context().clone();
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
    }
    for id in [&runner, "client:client-test"] {
        let title: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-title", id)))).unwrap();
        let ip: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-ip", id)))).unwrap();
        assert!(ip.top() - title.bottom() >= 10.0);
    }
    let server: Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", "server")))).unwrap();
    let target: Pos2 = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-edge-target", "server", &runner)))).unwrap();
    assert_eq!(target, server.right_center());
}

