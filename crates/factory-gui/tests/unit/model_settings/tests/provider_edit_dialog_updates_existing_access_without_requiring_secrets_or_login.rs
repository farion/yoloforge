#[test]
fn provider_edit_dialog_updates_existing_access_without_requiring_secrets_or_login() {
    for provider in Provider::available().filter(|p| *p != Provider::ClaudeAgent) {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        app.access = Some(factory_protocol::AccessView {
            role: DeviceRole::Admin,
            device_id: None,
            runner_id: None,
        });
        let (id, _) = provider.new_access();
        let settings = app.models.factory.value.as_mut().unwrap();
        settings.accesses[0].id = id.clone();
        settings.accesses[0].name = "Arbeit".into();
        app.models.pane.status.entry(id.clone()).or_default().value = Some(Status {
            state: "ready".into(),
        });
        let ctx = app.backend.context().clone();
        let frame = |app: &mut App, events| {
            ctx.run(
                crate::tests::frame_input(egui::vec2(900.0, 700.0), events),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show_factory(ui, app, None));
                    show_add_dialog(ctx, app);
                },
            )
        };
        let click = crate::tests::click_events;
        let _ = frame(&mut app, vec![]);
        let edit = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-provider-edit", &id))))
            .unwrap();
        let _ = frame(&mut app, click(edit.center()));
        let _ = frame(&mut app, vec![]);
        assert_eq!(app.models.pane.editing_access.as_deref(), Some(id.as_str()));
        assert_eq!(app.models.pane.name, "Arbeit");
        assert!(app.models.pane.api_key.is_empty());
        assert!(app.models.pane.endpoint.is_empty());
        let (save, enabled) = ctx
            .data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save")))
            .unwrap();
        assert!(
            enabled,
            "{} must allow keeping the stored credentials",
            provider.label()
        );
        assert!(save.bottom() <= 700.0);
        assert_eq!(
            app.models.pane.edit_request(),
            Some((
                format!("/v1/model-settings/accesses/{id}"),
                json!({"name":"Arbeit"})
            ))
        );
        app.models.pane.name = "Neu".into();
        let _ = frame(&mut app, click(save.center()));
        let request = app
            .models
            .pane
            .key_request
            .expect("Save must submit the edit");
        assert!(
            app.models.pane.login.is_none(),
            "Editing must not start OAuth"
        );
        app.responses.insert(request, Ok(json!({"connected":true})));
        let _ = frame(&mut app, vec![]);
        assert!(!app.models.pane.naming);
        assert!(app.models.pane.editing_access.is_none());
        assert!(app.models.pane.api_key.is_empty());
    }
}

#[test]
fn provider_edit_payload_only_replaces_explicitly_entered_credentials() {
    let mut pane = FactoryPane {
        editing_access: Some("stable-id".into()),
        name: " Arbeit ".into(),
        ..Default::default()
    };
    assert_eq!(pane.edit_request().unwrap().1, json!({"name":"Arbeit"}));
    pane.api_key = " new-key ".into();
    pane.endpoint = " http://localhost:4000 ".into();
    let (path, body) = pane.edit_request().unwrap();
    assert_eq!(path, "/v1/model-settings/accesses/stable-id");
    assert_eq!(
        body,
        json!({"name":"Arbeit","key":"new-key","url":"http://localhost:4000"})
    );
}

#[test]
fn provider_edit_keeps_failed_draft_and_actions_visible_and_validates_names() {
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        app.access = Some(factory_protocol::AccessView {
            role: DeviceRole::Admin,
            device_id: None,
            runner_id: None,
        });
        let id = KeyModelProvider::LiteLlm.new_access_id();
        let access = &mut app.models.factory.value.as_mut().unwrap().accesses[0];
        access.id = id.clone();
        access.name = "Belegt".into();
        app.models.pane = FactoryPane {
            provider: Provider::Key(KeyModelProvider::LiteLlm),
            editing_access: Some(id.clone()),
            name: "Neue Arbeit".into(),
            api_key: "replacement-key".into(),
            endpoint: "http://localhost:4000".into(),
            naming: true,
            key_request: Some(777),
            ..Default::default()
        };
        app.responses.insert(
            777,
            Err(crate::backend::Failure {
                message: "Factory HTTP 503".into(),
                uncertain: false,
            }),
        );
        let ctx = app.backend.context().clone();
        let frame = |app: &mut App| {
            ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                show_add_dialog(ctx, app)
            })
        };
        for _ in 0..3 {
            let _ = frame(&mut app);
            let (save, _) = ctx
                .data(|d| {
                    d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))
                })
                .unwrap();
            let body = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-provider-form-body")))
                .unwrap();
            assert!(body.bottom() <= save.top());
            assert!(save.bottom() <= size.y && save.right() <= size.x);
        }
        assert!(ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap().1);
        assert!(app.models.pane.naming);
        assert!(app.models.pane.key_request.is_none());
        assert_eq!(app.models.pane.name, "Neue Arbeit");
        assert_eq!(app.models.pane.api_key, "replacement-key");
        assert_eq!(app.models.pane.endpoint, "http://localhost:4000");
        app.models
            .factory
            .value
            .as_mut()
            .unwrap()
            .accesses
            .push(ModelAccess {
                details: Default::default(),
                id: "another".into(),
                name: "Privat".into(),
                models: vec![],
                transports: Default::default(),
            });
        app.models.pane.name = "pRiVaT".into();
        let _ = frame(&mut app);
        let enabled = || {
            ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save")))
                .unwrap()
                .1
        };
        assert!(!enabled(), "Another access's name must not be reused");
        app.models.pane.name = "Belegt".into();
        let _ = frame(&mut app);
        assert!(enabled(), "The edited access's own name is valid");
        app.access = None;
        let _ = frame(&mut app);
        assert!(!enabled(), "Only admins can save provider edits");
        assert_eq!(app.models.pane.editing_access.as_deref(), Some(id.as_str()));
    }
}

#[test]
fn claude_saved_consent_without_catalog_can_be_saved_again() {
    let mut app = crate::tests::fixture();
    app.access = Some(factory_protocol::AccessView {
        role: DeviceRole::Admin,
        device_id: None,
        runner_id: None,
    });
    app.server = crate::persistence::LOCAL_FACTORY_URL.into();
    app.settings.local_factory_claude_login = Some(std::path::PathBuf::from("C:/claude"));
    let mut pane = FactoryPane {
        provider: Provider::ClaudeAgent,
        name: "Claude Arbeit".into(),
        naming: true,
        ..Default::default()
    };
    pane.claude_options.value = Some(ClaudeRunnerOptions {
        selected: None,
        factory_granted: false,
        runners: vec![],
    });
    let ctx = app.backend.context().clone();
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            pane.show_key_dialog(ctx, &mut app)
        });
    }
    let (_, enabled) = ctx
        .data(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save")))
        .unwrap();
    assert!(
        enabled,
        "Persisted consent must not block retrying provider registration"
    );
    assert!(pane.claude_source().is_none());
}

#[test]
fn claude_registration_completion_clears_form_and_displays_pending_provider() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    app.access = Some(factory_protocol::AccessView {
        role: DeviceRole::Admin,
        device_id: None,
        runner_id: None,
    });
    app.models.pane.provider = Provider::ClaudeAgent;
    app.models.pane.name = "Claude Arbeit".into();
    app.models.pane.naming = true;
    app.models.pane.key_request = Some(123);
    app.responses
        .insert(123, Ok(json!({"connected":true,"automatic_default":null})));
    let ctx = app.backend.context().clone();
    show_add_dialog(&ctx, &mut app);
    assert!(app.models.pane.name.is_empty());
    assert!(!app.models.pane.naming);
    assert!(app.models.pane.key_request.is_none());
    let mut settings = app.models.factory.value.clone().unwrap();
    settings.accesses.push(ModelAccess {
        details: Default::default(),
        id: CLAUDE_AGENT_ACCESS.into(),
        name: "Claude Arbeit".into(),
        models: vec![],
        transports: Default::default(),
    });
    assert!(app.models.factory.request.is_none());
    let boot = app.snapshot.as_ref().unwrap().boot_id;
    receive_global(
        &mut app,
        boot,
        crate::backend::GlobalModels {
            setup: Ok(json!({"managed":true})),
            settings: Some(Ok(settings.clone())),
            statuses: Default::default(),
            errors: Default::default(),
        },
    );
    let mut pane = std::mem::take(&mut app.models.pane);
    pane.claude_options.value = Some(ClaudeRunnerOptions {
        selected: None,
        factory_granted: false,
        runners: vec![],
    });
    let mut text = vec![];
    for shape in ctx
        .run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                pane.show_providers(ui, &mut app, &settings, true, None)
            });
        })
        .shapes
    {
        crate::tests::shape_text(&shape.shape, &mut text);
    }
    assert!(
        text.iter().any(|text| text.contains("Claude Arbeit")),
        "{text:?}"
    );
    assert!(
        text.iter()
            .any(|text| text.contains(crate::tr!("Wartet auf Claude-Modelle eines Runners."))),
        "{text:?}"
    );
}

#[test]
fn claude_grants_advance_one_at_a_time_and_stop_after_a_concrete_error() {
    let mut app = crate::tests::fixture();
    let first = RunnerId::new();
    let second = RunnerId::new();
    app.models.pane.claude_save = Some(ClaudeSave {
        server: app.server.clone(),
        name: "Claude".into(),
        login: None,
        runners: [first, second].into(),
        awaiting_runner: true,
    });
    claude_runner_result(&mut app, &crate::local_runners::Outcome::Finished(None));
    let saving = app.models.pane.claude_save.as_mut().unwrap();
    assert_eq!(saving.runners, [second]);
    assert!(!saving.awaiting_runner);
    saving.awaiting_runner = true;
    claude_runner_result(
        &mut app,
        &crate::local_runners::Outcome::Failed {
            diagnostic: "Runner port already in use".into(),
            message: None,
        },
    );
    assert!(app.models.pane.claude_save.is_none());
}

#[test]
fn claude_dialog_puts_consent_below_name_and_keeps_actions_outside_scroll_area() {
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut pane = FactoryPane {
            provider: Provider::ClaudeAgent,
            name: "Claude".into(),
            naming: true,
            ..Default::default()
        };
        pane.claude_options.value = Some(ClaudeRunnerOptions {
            selected: None,
            factory_granted: false,
            runners: (0..12)
                .map(|i| ClaudeRunner {
                    id: RunnerId::new(),
                    name: format!("Remote Runner {i}"),
                    online: false,
                    catalog_ready: false,
                    models: vec![],
                })
                .collect(),
        });
        for _ in 0..3 {
            let _ = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                pane.show_key_dialog(ctx, &mut app)
            });
            let rect = |id| {
                ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id)))
                    .unwrap()
            };
            let name = rect("test-provider-form-name");
            let explanation = rect("test-claude-explanation");
            let body = rect("test-provider-form-body");
            let save = rect("test-settings-save");
            let cancel = rect("test-provider-form-cancel");
            assert!(name.bottom() <= explanation.top());
            assert!(body.bottom() <= save.top(), "{body:?} {save:?}");
            assert!(cancel.right() <= save.left());
            assert!(save.bottom() <= size.y && save.right() <= size.x);
        }
        assert!(app.settings.local_factory_claude_login.is_none());
        assert!(pane.claude_save.is_none()); // Rendering alone never grants consent.
    }
}

use super::*;

fn setup_wizard_frame(app: &mut App) -> (Vec<String>, bool) {
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| show_setup_wizard(ui, app, 600.0));
    });
    let (_, next) = ctx.data(|data| {
        data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-model-setup-next"))
            .unwrap()
    });
    (crate::tests::frame_text(&output), next)
}

#[test]
fn setup_wizard_hides_claude_default_until_factory_consent_is_active() {
    let mut app = crate::tests::fixture();
    app.access = Some(factory_protocol::AccessView {
        role: DeviceRole::Admin,
        device_id: None,
        runner_id: None,
    });
    seed(&mut app, false);
    let claude = ModelAccess {
        details: Default::default(),
        id: CLAUDE_AGENT_ACCESS.into(),
        name: "Claude".into(),
        models: vec!["opus".into()],
        transports: Default::default(),
    };
    app.models
        .factory
        .value
        .as_mut()
        .unwrap()
        .accesses
        .push(claude.clone());
    app.models.pane.status.entry(claude.id).or_default().value = Some(Status {
        state: "ready".into(),
    });
    app.models.setup_access_connected = true;
    app.server = crate::persistence::LOCAL_FACTORY_URL.into();
    app.settings.local_factory_claude_login = Some("/claude".into());
    let draw = |app: &mut App, granted: Option<bool>| {
        app.models.pane.claude_options.value = granted.map(|factory_granted| ClaudeRunnerOptions {
            selected: None,
            runners: vec![],
            factory_granted,
        });
        app.models.pane.draft = None;
        if let Some(settings) = &mut app.models.factory.value {
            settings.default_model = Some(ModelSelection {
                access_id: CLAUDE_AGENT_ACCESS.into(),
                model_id: "opus".into(),
            });
        }
        let (text, next) = setup_wizard_frame(app);
        (
            text,
            app.models
                .pane
                .draft
                .as_ref()
                .and_then(|draft| draft.default_model.clone()),
            next,
        )
    };
    let (text, chosen, _) = draw(&mut app, Some(false));
    assert!(
        text.iter()
            .any(|s| s.contains("erst nach einem Neustart von YoloForge")),
        "{text:?}"
    );
    assert!(chosen.is_none());
    let (text, chosen, next) = draw(&mut app, Some(true));
    assert!(!text.iter().any(|s| s.contains("Neustart")));
    assert_eq!(chosen.unwrap().access_id, CLAUDE_AGENT_ACCESS);
    assert!(next);
    let (_, chosen, next) = draw(&mut app, None);
    assert_eq!(chosen.unwrap().access_id, CLAUDE_AGENT_ACCESS);
    assert!(
        !next,
        "Claude stays unconfirmed until the Factory consent is known"
    );
    app.settings.local_factory_claude_login = None;
    let (text, _, _) = draw(&mut app, Some(false));
    assert!(
        text.iter().any(|s| s.contains("--claude-agent-config-dir")),
        "{text:?}"
    );
}

#[test]
fn setup_wizard_blocks_claude_after_consent_query_failure_and_recovers() {
    let mut app = crate::tests::fixture();
    app.access = Some(factory_protocol::AccessView {
        role: DeviceRole::Admin,
        device_id: None,
        runner_id: None,
    });
    seed(&mut app, false);
    let other = app.models.factory.value.as_ref().unwrap().accesses[0]
        .id
        .clone();
    app.models
        .factory
        .value
        .as_mut()
        .unwrap()
        .accesses
        .push(ModelAccess {
            details: Default::default(),
            id: CLAUDE_AGENT_ACCESS.into(),
            name: "Claude".into(),
            models: vec!["opus".into()],
            transports: Default::default(),
        });
    app.models
        .pane
        .status
        .entry(CLAUDE_AGENT_ACCESS.into())
        .or_default()
        .value = Some(Status {
        state: "ready".into(),
    });
    app.models.setup_access_connected = true;
    let draw = |app: &mut App, access: &str| {
        app.models.pane.draft = None;
        app.models.factory.value.as_mut().unwrap().default_model = Some(ModelSelection {
            access_id: access.into(),
            model_id: if access == CLAUDE_AGENT_ACCESS {
                "opus"
            } else {
                "demo"
            }
            .into(),
        });
        let (text, next) = setup_wizard_frame(app);
        (text, next)
    };
    // A failed refresh must also block a previously granted, cached consent.
    for granted in [None, Some(true)] {
        app.models.pane.claude_options.value = granted.map(|factory_granted| ClaudeRunnerOptions {
            selected: None,
            runners: vec![],
            factory_granted,
        });
        app.models.pane.claude_options.request = Some(71);
        app.models.pane.claude_refresh = Some(Instant::now() + Duration::from_secs(5));
        app.responses.insert(
            71,
            Err(crate::backend::Failure {
                message: "Factory HTTP 503".into(),
                uncertain: false,
            }),
        );
        let (text, next) = draw(&mut app, CLAUDE_AGENT_ACCESS);
        assert!(
            !next,
            "A failed consent query must not permit saving Claude"
        );
        assert!(
            text.iter()
                .any(|s| s.contains("Factory HTTP 503") && s.contains("automatisch erneut")),
            "{text:?}"
        );
        assert!(draw(&mut app, &other).1, "Other providers remain usable");
    }
    // The existing refresh retries automatically, clearing the error while loading.
    app.models.pane.claude_refresh = None;
    assert!(!draw(&mut app, CLAUDE_AGENT_ACCESS).1);
    assert!(app.models.pane.claude_options.error.is_none());
    let request = app.models.pane.claude_options.request.unwrap();
    app.responses.insert(
        request,
        Ok(json!({ "selected": null, "runners": [], "factory_granted": true })),
    );
    assert!(
        draw(&mut app, CLAUDE_AGENT_ACCESS).1,
        "A successful retry enables Claude again"
    );
}
