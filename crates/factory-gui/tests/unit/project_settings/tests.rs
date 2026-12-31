use super::*;

#[test]
fn retired_runner_drafts_are_removed_without_losing_general_edits() {
    let mut app = crate::tests::fixture();
    let project = app.project().unwrap().clone();
    let path = format!("/v1/projects/{}", project.id);
    for name in [Some("Mein Projekt"), None] {
        let mut body = json!({
            "request_id": RequestId::new(),
            "expected_revision": project.revision,
            "runner_mapping": {"runner": RunnerId::new()},
        });
        if let Some(name) = name {
            body["name"] = json!(name);
        }
        app.settings
            .form_drafts
            .push(crate::persistence::FormDraft {
                server: app.server.clone(),
                title: "Legacy".into(),
                help: String::new(),
                method: "PATCH".into(),
                path: path.clone(),
                body,
            });
    }
    retire_runner_drafts(&mut app, &project);
    let drafts = app
        .settings
        .form_drafts
        .iter()
        .filter(|draft| draft.path == path)
        .collect::<Vec<_>>();
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].body["name"], "Mein Projekt");
    assert!(drafts[0].body.get("runner_mapping").is_none());
    assert!(app.settings_dirty);
    retire_runner_drafts(&mut app, &project);
    assert_eq!(
        app.settings
            .form_drafts
            .iter()
            .filter(|draft| draft.path == path)
            .count(),
        1
    );
}

fn personal_checkout(app: &mut App, project: ProjectId) -> (tempfile::TempDir, RunnerId, String) {
    use std::{process::Command, sync::Arc};

    let checkout = tempfile::tempdir().unwrap();
    let root = checkout.path().canonicalize().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(&root)
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-b", "main"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-m",
        "Confirmed Factory base",
    ]);

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = snapshot.runners[0].id;
    snapshot.project_sync.insert(
        project,
        factory_protocol::project_sync::State {
            head: Some(git(&["rev-parse", "HEAD"])),
            ..Default::default()
        },
    );
    app.local_runners
        .push(crate::local_runners::fixture(runner, &app.server));
    (
        checkout,
        runner,
        root.into_os_string().into_string().unwrap(),
    )
}

fn edit(
    settings: &mut ProjectSettings,
    app: &mut App,
    section: ProjectSection,
    field: &str,
    value: Value,
) {
    let mut pane = content(app, settings.project, section).unwrap();
    let Dialog::Form(form) = &mut pane else {
        panic!("expected form")
    };
    form.body[field] = value;
    settings.panes.insert(section, vec![pane]);
}

fn reply(app: &mut App, result: Result<Value, crate::backend::Failure>) {
    let id = app.settings.pending[0].id;
    if !result.as_ref().is_err_and(|err| err.uncertain) {
        app.settings.pending.clear();
    }
    app.in_flight.remove(&id);
    app.responses.insert(id, result);
}

#[test]
fn project_save_resumes_same_request_after_close_and_restart() {
    let mut app = crate::tests::fixture();
    let mut project = app.project().unwrap().clone();
    let (_checkout, runner, path) = personal_checkout(&mut app, project.id);
    let mut dialog = ProjectSettings::new(project.id);
    edit(
        &mut dialog,
        &mut app,
        ProjectSection::General,
        "name",
        json!("New name"),
    );
    let missing = std::path::Path::new(&path).join("missing-checkout");
    edit(
        &mut dialog,
        &mut app,
        ProjectSection::Mirrors,
        "path",
        json!(missing),
    );
    dialog.start_save(&mut app, project.id);
    assert!(app.settings.pending.is_empty());
    assert!(app.settings.project_saves.is_empty());
    assert!(!dialog.request_close(&app));
    assert!(dialog.confirmation_open());
    assert!(dialog.has_changes(&app, project.id));
    assert!(app
        .notices
        .last()
        .is_some_and(|toast| toast.0.contains(crate::tr!(
            "Arbeitskopie nicht verfügbar. Pfad und bestätigten Git-Stand prüfen."
        ))));

    dialog.confirm_close = false;
    edit(
        &mut dialog,
        &mut app,
        ProjectSection::Mirrors,
        "path",
        json!(path),
    );
    dialog.start_save(&mut app, project.id);
    assert!(dialog.request_close(&app));
    let first = app.settings.pending[0].clone();

    // Simulate shutdown after the transport disposed of a receipt, before
    // the batch processed it. Only the persisted batch is left.
    app.settings.pending.clear();
    let mut restarted = crate::tests::fixture();
    restarted.settings = serde_json::from_value(json!(app.settings)).unwrap();
    restarted.snapshot = app.snapshot.clone();
    restarted.local_runners = app.local_runners.clone();
    restarted.next_request = first.id + 1;
    let server = restarted.server.clone();
    restarted.server = "https://another-factory.invalid".into();
    advance_background(&mut restarted);
    assert!(restarted.settings.pending.is_empty());
    restarted.server = server;
    advance_background(&mut restarted);
    assert_eq!(restarted.settings.pending[0].body, first.body);
    assert_eq!(restarted.settings.pending[0].id, first.id);

    project.revision.0 += 1;
    project.name = "New name".into();
    reply(&mut restarted, Ok(json!(project)));
    advance_background(&mut restarted);
    let next = &restarted.settings.pending[0];
    assert_ne!(next.id, first.id);
    assert!(next.path.ends_with("/mirror"));
    assert_eq!(next.body["expected_revision"], json!(project.revision));
    assert_eq!(next.body["runner_id"], json!(runner));
    assert_eq!(next.body["path"], path);

    reply(
        &mut restarted,
        Err(crate::backend::Failure {
            message: "revision conflict".into(),
            uncertain: false,
        }),
    );
    advance_background(&mut restarted);
    assert!(restarted.settings.project_saves.is_empty());
    assert!(restarted
        .settings
        .form_drafts
        .iter()
        .any(|draft| draft.path.ends_with("/mirror")
            && draft.body["path"] == path
            && draft.body["runner_id"] == json!(runner)
            && draft.body["expected_revision"] == json!(project.revision)));
}

#[test]
fn supervisor_only_exposes_the_interval_and_preserves_existing_policy_fields() {
    let mut app = crate::tests::fixture();
    let project = app.project().unwrap().id;
    let mut settings = ProjectSettings::new(project);
    settings.selected = ProjectSection::Supervisor;
    let policy = SupervisorPolicy {
        project_id: project,
        stream_id: StreamId::new(),
        revision: Revision(3),
        enabled: true,
        remaining_evaluations: 7,
        interval_seconds: 300,
        next_unix_ms: 0,
    };
    app.responses.insert(50, Ok(json!(policy)));
    settings.panes.insert(
        ProjectSection::Supervisor,
        vec![Dialog::read(
            "Supervisor".into(),
            50,
            format!("/v1/projects/{project}/supervisor"),
        )],
    );
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| settings.show(ui, &mut app, 400.0));
    });
    let text = crate::tests::frame_text(&output);
    assert!(text.iter().any(|text| text == "Prüfintervall in Minuten"));
    assert!(
        text.iter()
            .any(|text| text.trim().parse::<f64>() == Ok(5.0)),
        "{text:?}"
    );
    for hidden in [
        "Budget",
        "Anfragedaten",
        "Revision",
        "Arbeitsbereich",
        "Vollständige Daten",
    ] {
        assert!(!text.iter().any(|text| text.contains(hidden)), "{text:?}");
    }
    assert!(settings.collect_writes(&app, project).unwrap().is_empty());
    let Dialog::Form(form) = settings
        .panes
        .get_mut(&ProjectSection::Supervisor)
        .unwrap()
        .last_mut()
        .unwrap()
    else {
        unreachable!();
    };
    form.body["interval_seconds"] = json!(600);
    let writes = settings.collect_writes(&app, project).unwrap();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].body["interval_seconds"], 600);
    assert_eq!(writes[0].body["evaluation_budget"], 7);
    assert_eq!(writes[0].body["stream_id"], json!(policy.stream_id));
    assert_eq!(writes[0].body["expected_revision"], 3);
}

#[test]
fn global_save_waits_for_all_views_and_uses_the_confirmed_project_revision() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let mut project = app.project().unwrap().clone();
    let (_checkout, runner, path) = personal_checkout(&mut app, project.id);
    let mut dialog = Dialog::project_settings(project.id);
    let Dialog::ProjectSettings(settings) = &mut dialog else {
        unreachable!()
    };
    edit(
        settings,
        &mut app,
        ProjectSection::General,
        "name",
        json!("Neuer Name"),
    );
    edit(
        settings,
        &mut app,
        ProjectSection::Limits,
        "max_sessions",
        json!(3),
    );
    edit(
        settings,
        &mut app,
        ProjectSection::Mirrors,
        "path",
        json!(path),
    );
    settings.selected = ProjectSection::Limits;

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, dialog: &mut Dialog, events| {
        let mut close = false;
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(950.0, 650.0), events),
            |ctx| {
                close = dialog.show(ctx, app);
            },
        );
        (close, output)
    };
    for _ in 0..3 {
        assert!(!draw(&mut app, &mut dialog, vec![]).0);
    }
    let (_, output) = draw(&mut app, &mut dialog, vec![]);
    let text = crate::tests::frame_text(&output);
    assert_eq!(
        text.iter()
            .filter(|text| *text == ProjectSection::Limits.title())
            .count(),
        2,
        "The limits section appears in the sidebar and as the pane heading"
    );
    assert!(
        !text
            .iter()
            .any(|text| text == ProjectSection::Mirrors.title()),
        "Legacy mirror batches remain supported without restoring the removed settings pane"
    );
    assert!(
        !text
            .iter()
            .any(|text| text == crate::tr!("Runner-Zuordnung")),
        "Synced projects do not use the legacy Runner mapping"
    );
    let save: egui::Rect = ctx
        .data_mut(|d| d.get_temp(egui::Id::new("test-settings-save")))
        .unwrap();
    assert!(
        !draw(
            &mut app,
            &mut dialog,
            crate::tests::click_events(save.center())
        )
        .0
    );
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].body["name"], "Neuer Name");
    let Dialog::ProjectSettings(settings) = &dialog else {
        unreachable!()
    };
    assert!(settings.is_saving());
    assert!(!settings.confirmation_open());
    project.revision.0 += 1;
    project.name = "Neuer Name".into();
    reply(&mut app, Ok(json!(project)));
    assert!(!draw(&mut app, &mut dialog, vec![]).0);
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(
        app.settings.pending[0].body["expected_revision"],
        json!(project.revision)
    );
    assert_eq!(
        app.settings.pending[0].path,
        format!("/v1/projects/{}/session-limit", project.id)
    );
    assert_eq!(app.settings.pending[0].body["max_sessions"], 3);
    project.revision.0 += 1;
    project.max_sessions = 3;
    reply(&mut app, Ok(json!(project)));
    assert!(!draw(&mut app, &mut dialog, vec![]).0);
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(
        app.settings.pending[0].path,
        format!("/v1/projects/{}/mirror", project.id)
    );
    assert_eq!(
        app.settings.pending[0].body["expected_revision"],
        json!(project.revision)
    );
    assert_eq!(app.settings.pending[0].body["runner_id"], json!(runner));
    assert_eq!(app.settings.pending[0].body["path"], path);
    let mirror = ProjectMirror { path };
    project.revision.0 += 1;
    project.mirrors.insert(runner, mirror.clone());
    reply(&mut app, Ok(json!(project)));
    assert!(draw(&mut app, &mut dialog, vec![]).0);
    assert_eq!(app.project().unwrap().mirrors[&runner], mirror);
    assert!(app.settings.project_saves.is_empty());
    assert!(app.settings.form_drafts.is_empty());
}

#[test]
fn failed_batch_keeps_remaining_edits_and_discard_requires_confirmation() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let mut project = app.project().unwrap().clone();
    let mut settings = ProjectSettings::new(project.id);
    edit(
        &mut settings,
        &mut app,
        ProjectSection::General,
        "name",
        json!("Geändert"),
    );
    edit(
        &mut settings,
        &mut app,
        ProjectSection::Limits,
        "max_sessions",
        json!(3),
    );
    settings.start_save(&mut app, project.id);
    project.revision.0 += 1;
    project.name = "Geändert".into();
    reply(&mut app, Ok(json!(project)));
    assert!(!settings.advance(&mut app, project.id));
    reply(
        &mut app,
        Err(crate::backend::Failure {
            message: "test".into(),
            uncertain: false,
        }),
    );
    assert!(!settings.advance(&mut app, project.id));
    assert_eq!(settings.forms().filter(|f| f.settings_dirty()).count(), 1);
    assert!(!settings.request_close(&app));
    assert!(settings.confirmation_open());
    assert!(settings.has_changes(&app, project.id));
    settings.discard(&mut app, project.id);
    assert!(!settings.has_changes(&app, project.id));
    assert_eq!(app.project().unwrap().name, "Geändert");
}

#[test]
fn cancel_opens_a_confirmation_and_only_discard_closes_the_dialog() {
    let mut app = crate::tests::fixture();
    let id = app.project().unwrap().id;
    let mut dialog = Dialog::project_settings(id);
    let Dialog::ProjectSettings(settings) = &mut dialog else {
        unreachable!()
    };
    edit(
        settings,
        &mut app,
        ProjectSection::General,
        "name",
        json!("Entwurf"),
    );
    let ctx = app.backend.context().clone();
    let mut render = |events| {
        let mut close = false;
        let output = ctx.run(
            crate::tests::frame_input(egui::vec2(950.0, 650.0), events),
            |ctx| {
                close = dialog.show(ctx, &mut app);
            },
        );
        (close, output)
    };
    let position = |key| {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(key))).unwrap();
        rect.center()
    };
    for _ in 0..3 {
        assert!(!render(vec![]).0);
    }
    let cancel = position("test-project-settings-cancel");
    assert!(!render(crate::tests::click_events(cancel)).0);
    crate::tests::assert_hover_tooltip(
        &ctx,
        cancel,
        crate::tr!("Schließe zuerst die Bestätigung ab."),
        |events| {
            let (closed, output) = render(events);
            assert!(!closed);
            output
        },
    );
    assert!(
        render(crate::tests::click_events(position(
            "test-discard-project-settings"
        )))
        .0
    );
    assert!(app.settings.pending.is_empty());
    assert!(app.settings.form_drafts.is_empty());
}

#[test]
fn values_editor_opens_over_the_list_with_its_own_footer() {
    for factory in [false, true] {
        for (width, height, fits) in [(950.0, 650.0, true), (540.0, 360.0, false)] {
            let mut app = crate::tests::fixture();
            let project = app.project().unwrap().id;
            let mut dialog = if factory {
                app.factory_settings = Some(ProjectSettings::factory());
                Dialog::FactorySettings
            } else {
                Dialog::project_settings(project)
            };
            let settings = match &mut dialog {
                Dialog::FactorySettings => app.factory_settings.as_mut().unwrap(),
                Dialog::ProjectSettings(settings) => settings,
                _ => unreachable!(),
            };
            settings.selected = ProjectSection::Values;
            settings.values = crate::values_settings::View::test_catalog(project);
            let ctx = app.backend.context().clone();
            let mut render = |events| {
                let output = ctx.run(
                    crate::tests::frame_input(egui::vec2(width, height), events),
                    |ctx| {
                        assert!(!dialog.show(ctx, &mut app));
                    },
                );
                crate::tests::frame_text(&output)
            };
            for _ in 0..3 {
                render(vec![]);
            }
            let add: egui::Rect = ctx
                .data_mut(|d| d.get_temp(egui::Id::new("test-values-add")))
                .unwrap();
            render(crate::tests::click_events(add.center()));
            let text = render(vec![]);
            let ((key, description, value), (body, content), bounds, save, cancel) =
                ctx.data_mut(|d| {
                    (
                        d.get_temp::<(egui::Rect, egui::Rect, Option<egui::Rect>)>(egui::Id::new(
                            "test-values-fields",
                        ))
                        .unwrap(),
                        d.get_temp::<(egui::Rect, egui::Vec2)>(egui::Id::new("test-values-scroll"))
                            .unwrap(),
                        d.get_temp::<egui::Rect>(egui::Id::new("test-values-dialog"))
                            .unwrap(),
                        d.get_temp::<egui::Rect>(egui::Id::new("test-settings-save"))
                            .unwrap(),
                        d.get_temp::<egui::Rect>(egui::Id::new("test-values-cancel"))
                            .unwrap(),
                    )
                });
            let value = value.unwrap();
            assert_eq!(
                text.iter()
                    .filter(|label| *label == crate::tr!("Speichern"))
                    .count(),
                1
            );
            assert_eq!(
                text.iter()
                    .filter(|label| *label == crate::tr!("Abbrechen"))
                    .count(),
                1
            );
            assert!(text
                .iter()
                .any(|label| label == crate::tr!("Wert hinzufügen")));
            assert!(text
                .iter()
                .any(|label| label == egui_phosphor::regular::PLUS));
            assert!(text.iter().any(|label| label.contains("A–Z")));
            assert!((value.left() - body.left()).abs() < 2.0);
            assert!(
                (value.right() - body.right()).abs() < 2.0,
                "{value:?} {body:?}"
            );
            let visible_body_bottom = body.top() + content.y.min(body.height());
            assert!(
                visible_body_bottom + 12.0 <= save.top(),
                "{body:?} {content:?} {save:?}"
            );
            assert!(
                (cancel.center().y - save.center().y).abs() <= 1.0,
                "{cancel:?} {save:?}"
            );
            assert!(
                bounds.bottom() <= height - design::DIALOG_OUTER_GAP + 1.0,
                "factory={factory} {bounds:?} {height} {body:?} {content:?} {save:?}"
            );
            if fits {
                assert!(key.right() < description.left() && key.top() == description.top());
                assert!(
                    content.y <= body.height() + 1.0,
                    "factory={factory} {content:?} {body:?}"
                );
                assert!(text.iter().any(|label| label == "release"));

                render(crate::tests::click_events(key.center()));
                let text = render(vec![egui::Event::Text("df".into())]);
                assert!(text.iter().any(|label| label.contains("A–Z")));
                render(crate::tests::click_events(save.center()));
                let text = render(vec![]);
                assert!(!text
                    .iter()
                    .any(|label| label == crate::tr!("Keine Verbindung zur Factory.")));

                render(crate::tests::click_events(key.center()));
                render(vec![
                    egui::Event::Key {
                        key: egui::Key::A,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                    egui::Event::Text("DEPLOY_URL".into()),
                ]);
                render(vec![]);
                let (_, description, _): (egui::Rect, egui::Rect, Option<egui::Rect>) = ctx
                    .data_mut(|d| d.get_temp(egui::Id::new("test-values-fields")))
                    .unwrap();
                render(crate::tests::click_events(description.center()));
                render(vec![egui::Event::Text("Deployment target".into())]);
                render(vec![]);
                let save: egui::Rect = ctx
                    .data_mut(|d| d.get_temp(egui::Id::new("test-settings-save")))
                    .unwrap();
                render(crate::tests::click_events(save.center()));
                let text = render(vec![]);
                // This fixture has no Factory connection. The valid submission reaches the
                // request path, and the error leaves the dialog and entered values intact.
                assert!(
                    text.iter()
                        .any(|label| label == crate::tr!("Keine Verbindung zur Factory.")),
                    "{text:?}"
                );
                assert!(text.iter().any(|label| label == "Deployment target"));
            } else {
                assert!(key.bottom() < description.top());
                assert!(content.y > body.height());
            }
            render(vec![]);
            let cancel: egui::Rect = ctx
                .data_mut(|d| d.get_temp(egui::Id::new("test-values-cancel")))
                .unwrap();
            render(crate::tests::click_events(cancel.center()));
            let text = render(vec![]);
            assert!(text
                .iter()
                .any(|label| label == egui_phosphor::regular::PLUS));
            assert!(!text.iter().any(|label| label == crate::tr!("Speichern")));
            if fits {
                for (button, title) in [
                    ("test-values-edit", crate::tr!("Wert bearbeiten")),
                    (
                        "test-values-delete",
                        crate::tr!("Eintrag wirklich löschen?"),
                    ),
                ] {
                    render(vec![]);
                    let button: egui::Rect =
                        ctx.data_mut(|d| d.get_temp(egui::Id::new(button))).unwrap();
                    render(crate::tests::click_events(button.center()));
                    let text = render(vec![]);
                    assert!(text.iter().any(|label| label == title));
                    assert!(text.iter().any(|label| label == "EXISTING"));
                    let cancel: egui::Rect = ctx
                        .data_mut(|d| d.get_temp(egui::Id::new("test-values-cancel")))
                        .unwrap();
                    render(crate::tests::click_events(cancel.center()));
                }
            }
        }
    }
}

#[test]
fn project_logo_is_saved_with_general_settings_and_only_confirmed_artwork_reaches_the_snapshot() {
    let mut png = std::io::Cursor::new(vec![]);
    image::DynamicImage::new_rgba8(PROJECT_LOGO_SIDE, PROJECT_LOGO_SIDE)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let logo = ProjectLogo::from_png(png.get_ref()).unwrap();
    for success in [false, true] {
        let mut app = crate::tests::fixture();
        let mut project = app.project().unwrap().clone();
        let mut settings = ProjectSettings::new(project.id);
        edit(
            &mut settings,
            &mut app,
            ProjectSection::General,
            "logo",
            json!(ProjectLogoUpdate {
                image: Some(logo.clone())
            }),
        );
        assert!(settings.has_changes(&app, project.id));
        assert!(app.settings.pending.is_empty());
        assert!(app.project().unwrap().logo.is_none());
        settings.start_save(&mut app, project.id);
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].body["logo"]["image"], json!(logo));
        if success {
            project.logo = Some(logo.clone());
            project.revision.0 += 1;
            reply(&mut app, Ok(json!(project)));
            assert!(settings.advance(&mut app, project.id));
            assert_eq!(app.project().unwrap().logo, Some(logo.clone()));
            assert!(!settings.has_changes(&app, project.id));
        } else {
            reply(
                &mut app,
                Err(crate::backend::Failure {
                    message: "test".into(),
                    uncertain: false,
                }),
            );
            assert!(!settings.advance(&mut app, project.id));
            assert!(settings.has_changes(&app, project.id));
            assert!(app.project().unwrap().logo.is_none());
        }
    }
}
