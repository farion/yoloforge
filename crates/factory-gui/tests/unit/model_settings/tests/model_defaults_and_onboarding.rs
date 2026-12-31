#[test]
fn rejected_default_models_show_the_factory_reason() {
    let mut app = crate::tests::fixture();
    let mut pane = FactoryPane {
        save: Some(7),
        ..Default::default()
    };
    app.responses.insert(7, Err(crate::backend::Failure {
        message: "Claude Agent als Merger oder Standardmodell: factoryd lokal mit --claude-agent-config-dir starten (Factory HTTP 400)".into(),
        uncertain: false }));
    let mut factory = Load::default();
    pane.settle_defaults(&mut app, &mut factory);
    assert!(app
        .notices
        .iter()
        .any(|notice| notice.0.contains("--claude-agent-config-dir")));
}

#[test]
fn defaults_conflict_only_reapplies_user_changed_fields() {
    let model = |id: &str| ModelSelection {
        access_id: "test".into(),
        model_id: id.into(),
    };
    let base = FactoryModelSettings {
        reasoning: Default::default(),
        revision: factory_core::Revision(1),
        default_model: Some(model("base")),
        roles: Default::default(),
        accesses: vec![],
    };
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
            data.get_temp(egui::Id::new((
                "test-icon-button",
                crate::tr!("Code kopieren"),
            )))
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
fn memorizer_and_merger_model_selections_are_visible_in_factory_and_project_settings() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    let project = app.project().unwrap().id;
    app.models.projects.entry(project).or_default().value = Some(ProjectModelSettings {
        reasoning: Default::default(),
        revision: factory_core::Revision(1),
        roles: RoleModels::default(),
    });
    let ctx = app.backend.context().clone();
    for (mut pane, section) in [
        (ProjectSettings::factory(), ProjectSection::DefaultModels),
        (ProjectSettings::new(project), ProjectSection::Models),
    ] {
        pane.selected = section;
        // Each role now has a Reasoning field as well as a model choice.
        // This checks field membership; compact-window footer geometry is
        // covered separately below.
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(1100.0, 2100.0), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| pane.show(ui, &mut app, 1900.0));
            },
        );
        for role in ["Memorizer", "Integrator", "Reviewer"] {
            assert!(
                output.shapes.iter().any(|s| matches!(
                    &s.shape, egui::epaint::Shape::Text(text) if text.galley.job.text == role
                )),
                "{role} not visible in {section:?}"
            );
        }
    }
}

#[test]
fn default_model_and_project_settings_pin_save_to_the_bottom_right() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    let ctx = app.backend.context().clone();
    let input = || crate::tests::frame_input(egui::vec2(950.0, 620.0), vec![]);
    let id = app.project().unwrap().id;
    for (mut settings, section) in [
        (ProjectSettings::factory(), ProjectSection::Models),
        (ProjectSettings::factory(), ProjectSection::DefaultModels),
        (ProjectSettings::new(id), ProjectSection::General),
    ] {
        settings.selected = section;
        for _ in 0..2 {
            let _ = ctx.run(input(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| settings.show(ui, &mut app, 410.0));
            });
        }
        let (save, (_, _, pane)): (egui::Rect, (f32, egui::Rect, egui::Rect)) = ctx.data_mut(|d| {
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
            ctx.data_mut(|d| {
                d.get_temp::<f32>(egui::Id::new("test-project-footer-bottom"))
                    .unwrap()
            })
        } else {
            let cancel = ctx.data_mut(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new("test-factory-settings-cancel"))
                    .unwrap()
            });
            assert!(cancel.right() < save.left() && cancel.center().y == save.center().y);
            assert!(pane.bottom() < save.top(), "{pane:?} {save:?}");
            ctx.data_mut(|d| {
                d.get_temp::<f32>(egui::Id::new("test-factory-settings-footer-bottom"))
                    .unwrap()
            })
        };
        assert!(
            (-1.0..=12.0).contains(&(bottom - save.bottom())),
            "{bottom} {save:?}"
        );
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
    assert_eq!(
        restarted.settings.pending[0].body,
        json!({"attempt_id":"test"})
    );
    let snapshot = restarted.snapshot.as_deref().unwrap().clone();
    restarted
        .backend
        .emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    restarted.receive();
    assert!(restarted.in_flight.contains(&id));
    restarted
        .backend
        .emit_for_test(crate::backend::Event::Request(
            id,
            Ok(json!({"connected":true})),
        ));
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
            crate::tests::frame_input(egui::vec2(900.0, 600.0), vec![]),
            |ctx| show_add_dialog(ctx, app),
        )
    };
    let _ = render(&mut app);
    let text = crate::tests::frame_text(&render(&mut app));
    assert!(
        text.iter().any(|text| text == crate::tr!("API-Schlüssel")),
        "{text:?}"
    );
    assert!(
        text.iter().any(|text| text == crate::tr!("Speichern")),
        "{text:?}"
    );
    assert!(!text.iter().any(|text| text.contains("dummy-secret")));
    assert!(!serde_json::to_string(&app.settings)
        .unwrap()
        .contains("dummy-secret"));
    assert!(!text.iter().any(|text| text == crate::tr!("Server-URL")));
    let rect = |id| {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(id)))
            .unwrap()
    };
    let body = rect("test-provider-form-body");
    let save = rect("test-settings-save");
    let cancel = rect("test-provider-form-cancel");
    assert!(
        body.bottom() < cancel.top() && cancel.right() <= save.left(),
        "body {body:?}, cancel {cancel:?}, save {save:?}"
    );
    for provider in [KeyModelProvider::LiteLlm, KeyModelProvider::Ollama] {
        app.models.pane.provider = Provider::Key(provider);
        let text = crate::tests::frame_text(&render(&mut app));
        assert!(
            text.iter().any(|text| text == crate::tr!("Server-URL")),
            "{provider:?}"
        );
        assert_eq!(
            text.iter()
                .any(|text| text == crate::tr!("API-Schlüssel (optional)")),
            provider == KeyModelProvider::Ollama,
        );
    }
    app.models.pane.provider = Provider::OpenCodeFree;
    let text = crate::tests::frame_text(&render(&mut app));
    assert!(!text.iter().any(|text| text == crate::tr!("API-Schlüssel")
        || text == crate::tr!("API-Schlüssel (optional)")
        || text == crate::tr!("Server-URL")));
    app.models.pane.provider = Provider::Key(KeyModelProvider::OpenCodeConsole);
    let text = crate::tests::frame_text(&render(&mut app));
    assert!(text.iter().any(|text| text == crate::tr!("API-Schlüssel")));
    assert!(!text.iter().any(|text| text == crate::tr!("Server-URL")));
}

#[test]
fn copilot_is_available_as_a_direct_oauth_provider() {
    assert!(Provider::available().any(|provider| provider == Provider::Copilot));
    let (access, path) = Provider::Copilot.new_access();
    assert!(is_copilot_access(&access));
    assert_eq!(
        path,
        format!("/v1/model-settings/accesses/{access}/github-copilot/oauth/start")
    );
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
                std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap())
                    .projects
                    .clear();
                app.settings.project = None;
                app.settings.cached_projects.clear();
            }
            app.models.pane.name = "My provider".into();
            if oauth {
                app.models.pane.login = Some(Login {
                    access: "factory-openai-new".into(),
                    begin: 701,
                    prompt: None,
                    code: String::new(),
                    finish: Some(700),
                    cancelling: false,
                    checking: false,
                });
            } else {
                app.models.pane.provider = Provider::OpenCodeFree;
                app.models.pane.naming = true;
                app.models.pane.key_request = Some(700);
            }
            let automatic = ModelSelection {
                access_id: "new-provider".into(),
                model_id: "new-model".into(),
            };
            app.responses.insert(
                700,
                Ok(json!({"connected":true,"automatic_default":automatic})),
            );
            let ctx = app.backend.context().clone();
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                show_add_dialog(ctx, &mut app)
            });
            assert!(!app.models.needs_setup());
            assert_eq!(
                app.models.factory.value.as_ref().unwrap().default_model,
                Some(automatic)
            );
            assert!(app.factory_settings.is_none());
            assert!(
                app.settings.pending.is_empty(),
                "Provider completion must not create the project yet"
            );
            if existing_projects {
                assert!(app.dialog.is_none());
            } else {
                assert!(
                    matches!(app.dialog, Some(crate::dialogs::Dialog::Form(ref form)) if form.path == "/v1/projects")
                );
            }
        }
    }
}

#[test]
fn checking_provider_preserves_sidebar_quota_across_frames() {
    let mut app = crate::tests::fixture();
    seed(&mut app, true);
    let ctx = app.backend.context().clone();
    let boot = app.snapshot.as_ref().unwrap().boot_id;
    crate::ai_providers::receive(
        &mut app,
        boot,
        Ok(vec![factory_protocol::provider_usage::ProviderUsage {
            access_id: "factory-test".into(),
            provider_id: "openai".into(),
            name: "Work".into(),
            checked_unix_ms: Some(1),
            windows: vec![factory_protocol::provider_usage::UsageWindow {
                scope: None,
                duration_seconds: 18000,
                remaining_percent: 77.0,
                resets_unix_ms: None,
            }],
            ..Default::default()
        }]),
    );
    for state in ["ready", "checking", "checking", "ready"] {
        app.models
            .pane
            .status
            .get_mut("factory-test")
            .unwrap()
            .value = Some(Status {
            state: state.into(),
        });
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| crate::ai_providers::menu(ui, &app));
        });
        let (_, remaining, _) = ctx.data(|data| {
            data.get_temp::<(egui::Rect, Option<f64>, egui::Color32)>(egui::Id::new((
                "test-provider-bar",
                "factory-test",
            )))
            .unwrap()
        });
        assert_eq!(remaining, app.online.then_some(77.0), "{state}");
    }
}
