#[test]
fn provider_edit_dialog_updates_existing_access_without_requiring_secrets_or_login() {
    for provider in Provider::available().filter(|p| *p != Provider::ClaudeAgent) {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        let (id, _) = provider.new_access();
        let settings = app.models.factory.value.as_mut().unwrap();
        settings.accesses[0].id = id.clone();
        settings.accesses[0].name = "Arbeit".into();
        app.models.pane.status.entry(id.clone()).or_default().value = Some(Status { state: "ready".into() });
        let ctx = app.backend.context().clone();
        let frame = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
            events, ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show_factory(ui, app, None));
            show_add_dialog(ctx, app);
        });
        let click = |pos| vec![egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, pressed: true, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, pressed: false, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE }];
        let _ = frame(&mut app, vec![]);
        let edit = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-provider-edit", &id)))).unwrap();
        let _ = frame(&mut app, click(edit.center()));
        let _ = frame(&mut app, vec![]);
        assert_eq!(app.models.pane.editing_access.as_deref(), Some(id.as_str()));
        assert_eq!(app.models.pane.name, "Arbeit");
        assert!(app.models.pane.api_key.is_empty());
        assert!(app.models.pane.endpoint.is_empty());
        let (save, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap();
        assert!(enabled, "{} must allow keeping the stored credentials", provider.label());
        assert!(save.bottom() <= 700.0);
        assert_eq!(app.models.pane.edit_request(), Some((format!("/v1/model-settings/accesses/{id}"), json!({"name":"Arbeit"}))));
        app.models.pane.name = "Neu".into();
        let _ = frame(&mut app, click(save.center()));
        let request = app.models.pane.key_request.expect("Save must submit the edit");
        assert!(app.models.pane.login.is_none(), "Editing must not start OAuth");
        app.responses.insert(request, Ok(json!({"connected":true})));
        let _ = frame(&mut app, vec![]);
        assert!(!app.models.pane.naming);
        assert!(app.models.pane.editing_access.is_none());
        assert!(app.models.pane.api_key.is_empty());
    }
}

#[test]
fn provider_edit_payload_only_replaces_explicitly_entered_credentials() {
    let mut pane = FactoryPane { editing_access: Some("stable-id".into()),
        name: " Arbeit ".into(), ..Default::default() };
    assert_eq!(pane.edit_request().unwrap().1, json!({"name":"Arbeit"}));
    pane.api_key = " new-key ".into();
    pane.endpoint = " http://localhost:4000 ".into();
    let (path, body) = pane.edit_request().unwrap();
    assert_eq!(path, "/v1/model-settings/accesses/stable-id");
    assert_eq!(body, json!({"name":"Arbeit","key":"new-key","url":"http://localhost:4000"}));
}

#[test]
fn provider_edit_keeps_failed_draft_and_actions_visible_and_validates_names() {
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        seed(&mut app, true);
        app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        let id = KeyModelProvider::LiteLlm.new_access_id();
        let access = &mut app.models.factory.value.as_mut().unwrap().accesses[0];
        access.id = id.clone();
        access.name = "Belegt".into();
        app.models.pane = FactoryPane {
            provider: Provider::Key(KeyModelProvider::LiteLlm), editing_access: Some(id.clone()),
            name: "Neue Arbeit".into(), api_key: "replacement-key".into(),
            endpoint: "http://localhost:4000".into(), naming: true, key_request: Some(777),
            ..Default::default()
        };
        app.responses.insert(777, Err(crate::backend::Failure {
            message: "Factory HTTP 503".into(), uncertain: false,
        }));
        let ctx = app.backend.context().clone();
        let frame = |app: &mut App| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| show_add_dialog(ctx, app));
        for _ in 0..3 {
            let _ = frame(&mut app);
            let (save, _) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap();
            let body = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-provider-form-body"))).unwrap();
            assert!(body.bottom() <= save.top());
            assert!(save.bottom() <= size.y && save.right() <= size.x);
        }
        assert!(ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap().1);
        assert!(app.models.pane.naming);
        assert!(app.models.pane.key_request.is_none());
        assert_eq!(app.models.pane.name, "Neue Arbeit");
        assert_eq!(app.models.pane.api_key, "replacement-key");
        assert_eq!(app.models.pane.endpoint, "http://localhost:4000");
        app.models.factory.value.as_mut().unwrap().accesses.push(ModelAccess { details: Default::default(),
            id: "another".into(), name: "Privat".into(), models: vec![], transports: Default::default(),
        });
        app.models.pane.name = "pRiVaT".into();
        let _ = frame(&mut app);
        let enabled = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-provider-form-save"))).unwrap().1;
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
    app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
    app.server = crate::persistence::LOCAL_FACTORY_URL.into();
    app.settings.local_factory_claude_login = Some(std::path::PathBuf::from("C:/claude"));
    let mut pane = FactoryPane { provider: Provider::ClaudeAgent,
        name: "Claude Arbeit".into(), naming: true, ..Default::default() };
    pane.claude_options.value = Some(ClaudeRunnerOptions {
        selected: None, factory_granted: false, runners: vec![],
    });
    let ctx = app.backend.context().clone();
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| pane.show_key_dialog(ctx, &mut app));
    }
    let (_, enabled) = ctx.data(|data| data.get_temp::<(egui::Rect, bool)>(
        egui::Id::new("test-provider-form-save"))).unwrap();
    assert!(enabled, "Persisted consent must not block retrying provider registration");
    assert!(pane.claude_source().is_none());
}

#[test]
fn claude_registration_completion_clears_form_and_displays_pending_provider() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
    app.models.pane.provider = Provider::ClaudeAgent;
    app.models.pane.name = "Claude Arbeit".into();
    app.models.pane.naming = true;
    app.models.pane.key_request = Some(123);
    app.responses.insert(123, Ok(json!({"connected":true,"automatic_default":null})));
    let ctx = app.backend.context().clone();
    show_add_dialog(&ctx, &mut app);
    assert!(app.models.pane.name.is_empty());
    assert!(!app.models.pane.naming);
    assert!(app.models.pane.key_request.is_none());
    let mut settings = app.models.factory.value.clone().unwrap();
    settings.accesses.push(ModelAccess { details: Default::default(), id: CLAUDE_AGENT_ACCESS.into(), name: "Claude Arbeit".into(),
        models: vec![], transports: Default::default() });
    assert!(app.models.factory.request.is_none());
    let boot=app.snapshot.as_ref().unwrap().boot_id;
    receive_global(&mut app,boot,crate::backend::GlobalModels {
        setup:Ok(json!({"managed":true})),settings:Some(Ok(settings.clone())),statuses:Default::default(),
        errors:Default::default(),
    });
    let mut pane = std::mem::take(&mut app.models.pane);
    pane.claude_options.value = Some(ClaudeRunnerOptions {
        selected: None, factory_granted: false, runners: vec![],
    });
    let mut text = vec![];
    for shape in ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui|
            pane.show_providers(ui, &mut app, &settings, true, None));
    }).shapes {
        crate::tests::shape_text(&shape.shape, &mut text);
    }
    assert!(text.iter().any(|text| text.contains("Claude Arbeit")), "{text:?}");
    assert!(text.iter().any(|text| text.contains(crate::tr!("Wartet auf Claude-Modelle eines Runners."))), "{text:?}");
}

#[test]
fn claude_grants_advance_one_at_a_time_and_stop_after_a_concrete_error() {
    let mut app = crate::tests::fixture();
    let first = RunnerId::new();
    let second = RunnerId::new();
    app.models.pane.claude_save = Some(ClaudeSave {
        server: app.server.clone(), name: "Claude".into(), login: None,
        runners: [first, second].into(), awaiting_runner: true,
    });
    claude_runner_result(&mut app, &crate::local_runners::Outcome::Finished(None));
    let saving = app.models.pane.claude_save.as_mut().unwrap();
    assert_eq!(saving.runners, [second]);
    assert!(!saving.awaiting_runner);
    saving.awaiting_runner = true;
    claude_runner_result(&mut app, &crate::local_runners::Outcome::Failed {
        diagnostic: "Runner port already in use".into(), message: None,
    });
    assert!(app.models.pane.claude_save.is_none());
}

#[test]
fn claude_dialog_puts_consent_below_name_and_keeps_actions_outside_scroll_area() {
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let mut pane = FactoryPane { provider: Provider::ClaudeAgent,
            name: "Claude".into(), naming: true, ..Default::default() };
        pane.claude_options.value = Some(ClaudeRunnerOptions {
            selected: None, factory_granted: false,
            runners: (0..12).map(|i| ClaudeRunner {
                id: RunnerId::new(), name: format!("Remote Runner {i}"), online: false,
                catalog_ready: false, models: vec![],
            }).collect(),
        });
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| pane.show_key_dialog(ctx, &mut app));
            let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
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

#[test]
fn setup_wizard_hides_claude_default_until_factory_consent_is_active() {
    let mut app = crate::tests::fixture();
    app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
    seed(&mut app, false);
    let claude = ModelAccess { details: Default::default(), id: CLAUDE_AGENT_ACCESS.into(), name: "Claude".into(), models: vec!["opus".into()], transports: Default::default() };
    app.models.factory.value.as_mut().unwrap().accesses.push(claude.clone());
    app.models.pane.status.entry(claude.id).or_default().value = Some(Status { state: "ready".into() });
    app.models.setup_access_connected = true;
    app.server = crate::persistence::LOCAL_FACTORY_URL.into();
    app.settings.local_factory_claude_login = Some("/claude".into());
    let draw = |app: &mut App, granted: Option<bool>| {
        app.models.pane.claude_options.value = granted.map(|factory_granted| ClaudeRunnerOptions { selected: None, runners: vec![], factory_granted });
        app.models.pane.draft = None;
        if let Some(settings) = &mut app.models.factory.value {
            settings.default_model = Some(ModelSelection { access_id: CLAUDE_AGENT_ACCESS.into(), model_id: "opus".into() });
        }
        let mut text = vec![];
        for shape in app.backend.context().clone().run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show_setup_wizard(ui, app, 600.0));
        }).shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        let next = app.backend.context().data_mut(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-model-setup-next"))).unwrap().1;
        (text, app.models.pane.draft.as_ref().and_then(|draft| draft.default_model.clone()), next)
    };
    let (text, chosen, _) = draw(&mut app, Some(false));
    assert!(text.iter().any(|s| s.contains("erst nach einem Neustart von YoloForge")), "{text:?}");
    assert!(chosen.is_none());
    let (text, chosen, next) = draw(&mut app, Some(true));
    assert!(!text.iter().any(|s| s.contains("Neustart")));
    assert_eq!(chosen.unwrap().access_id, CLAUDE_AGENT_ACCESS);
    assert!(next);
    let (_, chosen, next) = draw(&mut app, None);
    assert_eq!(chosen.unwrap().access_id, CLAUDE_AGENT_ACCESS);
    assert!(!next, "Claude stays unconfirmed until the Factory consent is known");
    app.settings.local_factory_claude_login = None;
    let (text, _, _) = draw(&mut app, Some(false));
    assert!(text.iter().any(|s| s.contains("--claude-agent-config-dir")), "{text:?}");
}

#[test]
fn setup_wizard_blocks_claude_after_consent_query_failure_and_recovers() {
    let mut app = crate::tests::fixture();
    app.access = Some(factory_protocol::AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
    seed(&mut app, false);
    let other = app.models.factory.value.as_ref().unwrap().accesses[0].id.clone();
    app.models.factory.value.as_mut().unwrap().accesses.push(ModelAccess { details: Default::default(),
        id: CLAUDE_AGENT_ACCESS.into(), name: "Claude".into(), models: vec!["opus".into()], transports: Default::default(),
    });
    app.models.pane.status.entry(CLAUDE_AGENT_ACCESS.into()).or_default().value = Some(Status { state: "ready".into() });
    app.models.setup_access_connected = true;
    let draw = |app: &mut App, access: &str| {
        app.models.pane.draft = None;
        app.models.factory.value.as_mut().unwrap().default_model = Some(ModelSelection {
            access_id: access.into(), model_id: if access == CLAUDE_AGENT_ACCESS { "opus" } else { "demo" }.into(),
        });
        let mut text = vec![];
        for shape in app.backend.context().clone().run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show_setup_wizard(ui, app, 600.0));
        }).shapes { crate::tests::shape_text(&shape.shape, &mut text); }
        let next = app.backend.context().data_mut(|data| data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-model-setup-next"))).unwrap().1;
        (text, next)
    };
    // A failed refresh must also block a previously granted, cached consent.
    for granted in [None, Some(true)] {
        app.models.pane.claude_options.value = granted.map(|factory_granted| ClaudeRunnerOptions {
            selected: None, runners: vec![], factory_granted,
        });
        app.models.pane.claude_options.request = Some(71);
        app.models.pane.claude_refresh = Some(Instant::now() + Duration::from_secs(5));
        app.responses.insert(71, Err(crate::backend::Failure { message: "Factory HTTP 503".into(), uncertain: false }));
        let (text, next) = draw(&mut app, CLAUDE_AGENT_ACCESS);
        assert!(!next, "A failed consent query must not permit saving Claude");
        assert!(text.iter().any(|s| s.contains("Factory HTTP 503") && s.contains("automatisch erneut")), "{text:?}");
        assert!(draw(&mut app, &other).1, "Other providers remain usable");
    }
    // The existing refresh retries automatically, clearing the error while loading.
    app.models.pane.claude_refresh = None;
    assert!(!draw(&mut app, CLAUDE_AGENT_ACCESS).1);
    assert!(app.models.pane.claude_options.error.is_none());
    let request = app.models.pane.claude_options.request.unwrap();
    app.responses.insert(request, Ok(json!({ "selected": null, "runners": [], "factory_granted": true })));
    assert!(draw(&mut app, CLAUDE_AGENT_ACCESS).1, "A successful retry enables Claude again");
}

#[test]
fn rejected_default_models_show_the_factory_reason() {
    let mut app = crate::tests::fixture();
    let mut pane = FactoryPane { save: Some(7), ..Default::default() };
    app.responses.insert(7, Err(crate::backend::Failure {
        message: "Claude Agent als Merger oder Standardmodell: factoryd lokal mit --claude-agent-config-dir starten (Factory HTTP 400)".into(),
        uncertain: false }));
    let mut factory = Load::default();
    pane.settle_defaults(&mut app, &mut factory);
    assert!(app.notices.iter().any(|notice| notice.0.contains("--claude-agent-config-dir")));
}

#[test]
fn defaults_conflict_only_reapplies_user_changed_fields() {
    let model = |id: &str| ModelSelection { access_id: "test".into(), model_id: id.into() };
    let base = FactoryModelSettings { reasoning: Default::default(), revision: factory_core::Revision(1), default_model: Some(model("base")), roles: Default::default(), accesses: vec![] };
    let mut draft = base.clone();
    draft.default_model = Some(model("user-default"));
    draft.roles.reviewer = Some(model("user-reviewer"));
    let mut latest = base.clone();
    latest.revision = factory_core::Revision(2);
    latest.roles.implementer = Some(model("remote-implementer"));
    latest.roles.merger = Some(model("remote-merger"));
    let merged = merge_defaults(&base, &draft, latest.clone());
    assert_eq!(merged.revision, latest.revision);
    assert_eq!(merged.default_model, draft.default_model);
    assert_eq!(merged.roles.reviewer, draft.roles.reviewer);
    assert_eq!(merged.roles.implementer, latest.roles.implementer);
    assert_eq!(merged.roles.merger, latest.roles.merger);
}

#[test]
fn device_login_opens_browser_once_and_starts_waiting_automatically() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut pane = FactoryPane::default();
    pane.login = Some(Login {
        access: "factory-test".into(),
        begin: 123,
        prompt: None,
        code: String::new(),
        finish: None,
        cancelling: false,
        checking: false,
    });
    app.responses.insert(
        123,
        Ok(json!({
            "attemptID":"demo","url":"https://auth.openai.com/codex/device",
            "instructions":"Enter code: DEMO-CODE","mode":"auto"
        })),
    );
    let frame = ctx.run(egui::RawInput::default(), |ctx| {
        pane.show_login(ctx, &mut app)
    });
    assert_eq!(
        frame
            .platform_output
            .commands
            .iter()
            .filter(|command| matches!(command, egui::OutputCommand::OpenUrl(_)))
            .count(),
        1
    );
    let finish = pane
        .login
        .as_ref()
        .unwrap()
        .finish
        .expect("automatic OAuth completion");
    assert!(app.in_flight.contains(&finish));
    assert_eq!(app.settings.pending[0].body, json!({"attempt_id":"demo"}));
    let frame = ctx.run(egui::RawInput::default(), |ctx| {
        pane.show_login(ctx, &mut app)
    });
    assert!(!frame
        .platform_output
        .commands
        .iter()
        .any(|command| matches!(command, egui::OutputCommand::OpenUrl(_))));
    assert_eq!(pane.login.as_ref().unwrap().finish, Some(finish));
    let button: egui::Rect = ctx
        .data_mut(|data| {
            data.get_temp(egui::Id::new(("test-icon-button", crate::tr!("Code kopieren"))))
        })
        .unwrap();
    let pos = button.center();
    let frame = ctx.run(
        egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        },
        |ctx| pane.show_login(ctx, &mut app),
    );
    assert!(frame.platform_output.commands.iter().any(
        |command| matches!(command, egui::OutputCommand::CopyText(code) if code == "DEMO-CODE")
    ));
}

#[test]
fn memorizer_and_merger_model_selections_are_accessible_in_factory_and_project_settings() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    let project = app.project().unwrap().id;
    app.models.projects.entry(project).or_default().value = Some(ProjectModelSettings { reasoning: Default::default(),
        revision: factory_core::Revision(1),
        roles: RoleModels::default(),
    });
    let ctx = app.backend.context().clone();
    for (mut pane, section) in [
        (ProjectSettings::factory(), ProjectSection::DefaultModels),
        (ProjectSettings::new(project), ProjectSection::Models),
    ] {
        pane.selected = section;
        let mut visible = std::collections::BTreeSet::new();
        for frame in 0..8 {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 900.0))),
                events: if frame == 0 { Vec::new() } else { vec![
                    egui::Event::PointerMoved(egui::pos2(800.0, 350.0)),
                    egui::Event::MouseWheel { unit:egui::MouseWheelUnit::Point,
                        delta:egui::vec2(0.0,-220.0),modifiers:egui::Modifiers::NONE },
                ] },
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| pane.show(ui, &mut app, 730.0));
            });
            visible.extend(output.shapes.iter().filter_map(|s| match &s.shape {
                egui::epaint::Shape::Text(text)=>Some(text.galley.job.text.clone()), _=>None,
            }));
        }
        for role in ["Memorizer", "Integrator", "Reviewer"] {
            assert!(visible.contains(role), "{role} not reachable in {section:?}: {visible:?}");
        }
    }
}

#[test]
fn default_model_and_project_settings_pin_save_to_the_bottom_right() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    let ctx = app.backend.context().clone();
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(950.0, 620.0),
        )),
        ..Default::default()
    };
    let id = app.project().unwrap().id;
    for (mut settings, section) in [
        (ProjectSettings::factory(), ProjectSection::Models),
        (ProjectSettings::factory(), ProjectSection::DefaultModels),
        (ProjectSettings::new(id), ProjectSection::General),
    ] {
        settings.selected = section;
        for _ in 0..2 {
            let _ = ctx.run(input(), |ctx| {
                egui::CentralPanel::default()
                    .show(ctx, |ui| settings.show(ui, &mut app, 410.0));
            });
        }
        let (save, (_, _, pane)): (egui::Rect, (f32, egui::Rect, egui::Rect)) =
            ctx.data_mut(|d| {
                (
                    d.get_temp(egui::Id::new("test-settings-save")).unwrap(),
                    d.get_temp(egui::Id::new("test-settings-geometry")).unwrap(),
                )
            });
        assert!(
            (pane.right() - save.right()).abs() < 2.0,
            "{pane:?} {save:?}"
        );
        let bottom = if settings.project.is_some() {
            ctx.data_mut(|d| d.get_temp::<f32>(egui::Id::new("test-project-footer-bottom")).unwrap())
        } else {
            let cancel = ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-factory-settings-cancel")).unwrap());
            assert!(cancel.right() < save.left() && cancel.center().y == save.center().y);
            assert!(pane.bottom() < save.top(), "{pane:?} {save:?}");
            ctx.data_mut(|d| d.get_temp::<f32>(egui::Id::new("test-factory-settings-footer-bottom")).unwrap())
        };
        assert!((-1.0..=12.0).contains(&(bottom - save.bottom())), "{bottom} {save:?}");
    }
}

#[test]
fn first_login_opens_confirmation_then_default_models() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut pane = FactoryPane::default();
    pane.login = Some(Login {
        access: "factory-test".into(),
        begin: 98,
        prompt: None,
        code: String::new(),
        finish: Some(99),
        cancelling: false,
        checking: false,
    });
    app.responses.insert(
        99,
        Ok(json!({"connected":true,
        "automatic_default":{"access_id":"factory-test","model_id":"discovered-model"}})),
    );
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        pane.show_login(ctx, &mut app);
    });
    let mut dialog = app.dialog.take().unwrap();
    assert!(
        matches!(&dialog, crate::dialogs::Dialog::ModelDefaultsConfigured { model } if model == "discovered-model")
    );
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        dialog.show(ctx, &mut app);
    });
    let _ = ctx.run(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| {
            assert!(dialog.show(ctx, &mut app));
        },
    );
    assert!(matches!(
        app.dialog,
        Some(crate::dialogs::Dialog::FactorySettings)
    ));
    assert_eq!(
        app.factory_settings.as_ref().unwrap().selected,
        ProjectSection::DefaultModels
    );
}

#[test]
fn oauth_failure_is_shown_as_toast_not_as_inline_error() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut pane = FactoryPane::default();
    let request = 123;
    pane.login = Some(Login {
        access: "factory-test".into(),
        begin: request,
        prompt: None,
        code: String::new(),
        finish: None,
        cancelling: false,
        checking: false,
    });
    app.responses.insert(
        request,
        Err(crate::backend::Failure {
            message: "Die ChatGPT-Anmeldung konnte nicht gestartet werden.".into(),
            uncertain: false,
        }),
    );
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        pane.show_login(ctx, &mut app);
    });
    assert!(pane.login.is_none());
    assert_eq!(
        app.notices.last().unwrap().0,
        "Die ChatGPT-Anmeldung konnte nicht gestartet werden."
    );
}

#[test]
fn oauth_completion_journals_only_attempt_and_reconciles_after_restart() {
    let mut app = crate::tests::fixture();
    let id = submit_completion(&mut app, "factory-test", "test", json!("not-a-real-code"));
    assert!(app.in_flight.contains(&id));
    let persisted = serde_json::to_string(&app.settings).unwrap();
    assert!(!persisted.contains("not-a-real-code"));
    let mut restarted = crate::tests::fixture();
    restarted.settings = serde_json::from_str(&persisted).unwrap();
    assert_eq!(restarted.settings.pending[0].body, json!({"attempt_id":"test"}));
    let snapshot = restarted.snapshot.as_deref().unwrap().clone();
    restarted.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    restarted.receive();
    assert!(restarted.in_flight.contains(&id));
    restarted.backend.emit_for_test(crate::backend::Event::Request(id, Ok(json!({"connected":true}))));
    restarted.receive();
    assert!(restarted.settings.pending.is_empty());
}

#[test]
fn api_key_provider_draft_is_masked_and_never_persisted() {
    let mut app = crate::tests::fixture();
    crate::i18n::set_language(crate::i18n::Language::German);
    seed(&mut app, false);
    let pane = &mut app.models.pane;
    pane.provider = Provider::Key(KeyModelProvider::Gemini);
    pane.naming = true;
    pane.name = "Gemini Test".into();
    pane.api_key = "dummy-secret-for-render-test".into();
    let ctx = app.backend.context().clone();
    let render = |app: &mut App| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                ..Default::default()
            },
            |ctx| show_add_dialog(ctx, app),
        )
    };
    let _ = render(&mut app);
    fn text_of(shape: &egui::epaint::Shape, text: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(value) => text.push(value.galley.job.text.clone()),
            egui::epaint::Shape::Vec(shapes) => {
                shapes.iter().for_each(|shape| text_of(shape, text));
            }
            _ => {}
        }
    }
    let mut text = Vec::new();
    for shape in render(&mut app).shapes {
        text_of(&shape.shape, &mut text);
    }
    assert!(text.iter().any(|text| text == crate::tr!("API-Schlüssel")), "{text:?}");
    assert!(text.iter().any(|text| text == crate::tr!("Speichern")), "{text:?}");
    assert!(!text.iter().any(|text| text.contains("dummy-secret")));
    assert!(!serde_json::to_string(&app.settings).unwrap().contains("dummy-secret"));
    assert!(!text.iter().any(|text| text == crate::tr!("Server-URL")));
    let rect = |id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
    let body = rect("test-provider-form-body");
    let save = rect("test-settings-save");
    let cancel = rect("test-provider-form-cancel");
    assert!(body.bottom() < cancel.top() && cancel.right() <= save.left(),
        "body {body:?}, cancel {cancel:?}, save {save:?}");
    for provider in [KeyModelProvider::LiteLlm, KeyModelProvider::Ollama] {
        app.models.pane.provider = Provider::Key(provider);
        let mut text = Vec::new();
        for shape in render(&mut app).shapes {
            text_of(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|text| text == crate::tr!("Server-URL")), "{provider:?}");
        assert_eq!(
            text.iter().any(|text| text == crate::tr!("API-Schlüssel (optional)")),
            provider == KeyModelProvider::Ollama,
        );
    }
    app.models.pane.provider = Provider::OpenCodeFree;
    let mut text = Vec::new();
    for shape in render(&mut app).shapes {
        text_of(&shape.shape, &mut text);
    }
    assert!(!text.iter().any(|text| text == crate::tr!("API-Schlüssel")
        || text == crate::tr!("API-Schlüssel (optional)") || text == crate::tr!("Server-URL")));
    app.models.pane.provider = Provider::Key(KeyModelProvider::OpenCodeConsole);
    let mut text = Vec::new();
    for shape in render(&mut app).shapes {
        text_of(&shape.shape, &mut text);
    }
    assert!(text.iter().any(|text| text == crate::tr!("API-Schlüssel")));
    assert!(!text.iter().any(|text| text == crate::tr!("Server-URL")));
}

#[test]
fn copilot_is_available_as_a_direct_oauth_provider() {
    assert!(Provider::available().any(|provider| provider == Provider::Copilot));
    let (access, path) = Provider::Copilot.new_access();
    assert!(is_copilot_access(&access));
    assert_eq!(path, format!("/v1/model-settings/accesses/{access}/github-copilot/oauth/start"));
}

#[test]
fn onboarding_reuses_key_and_oauth_completion_and_opens_only_the_first_project_wizard() {
    for oauth in [false, true] {
        for existing_projects in [false, true] {
            let mut app = crate::tests::fixture();
            seed(&mut app, false);
            app.models.setup_wizard = true;
            app.models.prompted = true;
            app.dialog = Some(crate::dialogs::Dialog::ModelSetupRequired);
            if !existing_projects {
                std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.clear();
                app.settings.project = None;
                app.settings.cached_projects.clear();
            }
            app.models.pane.name = "My provider".into();
            if oauth {
                app.models.pane.login = Some(Login {
                    access: "factory-openai-new".into(), begin: 701, prompt: None, code: String::new(),
                    finish: Some(700), cancelling: false, checking: false,
                });
            } else {
                app.models.pane.provider = Provider::OpenCodeFree;
                app.models.pane.naming = true;
                app.models.pane.key_request = Some(700);
            }
            let automatic = ModelSelection { access_id: "new-provider".into(), model_id: "new-model".into() };
            app.responses.insert(700, Ok(json!({"connected":true,"automatic_default":automatic})));
            let ctx = app.backend.context().clone();
            let _ = ctx.run(egui::RawInput::default(), |ctx| show_add_dialog(ctx, &mut app));
            assert!(!app.models.needs_setup());
            assert_eq!(app.models.factory.value.as_ref().unwrap().default_model, Some(automatic));
            assert!(app.factory_settings.is_none());
            assert!(app.settings.pending.is_empty(), "Provider completion must not create the project yet");
            if existing_projects {
                assert!(app.dialog.is_none());
            } else {
                assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::Form(ref form)) if form.path == "/v1/projects"));
            }
        }
    }
}

#[test]
fn checking_provider_preserves_sidebar_quota_across_frames() {
    let mut app=crate::tests::fixture();
    seed(&mut app,true);
    let ctx=app.backend.context().clone();
    let boot=app.snapshot.as_ref().unwrap().boot_id;
    crate::ai_providers::receive(&mut app,boot,Ok(vec![factory_protocol::provider_usage::ProviderUsage {
        access_id:"factory-test".into(),provider_id:"openai".into(),name:"Work".into(),
        checked_unix_ms:Some(1),
        windows:vec![factory_protocol::provider_usage::UsageWindow {
            scope:None,duration_seconds:18000,remaining_percent:77.0,resets_unix_ms:None}],
        ..Default::default()
    }]));
    for state in ["ready","checking","checking","ready"] {
        app.models.pane.status.get_mut("factory-test").unwrap().value=Some(Status {state:state.into()});
        let _=ctx.run(egui::RawInput::default(),|ctx| {
            egui::CentralPanel::default().show(ctx,|ui|crate::ai_providers::menu(ui,&app));
        });
        let (_,remaining,_)=ctx.data(|data|data.get_temp::<(egui::Rect,Option<f64>,egui::Color32)>(
            egui::Id::new(("test-provider-bar","factory-test"))).unwrap());
        assert_eq!(remaining,app.online.then_some(77.0),"{state}");
    }
}
