#[test]
fn oauth_provider_edit_reauthenticates_existing_access_and_preserves_name_draft() {
    for provider in [Provider::ChatGpt, Provider::Copilot] {
        for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
            for result in [
                Ok(json!({"connected":true})),
                Ok(json!({"cancelled":true})),
                Err(crate::backend::Failure {
                    message: "Factory HTTP 503".into(),
                    uncertain: false,
                }),
            ] {
                let mut app = crate::tests::fixture();
                seed(&mut app, true);
                app.access = Some(factory_protocol::AccessView {
                    role: DeviceRole::Admin,
                    device_id: None,
                    runner_id: None,
                });
                let (id, _) = provider.new_access();
                app.models.pane = FactoryPane {
                    provider,
                    editing_access: Some(id.clone()),
                    name: "Neuer Name".into(),
                    naming: true,
                    ..Default::default()
                };
                let ctx = app.backend.context().clone();
                let frame = |app: &mut App, events| {
                    ctx.run(crate::tests::frame_input(size, events), |ctx| {
                        show_add_dialog(ctx, app)
                    })
                };
                for _ in 0..3 {
                    let _ = frame(&mut app, vec![]);
                    let (login, _) = ctx
                        .data(|d| {
                            d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-reauth"))
                        })
                        .unwrap();
                    let (save, _) = ctx
                        .data(|d| {
                            d.get_temp::<(egui::Rect, bool)>(egui::Id::new(
                                "test-provider-form-save",
                            ))
                        })
                        .unwrap();
                    assert!(login.bottom() < save.top());
                    assert!(save.bottom() <= size.y && save.right() <= size.x);
                }
                let (button, _) = ctx
                    .data(|d| {
                        d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-reauth"))
                    })
                    .unwrap();
                assert!(
                    ctx.data(
                        |d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-reauth"))
                    )
                    .unwrap()
                    .1
                );
                let pos = button.center();
                let _ = frame(
                    &mut app,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            pressed: true,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        },
                        egui::Event::PointerButton {
                            pos,
                            pressed: false,
                            button: egui::PointerButton::Primary,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
                let login = app
                    .models
                    .pane
                    .login
                    .as_mut()
                    .expect("Reauthentication must start");
                assert_eq!(login.access, id, "Must not create a replacement access");
                assert!(login.prompt.is_none());
                assert!(
                    app.models.pane.key_request.is_none(),
                    "Reauthentication is not a rename"
                );
                let _ = frame(&mut app, vec![]);
                let text = crate::tests::frame_text(&frame(&mut app, vec![]));
                assert!(
                    text.iter()
                        .any(|text| text.contains(crate::tr!("Anmeldung wird vorbereitet …"))),
                    "The OAuth dialog must replace the edit dialog: {text:?}"
                );
                assert!(!text
                    .iter()
                    .any(|text| text == crate::tr!("Erneut anmelden")));
                app.models.pane.login.as_mut().unwrap().finish = Some(999);
                app.responses.insert(999, result);
                let _ = frame(&mut app, vec![]);
                assert!(app.models.pane.login.is_none());
                assert!(app.models.pane.naming);
                assert_eq!(app.models.pane.editing_access.as_deref(), Some(id.as_str()));
                assert_eq!(app.models.pane.name, "Neuer Name");
                let _ = frame(&mut app, vec![]);
                assert_eq!(
                    app.models.pane.edit_request().unwrap().1,
                    json!({"name":"Neuer Name"})
                );
            }
        }
    }
}

#[test]
fn oauth_provider_reauthentication_requires_online_admin_and_no_pending_save() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    app.models.pane = FactoryPane {
        provider: Provider::ChatGpt,
        editing_access: Some("factory-openai-existing".into()),
        name: "Arbeit".into(),
        naming: true,
        ..Default::default()
    };
    for (online, admin, pending) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
        (true, true, false),
    ] {
        app.online = online;
        app.access = admin.then_some(factory_protocol::AccessView {
            role: DeviceRole::Admin,
            device_id: None,
            runner_id: None,
        });
        app.models.pane.key_request = pending.then_some(888);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            show_add_dialog(ctx, &mut app)
        });
        let (_, enabled) = ctx
            .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-reauth")))
            .unwrap();
        assert_eq!(enabled, online && admin && !pending);
    }
}
