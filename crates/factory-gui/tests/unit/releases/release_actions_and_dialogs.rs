#[test]
fn a_direct_release_action_loads_the_form_without_starting_a_release() {
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = crate::tests::fixture();
    app.online = true;
    let project = app.settings.project.unwrap();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    let direct = Direct {
        deferred_release_command_id: None,
        follow_ups: Default::default(),
        checkout_sync: None,
        queue_wait: None,
        decision_pending: false,
        id: factory_core::CommandId::new(),
        project_id: project,
        reference: None,
        state: DirectState::Open,
        created_unix_ms: 0,
        release_agent: false,
        stream_id: None,
        root_command_id: None,
        current_command_id: None,
        selection: None,
        preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    let runner = snapshot.runners[0].id;
    app.open_direct(&direct);
    let request = app.next_request;
    let text = "Noch nicht ausgerollt: Factory und Runner benötigen die neue Version.";
    open_context_from_direct(&mut app, &direct, text);
    assert!(app.releases.pending.get(&request) == Some(&Operation::Overview(project)));
    assert!(app.releases.modal.is_none());
    let definition = Definition {
        script: "test-script".into(),
        manifest_blob: None,
        manifest: serde_json::from_value(json!({"attributes":[
            {"key":"DEPLOY_FACTORY","label":"Factory rollout","kind":"checkbox","default":false},
            {"key":"DEPLOY_RUNNER","label":"Runner rollout","kind":"checkbox","default":false},
            {"key":"DEPLOY_ANDROID","label":"Android rollout","kind":"checkbox","default":true}
        ]}))
        .unwrap(),
    };
    let overview = Overview {
        next_before: None,
        runners: vec![AvailableRunner {
            checks: Default::default(),
            id: runner,
            name: "Runner".into(),
            agent_ready: true,
            checkout: Checkout {
                project,
                branch: "main".into(),
                path: "/checkout".into(),
            },
            configuration: Configuration::Ready(definition.clone()),
        }],
        history: vec![],
        busy: false,
        validations: vec![],
        handoffs: vec![],
    };
    assert!(response(&mut app, request, &Ok(json!(overview))));
    assert_eq!(app.releases.modal, Some(project));
    assert_eq!(app.releases.drafts[&project].definition, definition);
    assert_eq!(app.releases.drafts[&project].input["DEPLOY_FACTORY"], true);
    assert_eq!(app.releases.drafts[&project].input["DEPLOY_RUNNER"], true);
    assert_eq!(app.releases.drafts[&project].input["DEPLOY_ANDROID"], false);
    // Prefills are ordinary editable inputs; no request is queued by editing.
    app.releases
        .drafts
        .get_mut(&project)
        .unwrap()
        .input
        .insert("DEPLOY_RUNNER".into(), json!(false));
    assert_eq!(
        app.releases.drafts[&project].values().unwrap()["DEPLOY_RUNNER"],
        false
    );
    app.releases.modal = None;
    let reopen = app.next_request;
    open_context_from_direct(&mut app, &direct, text);
    assert!(response(&mut app, reopen, &Ok(json!(overview))));
    assert_eq!(
        app.releases.drafts[&project].input["DEPLOY_RUNNER"], false,
        "Reopening an unconfirmed form must retain the user's edits"
    );
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(direct.id));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn new_release_stays_visible_when_runner_is_temporarily_unavailable() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
    snapshot.server_capabilities.push(CAPABILITY.into());
    let project = app.settings.project.unwrap();
    let runner = AvailableRunner {
        checks: Default::default(),
        id: snapshot.runners[0].id,
        name: "Test-Runner".into(),
        agent_ready: true,
        checkout: Checkout {
            project,
            branch: "main".into(),
            path: "/checkout".into(),
        },
        configuration: Configuration::Ready(Definition {
            script: "test-script".into(),
            manifest_blob: None,
            manifest: Manifest::default(),
        }),
    };
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let draw = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(800., 600.), events),
            |ctx| {
                let header = egui::TopBottomPanel::top("release-header")
                    .show(ctx, |ui| new_release_button(ui, app));
                let button = ctx
                    .data_mut(|d| {
                        d.get_temp::<egui::Rect>(egui::Id::new((
                            "test-icon-button",
                            crate::tr!("Neues Release"),
                        )))
                    })
                    .unwrap();
                assert!(header.response.rect.contains_rect(button));
                egui::CentralPanel::default().show(ctx, |ui| show(ui, app));
            },
        )
    };
    let button_label_rect = |output: egui::FullOutput| {
        assert!(
            !output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Neues Release"))),
            "The release list must not contain a second, text-labelled create button"
        );
        output
            .shapes
            .into_iter()
            .find_map(|shape| match shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == egui_phosphor::regular::PLUS => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                _ => None,
            })
            .expect("New release button must stay visible")
    };

    let initial_rect = button_label_rect(draw(&mut app, vec![]));
    app.releases.overviews.insert(
        project,
        Overview {
            next_before: None,
            validations: vec![],
            handoffs: vec![],
            runners: vec![runner.clone()],
            history: vec![],
            busy: true,
        },
    );
    assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
    app.releases
        .overviews
        .get_mut(&project)
        .unwrap()
        .runners
        .clear();
    assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
    let pos = initial_rect.center();
    crate::tests::assert_hover_tooltip(
        &ctx,
        pos,
        crate::tr!("Das Projekt ist pausiert. Projekt fortsetzen, um ein Release zu starten."),
        |events| draw(&mut app, events),
    );
    draw(&mut app, crate::tests::click_events(pos));
    assert_eq!(app.releases.modal, None);

    let overview = app.releases.overviews.get_mut(&project).unwrap();
    overview.busy = false;
    assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
    draw(&mut app, crate::tests::click_events(pos));
    assert_eq!(app.releases.modal, None);

    app.releases
        .overviews
        .get_mut(&project)
        .unwrap()
        .runners
        .push(runner);
    assert_eq!(button_label_rect(draw(&mut app, vec![])), initial_rect);
    draw(&mut app, crate::tests::click_events(pos));
    assert_eq!(app.releases.modal, Some(project));
}

#[test]
fn release_dialog_lists_online_runners_without_configuration_filters() {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.protocol_version = factory_protocol::PROTOCOL_VERSION;
    snapshot.server_capabilities.push(CAPABILITY.into());
    let project = app.settings.project.unwrap();
    let definition = Definition {
        script: "current".into(),
        manifest_blob: None,
        manifest: Manifest {
            runner_selection: true,
            ..Default::default()
        },
    };
    let configurations = [
        Configuration::Ready(definition.clone()),
        Configuration::Missing,
        Configuration::Invalid,
        Configuration::Ready(Definition {
            script: "older".into(),
            ..definition.clone()
        }),
    ];
    let runners = configurations
        .into_iter()
        .enumerate()
        .map(|(index, configuration)| AvailableRunner {
            id: factory_core::RunnerId::new(),
            name: format!("Online {index}"),
            configuration,
            checks: Default::default(),
            agent_ready: false,
            checkout: Checkout {
                project,
                branch: String::new(),
                path: PROJECT_CHECKOUT.into(),
            },
        })
        .collect::<Vec<_>>();
    app.releases.overviews.insert(
        project,
        Overview {
            runners: runners.clone(),
            next_before: None,
            history: vec![],
            busy: false,
            validations: vec![],
            handoffs: vec![],
        },
    );
    app.releases.drafts.insert(project, Draft::new(definition));
    app.releases.modal = Some(project);
    let ctx = egui::Context::default();
    crate::app::configure_style(&ctx);
    let draw = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900., 800.), events),
            |ctx| show_dialog(ctx, app),
        )
    };
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let (_, button) = ctx
        .data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-release-runner")))
        .unwrap();
    draw(&mut app, crate::tests::click_events(button.center()));
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let output = draw(&mut app, vec![]);
    for runner in runners {
        assert!(
            output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == runner.name)),
            "Online Runner must remain selectable: {}",
            runner.name
        );
    }
}

#[test]
fn release_runner_dropdown_uses_viewport_space_and_selects_without_scrolling() {
    for scale in [1.0, 1.5, 2.0] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        ctx.set_pixels_per_point(scale);
        ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
        let definition = Definition {
            script: "test-script".into(),
            manifest_blob: None,
            manifest: Manifest {
                runner_selection: true,
                ..Default::default()
            },
        };
        let project = ProjectId::new();
        let runners = (0..30)
            .map(|index| AvailableRunner {
                checks: Default::default(),
                id: factory_core::RunnerId::new(),
                name: format!("Runner {index:02}"),
                agent_ready: true,
                checkout: Checkout {
                    project,
                    branch: "main".into(),
                    path: "/checkout".into(),
                },
                configuration: Configuration::Ready(definition.clone()),
            })
            .collect::<Vec<_>>();
        let mut draft = Draft::new(definition);
        // Reuse the popup across resizing and option changes, including overflow.
        for (height, count) in [(620., 2), (900., 6), (420., 30), (900., 6), (620., 2)] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800., height));
            let draw = |draft: &mut Draft, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        compact_dialog(
                            ctx,
                            "runner-fixture",
                            "Neues Release",
                            "Release starten",
                            |ui| {
                                ui.label("Script-Version: test-script");
                                fields(ui, draft, &runners[..count]);
                                None
                            },
                        );
                    },
                )
            };
            for _ in 0..3 {
                draw(&mut draft, vec![]);
            }
            let (id, button) = ctx
                .data(|d| {
                    d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-release-runner"))
                })
                .unwrap();
            draw(&mut draft, crate::tests::click_events(button.center()));
            for _ in 0..3 {
                draw(&mut draft, vec![]);
            }
            let output = draw(&mut draft, vec![]);
            let (scrolling, _) = ctx
                .data(|d| {
                    d.get_temp::<(bool, egui::Rect)>(egui::Id::new(("test-row-dropdown", id)))
                })
                .unwrap();
            assert_eq!(
                scrolling,
                count == 30,
                "height={height}, count={count}, scale={scale}"
            );
            let popup = ctx.memory(|m| m.area_rect(id.with("popup"))).unwrap();
            assert!(screen.contains_rect(popup), "{screen:?} {popup:?}");
            if scrolling {
                egui::Popup::close_id(&ctx, id.with("popup"));
            } else {
                let mut last = None;
                let mut visible = 0;
                for shape in output.shapes {
                    if let egui::Shape::Text(text) = shape.shape {
                        if runners[..count]
                            .iter()
                            .any(|r| r.name == text.galley.job.text)
                        {
                            let rect = text.galley.rect.translate(text.pos.to_vec2());
                            if popup.contains_rect(rect) {
                                assert!(shape.clip_rect.contains_rect(rect), "{rect:?}");
                                last = Some(rect);
                                visible += 1;
                            }
                        }
                    }
                }
                assert_eq!(visible, count, "Every runner must fit without scrolling");
                let last = last.expect("Runner rows must be visible");
                // The row owns its tooltip: show the name once in the row
                // and exactly once more in the tooltip, never twice there.
                // A selected runner also appears in the closed selector.
                let mut hovered = draw(&mut draft, vec![egui::Event::PointerMoved(last.center())]);
                for _ in 0..8 {
                    hovered = draw(&mut draft, vec![]);
                }
                fn count_text(shape: &egui::Shape, expected: &str) -> usize {
                    match shape {
                        egui::Shape::Text(text) => usize::from(text.galley.job.text == expected),
                        egui::Shape::Vec(shapes) => {
                            shapes.iter().map(|s| count_text(s, expected)).sum()
                        }
                        _ => 0,
                    }
                }
                let name = &runners[count - 1].name;
                assert_eq!(
                    hovered
                        .shapes
                        .iter()
                        .map(|s| count_text(&s.shape, name))
                        .sum::<usize>(),
                    2 + usize::from(draft.runner == Some(runners[count - 1].id)),
                    "Runner row must have exactly one tooltip: {name}, scale={scale}"
                );
                draw(&mut draft, crate::tests::click_events(last.center()));
                assert_eq!(draft.runner, Some(runners[count - 1].id));
                assert!(!egui::Popup::is_id_open(&ctx, id.with("popup")));
            }
        }
    }
}

#[test]
fn confirmation_is_compact_in_small_and_large_windows_on_first_frame() {
    for size in [egui::vec2(420., 310.), egui::vec2(1440., 900.)] {
        let ctx = egui::Context::default();
        crate::app::configure_style(&ctx);
        let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
            compact_dialog(ctx, "fixture", "Neues Release", "Release starten", |ui| {
                ui.label("Das Release-Script wird sofort ausgeführt. Möchtest du fortfahren?");
                None
            });
        });
        let (rect, gap) = ctx.data_mut(|d| {
            (
                d.get_temp::<egui::Rect>(egui::Id::new("test-release-dialog-rect"))
                    .unwrap(),
                d.get_temp::<f32>(egui::Id::new("test-release-dialog-gap"))
                    .unwrap(),
            )
        });
        assert!(
            rect.width() <= size.x - 60.0 && rect.width() <= 490.0,
            "{rect:?}"
        );
        assert!(rect.height() < 210.0, "{rect:?}");
        assert!((10.0..45.0).contains(&gap), "{gap}");
    }
}
