use super::*;
use crate::project_settings::{ProjectSection, ProjectSettings};

#[test]
#[cfg(unix)]
fn repository_discovery_only_lists_regular_skill_files_in_the_base_branch() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path();
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(path)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    git(&["init", "-b", "main"]);
    for id in [
        "review",
        "Invalid",
        "alias",
        "nested/skill",
        "without-skill",
    ] {
        std::fs::create_dir_all(path.join(".opencode/skills").join(id)).unwrap();
    }
    let skills = path.join(".opencode/skills");
    for file in [
        "review/SKILL.md",
        "Invalid/SKILL.md",
        "nested/skill/SKILL.md",
        "without-skill/readme.md",
    ] {
        std::fs::write(skills.join(file), "# Skill").unwrap();
    }
    std::os::unix::fs::symlink("../review/SKILL.md", skills.join("alias/SKILL.md")).unwrap();
    git(&["add", "."]);
    git(&[
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@example.invalid",
        "commit",
        "-m",
        "Skills",
    ]);
    std::fs::create_dir(skills.join("untracked")).unwrap();
    std::fs::write(skills.join("untracked/SKILL.md"), "# Not committed").unwrap();
    assert_eq!(repo_skills(path, "main").unwrap(), ["review"]);
    assert!(repo_skills(path, "missing").is_none());
}

#[test]
fn discovered_repository_skill_can_be_granted_without_typing_an_id() {
    let mut app = crate::tests::fixture();
    app.online = true;
    app.factory_skills.entries = Some(vec![]);
    let project = app.project().unwrap().id;
    app.skill_settings.insert(
        project,
        Pane {
            saved: Some(ProjectSkills {
                revision: factory_core::Revision(1),
                repo_skills: vec![],
                factory_skills: vec![],
            }),
            repository: RepoDiscovery {
                entries: Some(vec!["review".into()]),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let ctx = app.backend.context().clone();
    let mut settings = ProjectSettings::new(project);
    settings.selected = ProjectSection::Skills;
    let mut draw = |app: &mut App, events| {
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| settings.show(ui, app, 580.0));
            },
        );
    };
    let click = |id| {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(id)).unwrap();
        crate::tests::click_events(rect.center())
    };
    draw(&mut app, vec![]);
    draw(
        &mut app,
        click(egui::Id::new(("test-repo-skill-grant", "review"))),
    );
    assert!(app.settings.pending.is_empty());
    draw(&mut app, click(egui::Id::new("test-settings-save")));
    assert_eq!(
        app.settings.pending[0].body["repo_skills"],
        json!(["review"])
    );
}

#[test]
fn factory_skill_checkbox_saves_an_explicit_version() {
    let mut app = crate::tests::fixture();
    app.online = true;
    let id = app.project().unwrap().id;
    let skill = "checklist";
    app.factory_skills.entries = Some(
        [1, 2]
            .into_iter()
            .map(|version| factory_protocol::skills::FactorySkillSummary {
                reference: FactorySkillRef {
                    id: skill.into(),
                    version,
                },
                name: "Checkliste".into(),
                description: String::new(),
                files: vec!["SKILL.md".into()],
            })
            .collect(),
    );
    app.skill_settings.insert(
        id,
        Pane {
            saved: Some(ProjectSkills {
                revision: factory_core::Revision(1),
                repo_skills: vec![],
                factory_skills: vec![],
            }),
            ..Default::default()
        },
    );
    let ctx = app.backend.context().clone();
    let mut settings = ProjectSettings::new(id);
    settings.selected = ProjectSection::Skills;
    let mut draw = |app: &mut App, events| {
        let _ = ctx.run(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| settings.show(ui, app, 580.0));
            },
        );
    };
    let click = |id| {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(id)).unwrap();
        crate::tests::click_events(rect.center())
    };
    draw(&mut app, vec![]);
    draw(
        &mut app,
        click(egui::Id::new(("test-factory-skill-grant", skill))),
    );
    assert_eq!(app.skill_settings[&id].factory[0].version, 2);
    assert!(app.settings.pending.is_empty());
    draw(&mut app, click(egui::Id::new("test-settings-save")));
    let request = &app.settings.pending[0];
    assert_eq!(request.path, format!("/v1/projects/{id}/skills"));
    assert_eq!(
        request.body["factory_skills"],
        json!([{"id": skill, "version": 2}])
    );
}

#[test]
fn project_skill_pane_keeps_saved_data_and_unsaved_selection_without_writes() {
    let mut app = crate::tests::fixture();
    let project = app.project().unwrap().id;
    let mut settings = ProjectSettings::new(project);
    settings.selected = ProjectSection::Skills;
    app.online = false;
    app.skill_settings.insert(
        project,
        Pane {
            saved: Some(ProjectSkills {
                revision: factory_core::Revision(1),
                repo_skills: vec![],
                factory_skills: vec![],
            }),
            draft: vec!["release-checklist".into()],
            ..Default::default()
        },
    );
    let ctx = app.backend.context().clone();
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(950.0, 620.0),
            )),
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| settings.show(ui, &mut app, 410.0));
        },
    );
    assert!(output.shapes.iter().any(|s| matches!(
        &s.shape, egui::epaint::Shape::Text(text) if text.galley.job.text == "release-checklist"
    )));
    let (save, (_, _, pane)): (egui::Rect, (f32, egui::Rect, egui::Rect)) = ctx.data_mut(|d| {
        (
            d.get_temp(egui::Id::new("test-settings-save")).unwrap(),
            d.get_temp(egui::Id::new("test-settings-geometry")).unwrap(),
        )
    });
    assert!((pane.right() - save.right()).abs() < 2.0);
    let bottom = ctx.data_mut(|d| d.get_temp::<f32>(egui::Id::new("test-project-footer-bottom")).unwrap());
    assert!((-1.0..=12.0).contains(&(bottom - save.bottom())), "{bottom} {save:?}");
    assert!(app.settings.pending.is_empty());
}
