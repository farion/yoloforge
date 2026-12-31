use super::*;

#[test]
fn cloud_dialog_names_the_technical_project_not_the_account_display_name() {
    assert_eq!(
        account_project("yoloforge-kontingent@gen-lang-client-0686541407.iam.gserviceaccount.com"),
        Some("gen-lang-client-0686541407")
    );
    assert_eq!(account_project("user@example.org"), None);
}

#[test]
fn cloud_dialog_displays_cached_background_errors_without_an_extra_status_request() {
    use factory_protocol::provider_usage::{ProviderUsage, UsageIssue};
    crate::i18n::set_language(crate::i18n::Language::German);
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let boot = app.snapshot.as_ref().unwrap().boot_id;
    crate::ai_providers::receive(
        &mut app,
        boot,
        Ok(vec![ProviderUsage {
            access_id: "alias".into(),
            provider_id: "google".into(),
            issue: Some(UsageIssue::CloudPermissionDenied),
            checked_unix_ms: Some(now()),
            ..Default::default()
        }]),
    );
    let mut dialog = None;
    Dialog::open(&mut dialog, "alias", "Gemini", &app.server);
    let d = dialog.as_mut().unwrap();
    d.initialized = true;
    d.enabled = true;
    d.project = "gen-lang-client-0686541407".into();
    d.settings.value = Some(CloudSettings {
        project_id: d.project.clone(),
        client_email: "reader".into(),
    });
    let before = app.next_request;
    let mut text = String::new();
    for _ in 0..3 {
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(1440.0, 1100.0), vec![]),
            |ctx| d.show(ctx, &mut app),
        );
        for shape in output.shapes {
            if let egui::Shape::Text(t) = shape.shape {
                text.push_str(t.galley.text());
            }
        }
    }
    assert!(text.contains("HTTP 403"), "{text}");
    assert_eq!(
        app.next_request, before,
        "The dialog reuses the already running provider-usage poller"
    );
}

#[test]
fn cloud_save_keeps_the_dialog_open_for_the_query_result_and_drops_old_project_quota() {
    let mut app = crate::tests::fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = None;
    Dialog::open(&mut dialog, "alias", "Gemini", &app.server);
    let d = dialog.as_mut().unwrap();
    d.account_json = "private draft".into();
    d.save = Some(900);
    app.responses.insert(900, Ok(json!({"saved":true})));
    let _ = ctx.run(egui::RawInput::default(), |ctx| d.show(ctx, &mut app));
    assert!(d.open);
    assert!(d.account_json.is_empty());
    assert!(d.save.is_none());
    assert!(crate::ai_providers::sample(&app, "alias").is_none());
}

#[test]
fn cloud_key_link_targets_the_selected_project_without_url_injection() {
    let base = "https://console.cloud.google.com/iam-admin/serviceaccounts";
    assert_eq!(
        project_url(base, "my-gemini-project"),
        format!("{base}?project=my-gemini-project")
    );
    for project in [
        "",
        "bad&project=other",
        "https://elsewhere",
        "bad/project",
        "BAD",
    ] {
        assert_eq!(project_url(base, project), base);
    }
}

#[test]
fn cloud_dialog_keeps_drafts_when_closed_and_never_loads_the_stored_key() {
    let mut dialog = None;
    Dialog::open(&mut dialog, "alias", "Gemini", "factory");
    let d = dialog.as_mut().unwrap();
    d.project = "my-project".into();
    d.account_json = "private draft".into();
    d.open = false;
    Dialog::open(&mut dialog, "alias", "Gemini", "factory");
    let d = dialog.unwrap();
    assert!(d.open);
    assert_eq!(d.project, "my-project");
    assert_eq!(d.account_json, "private draft");
    assert!(serde_json::from_value::<CloudSettings>(
        json!({"project_id":"my-project","client_email":"reader"})
    )
    .is_ok());
}

#[test]
fn cloud_dialog_masks_the_key_and_keeps_save_visible_on_small_screens() {
    crate::i18n::set_language(crate::i18n::Language::German);
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = crate::tests::fixture();
        app.access = Some(factory_protocol::AccessView {
            role: DeviceRole::Admin,
            device_id: None,
            runner_id: None,
        });
        let mut dialog = None;
        Dialog::open(&mut dialog, "alias", "Gemini", &app.server);
        let d = dialog.as_mut().unwrap();
        d.initialized = true;
        d.enabled = true;
        d.project = "my-project".into();
        d.account_json = "dummy-cloud-private-key".into();
        d.settings.value = Some(CloudSettings {
            project_id: "my-project".into(),
            client_email: "".into(),
        });
        let ctx = app.backend.context().clone();
        for frame in 0..3 {
            let output = ctx.run(crate::tests::frame_input(size, vec![]), |ctx| {
                d.show(ctx, &mut app)
            });
            let (save, enabled) = ctx
                .data_mut(|data| {
                    data.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-cloud-save"))
                })
                .unwrap();
            let body = ctx
                .data_mut(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-cloud-body")))
                .unwrap();
            // egui's initial modal sizing pass disables interaction, not geometry.
            if frame > 0 {
                assert!(enabled);
            }
            assert!(save.bottom() < size.y && save.right() < size.x);
            assert!(body.bottom() + 12.0 <= save.top(), "{body:?} {save:?}");
            for shape in output.shapes {
                if let egui::Shape::Text(text) = shape.shape {
                    assert!(!text.galley.text().contains("dummy-cloud-private-key"));
                }
            }
        }
        assert!(!serde_json::to_string(&app.settings)
            .unwrap()
            .contains("dummy-cloud-private-key"));
        app.server = "other-factory".into();
        d.show(&ctx, &mut app);
        assert!(d.account_json.is_empty());
        assert!(!d.open);
    }
}
