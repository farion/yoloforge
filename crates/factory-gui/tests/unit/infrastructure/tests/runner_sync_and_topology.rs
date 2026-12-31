#[test]
fn runner_sync_labels_follow_git_state_while_header_color_shows_availability() {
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
        (
            3,
            1,
            true,
            BLUE,
            "3 Projekte hinterher · Sync blockiert · Andere Syncs laufen",
        ),
        (3, 0, true, BLUE, "3 Projekte hinterher · Sync läuft"),
        (0, 0, false, GREEN, "Sync aktuell"),
    ]
    .into_iter()
    .enumerate()
    {
        let runner = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0];
        runner.project_sync = Some(RunnerStatus {
            projects: 3,
            behind,
            blocked,
            syncing,
        });
        runner.project_sync_status.insert(
            project,
            ProjectStatus {
                confirmed: behind == 0,
                repair_pending: blocked > 0,
                syncing,
                ..Default::default()
            },
        );
        let output = ctx.run(
            egui::RawInput {
                time: Some((frame as f64 + 0.5) * 0.085),
                ..crate::tests::frame_input(Vec2::new(1360.0, 900.0), vec![])
            },
            |ctx| app.draw_shell(ctx),
        );
        let rect: Rect = ctx
            .data(|data| data.get_temp(egui::Id::new(("test-header-runner", id))))
            .unwrap();
        assert_eq!(
            rect,
            *slot.get_or_insert(rect),
            "Sync changes must not reflow the header"
        );
        let painted = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if rect.contains(text.pos) && text.galley.job.text == CPU => {
                Some(text.galley.job.sections[0].format.color)
            }
            _ => None,
        });
        assert_eq!(painted, Some(GREEN), "{label}");
        let graph = workers(&app, None, false, now_ms());
        let node = graph.columns[0]
            .1
            .iter()
            .find(|node| node.id == runner_key(id))
            .unwrap();
        assert_eq!(node.sync.as_ref().unwrap(), &(label.to_owned(), color));
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
            if text.galley.job.text == label)),
            "{label}"
        );
    }
    let runner = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0];
    runner.connection = ConnectionState::Unreachable;
    assert_eq!(
        workers(&app, None, false, now_ms()).columns[0].1[0]
            .sync
            .as_ref()
            .unwrap()
            .0,
        crate::tr!("Sync zuletzt aktuell")
    );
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
    let input = || crate::tests::frame_input(Vec2::new(1360.0, 900.0), vec![]);
    assert_eq!(
        infrastructure(&app, now_ms()).internet_client.as_deref(),
        Some(own_key.as_str())
    );
    for online in [true, false] {
        app.online = online;
        let output = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let globes = output.shapes.iter().filter(|shape| {
            matches!(
                &shape.shape, egui::epaint::Shape::Text(text)
                    if text.galley.job.text == crate::connection_info::INTERNET_ICON
            )
        });
        assert_eq!(globes.count(), usize::from(online));
        if online {
            let compatibility = ctx.data_mut(|d| {
                d.get_temp::<Rect>(egui::Id::new((
                    "test-infrastructure-compatibility-edge",
                    &own_key,
                    "server",
                )))
            });
            assert!(
                compatibility.is_none(),
                "The globe replaces the duplicate edge status"
            );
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
    let input = || crate::tests::frame_input(Vec2::new(1360.0, 900.0), vec![]);
    let badge_id = egui::Id::new((
        "test-infrastructure-internet-edge",
        "client:android-test",
        "server",
    ));
    for (online, age, reported, expected) in [
        (true, 0, true, true),
        (true, 0, false, false),
        (true, 30_000, true, false),
        (false, 0, true, false),
    ] {
        app.online = online;
        app.clients[1].observed_unix_ms = now_ms() - age;
        app.clients[1].reported_internet = reported;
        ctx.data_mut(|d| d.remove::<Pos2>(badge_id));
        let output = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let globes = output.shapes.iter().filter(|shape| {
            matches!(
                &shape.shape, egui::epaint::Shape::Text(text)
                    if text.galley.job.text == crate::connection_info::INTERNET_ICON
            )
        });
        assert_eq!(globes.count(), usize::from(expected));
        assert_eq!(
            ctx.data_mut(|d| d.get_temp::<Pos2>(badge_id)).is_some(),
            expected
        );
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
    app.local_runners
        .push(crate::local_runners::fixture(desktop.id, &app.server));
    let pending = RunnerId::new();
    app.local_runners
        .push(crate::local_runners::fixture(pending, &app.server));
    let pending_key = runner_key(pending);
    snapshot.runners.push(remote);
    snapshot.runners.push(hosted);
    let ctx = app.backend.context().clone();
    let output = crate::tests::shell_frame(&mut app, Vec2::new(1360.0, 900.0), vec![]);
    let headings: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) => match text.galley.job.text.as_str() {
                heading @ ("Local" | "Server" | "Remote") => Some(heading),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(headings, ["Local", "Server", "Remote"]);
    let route = |key: &String| {
        ctx.data_mut(|d| {
            d.get_temp::<Vec<Pos2>>(egui::Id::new((
                "test-infrastructure-edge-route",
                "server",
                key,
            )))
        })
        .unwrap()
    };
    let card = |key: &str| {
        ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-overview-node", "all", key))))
            .unwrap()
    };
    let server = card("server");
    let local = card(&desktop_key);
    for key in [
        "server",
        "client:client-test",
        &desktop_key,
        &pending_key,
        &remote_key,
        &hosted_key,
    ] {
        assert!(
            output
                .shapes
                .iter()
                .any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
            if r.rect == card(key) && r.fill == NODE_FILL.gamma_multiply(0.8))),
            "Idle infrastructure tile {key} must have a translucent fill"
        );
    }
    assert_eq!(local.center().x, card("client:client-test").center().x);
    assert_eq!(local.center().x, card(&pending_key).center().x);
    assert!(local.right() < server.left());
    assert!(server.right() < card(&remote_key).left());
    assert_eq!(card(&remote_key).center().x, card(&hosted_key).center().x);
    let cloud = |key: &String| {
        ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-infrastructure-cloud", key))))
    };
    assert!(cloud(&remote_key).is_some());
    assert!(cloud(&hosted_key).is_some());
    assert!(cloud(&desktop_key).is_none());
    assert!(ctx
        .data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-infrastructure-cloud", "server")),))
        .is_some());
    let direct = route(&hosted_key);
    let remote = route(&remote_key);
    let local_route = route(&desktop_key);
    assert!(
        card(&hosted_key).height() > server.height(),
        "Runner role has its own vertical space"
    );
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
    let globe = |key: &String| {
        ctx.data_mut(|d| {
            d.get_temp::<Pos2>(egui::Id::new((
                "test-infrastructure-internet-edge",
                "server",
                key,
            )))
        })
    };
    assert_eq!(globe(&hosted_key), None);
    assert_eq!(globe(&remote_key), None);
    assert_eq!(
        globe(&desktop_key),
        Some(local_route[2].lerp(local_route[3], 0.5))
    );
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
    app.local_runners
        .push(crate::local_runners::fixture(local, alternate_url));
    app.local_runners
        .push(crate::local_runners::fixture(unregistered, alternate_url));
    let ctx = app.backend.context().clone();
    crate::tests::shell_frame(&mut app, Vec2::new(1360.0, 900.0), vec![]);
    let card = |key: &str| {
        ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-overview-node", "all", key))))
    };
    let local_key = runner_key(local);
    let local_card = card(&local_key).unwrap();
    let server = card("server").unwrap();
    assert!(local_card.right() < server.left());
    assert!(card(&remote_key).unwrap().left() > server.right());
    assert!(card(&runner_key(unregistered)).is_none());
    let route = ctx
        .data_mut(|d| {
            d.get_temp::<Vec<Pos2>>(egui::Id::new((
                "test-infrastructure-edge-route",
                "server",
                &local_key,
            )))
        })
        .unwrap();
    assert_eq!(route[0].x, server.right());
    assert_eq!(route.len(), 4);
    assert!(route[1].x > route[0].x);
    assert_eq!(route[1].y, route[0].y);
    assert_eq!(route[1].x, route[2].x);
    assert_eq!(route[2].y, local_card.center().y);
    assert_eq!(route.last(), Some(&local_card.right_center()));
    assert!(
        ctx.data_mut(|d| d.get_temp::<Rect>(egui::Id::new(("test-local-runner-remove", local)),))
            .is_none(),
        "Placement must not grant management on another URL"
    );
}

#[test]
fn lower_branches_never_cross_the_earlier_branches() {
    let card = |x, row| {
        Rect::from_center_size(
            Pos2::new(x, 136.0 + row as f32 * 308.0),
            Vec2::new(200.0, 284.0),
        )
    };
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
    assert_eq!(
        infrastructure(&app, now_ms()).columns[0].1[0].title,
        "Desktop"
    );
    app.clients.clear();
    assert!(infrastructure(&app, now_ms()).columns[0].1[0]
        .title
        .ends_with(&format!(
            "({})",
            factory_protocol::client_operating_system()
        )));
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
    assert_eq!(
        graph.columns[0].1[0].address.as_deref(),
        Some("192.0.2.10 · Ping unbekannt")
    );
    assert!(graph.columns[0].1[0].detail.contains("client-test"));
    let worker = workers(&app, None, false, now_ms());
    assert_eq!(
        worker.columns[0].1[0].address.as_deref(),
        Some("2001:db8::42 · Ping unbekannt")
    );
    let ctx = app.backend.context().clone();
    for _ in 0..3 {
        crate::tests::shell_frame(&mut app, Vec2::new(1360.0, 900.0), vec![]);
    }
    for id in [&runner, "client:client-test"] {
        let title: Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-title", id))))
            .unwrap();
        let ip: Rect = ctx
            .data_mut(|d| d.get_temp(egui::Id::new(("test-infrastructure-ip", id))))
            .unwrap();
        assert!(ip.top() - title.bottom() >= 10.0);
    }
    let server: Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new(("test-overview-node", "all", "server"))))
        .unwrap();
    let target: Pos2 = ctx
        .data_mut(|d| {
            d.get_temp(egui::Id::new((
                "test-infrastructure-edge-target",
                "server",
                &runner,
            )))
        })
        .unwrap();
    assert_eq!(target, server.right_center());
}
