#[test]
fn connected_provider_remains_in_sidebar_when_quota_route_is_missing_or_empty() {
    for failed in [false, true] {
        let mut app = crate::tests::fixture();
        let id = "factory-openai-legacy".to_string();
        app.models.factory.value = Some(FactoryModelSettings {
            reasoning: Default::default(),
            revision: factory_core::Revision(0),
            roles: RoleModels::default(),
            default_model: None,
            accesses: vec![ModelAccess {
                details: Default::default(),
                id: id.clone(),
                name: "OpenAI".into(),
                models: vec!["native-model".into()],
                transports: Default::default(),
            }],
        });
        app.models.pane.status.entry(id.clone()).or_default().value = Some(Status {
            state: "ready".into(),
        });
        let ctx = app.backend.context().clone();
        let boot = app.snapshot.as_ref().unwrap().boot_id;
        crate::ai_providers::receive(
            &mut app,
            boot,
            if failed {
                Err(crate::backend::Failure {
                    message: "HTTP 404: quota route missing".into(),
                    uncertain: false,
                })
            } else {
                Ok(Vec::new())
            },
        );
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(220.0);
                crate::ai_providers::menu(ui, &app);
            });
        });
        let (_, remaining, color) = ctx.data(|data| {
            data.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(egui::Id::new((
                "test-provider-bar",
                &id,
            )))
            .expect("Connected OpenAI must have a sidebar bar")
        });
        assert_eq!(remaining, None);
        assert_eq!(color, crate::app::MUTED);
        let labels = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(labels.contains(&"OpenAI"));
        assert!(!labels
            .iter()
            .any(|label| matches!(*label, "Keine aktiven Provider" | "No active providers")));
    }
}

#[test]
fn claude_agent_catalog_status_enables_native_model_selection() {
    let mut state = Models::default();
    let (id, path) = Provider::ClaudeAgent.new_access();
    state.factory.value = Some(FactoryModelSettings {
        reasoning: Default::default(),
        revision: factory_core::Revision(0),
        roles: RoleModels::default(),
        default_model: None,
        accesses: vec![ModelAccess {
            details: Default::default(),
            id: id.clone(),
            name: "Claude Agent".into(),
            models: vec!["opus".into()],
            transports: Default::default(),
        }],
    });
    assert_eq!(path, "/v1/model-settings/claude-agent");
    assert!(state.ready_catalog().is_empty());
    state.pane.status.entry(id).or_default().value = Some(Status {
        state: "local_only".into(),
    });
    assert_eq!(state.ready_catalog()[0].models, ["opus"]);
}

#[test]
fn provider_menu_shows_all_choices_at_full_width_without_scrolling() {
    let ctx = egui::Context::default();
    let mut pane = FactoryPane::default();
    let mut button = egui::Rect::NOTHING;
    let mut frame = |events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900.0, 600.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    button = pane.provider_picker(ui).rect;
                });
            },
        )
    };
    let _ = frame(vec![]);
    drop(frame);
    assert!(button.width() >= 250.0);
    let pos = button.center();
    let mut frame = |events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900.0, 600.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    pane.provider_picker(ui);
                });
            },
        )
    };
    let click = |pressed| egui::Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let _ = frame(vec![
        egui::Event::PointerMoved(pos),
        click(true),
        click(false),
    ]);
    let output = frame(vec![]);
    for provider in Provider::available() {
        assert!(
            output.shapes.iter().any(|s| match &s.shape {
                egui::epaint::Shape::Text(text) =>
                    text.galley.job.text == provider.label()
                        && text.galley.elided == false
                        && s.clip_rect
                            .contains_rect(text.galley.rect.translate(text.pos.to_vec2())),
                _ => false,
            }),
            "{} wasn't fully visible: {:?}",
            provider.label(),
            output
                .shapes
                .iter()
                .filter_map(|s| {
                    match &s.shape {
                        egui::epaint::Shape::Text(text)
                            if text.galley.job.text == provider.label() =>
                        {
                            Some((
                                s.clip_rect,
                                text.galley.rect.translate(text.pos.to_vec2()),
                                text.galley.elided,
                            ))
                        }
                        _ => None,
                    }
                })
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn provider_trash_requires_confirmation() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    app.access = Some(factory_protocol::AccessView {
        role: DeviceRole::Admin,
        device_id: None,
        runner_id: None,
    });
    let ctx = app.backend.context().clone();
    let frame = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900.0, 600.0), events),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show_factory(ui, app, None));
                show_add_dialog(ctx, app);
            },
        )
    };
    let click = crate::tests::click_events;
    let rect = |id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let _ = frame(&mut app, vec![]);
    let trash = rect(egui::Id::new((
        "test-icon-button",
        crate::tr!("Modellzugang löschen"),
    )));
    assert!(
        trash.top() < 220.0,
        "Access rows must sit at the top of the list: {trash:?}"
    );
    let _ = frame(&mut app, click(trash.center()));
    assert!(app.models.pane.remove_access.is_some());
    assert!(app.models.pane.remove_request.is_none());
    let _ = frame(&mut app, vec![]);
    let confirm = rect(egui::Id::new("test-model-remove-confirm"));
    let _ = frame(&mut app, click(confirm.center()));
    assert_eq!(
        app.models.pane.remove_request.as_ref().unwrap().0,
        "factory-test"
    );
    assert!(app.models.pane.remove_access.is_none());
}

#[test]
fn same_model_on_two_accounts_has_different_display_labels() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    let catalog = &mut app.models.factory.value.as_mut().unwrap().accesses;
    catalog.push(ModelAccess {
        details: Default::default(),
        id: "factory-private".into(),
        name: "OpenAI Privat".into(),
        models: vec!["demo".into()],
        transports: Default::default(),
    });
    let model = |id: &str| ModelSelection {
        access_id: id.into(),
        model_id: "demo".into(),
    };
    assert_eq!(
        label(catalog, &model("factory-test")),
        format!("demo / {}", crate::tr!("OpenAI Arbeit"))
    );
    assert_eq!(
        label(catalog, &model("factory-private")),
        "demo / OpenAI Privat"
    );
}

#[test]
fn add_access_dialog_only_asks_for_a_name_and_keeps_it_on_close() {
    let mut app = crate::tests::fixture();
    seed(&mut app, false);
    app.models.pane.naming = true;
    app.models.pane.name = "OpenAI Privat".into();
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        ctx.run(
            crate::tests::frame_input(egui::vec2(900.0, 600.0), events),
            |ctx| show_add_dialog(ctx, app),
        )
    };
    let _ = render(&mut app, vec![]);
    let text = crate::tests::frame_text(&render(&mut app, vec![]));
    assert!(text.iter().any(|s| s == "Name"));
    assert!(text
        .iter()
        .any(|s| s.contains(crate::tr!("Weiter zur Anmeldung"))));
    assert!(!text.iter().any(|s| s.contains("Modell-ID")));
    let _ = render(
        &mut app,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(!app.models.pane.naming);
    assert_eq!(app.models.pane.name, "OpenAI Privat");
    assert!(app.settings.pending.is_empty());
}
