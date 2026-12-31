use super::*;

#[test]
fn chat_skills_use_live_files_without_a_commit_or_any_git_probe() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace {
        path: dir.path().to_str().unwrap().into(),
        branch: factory_protocol::directs::CHECKOUT_WORKSPACE.into(),
        base_commit: String::new(),
    };
    verify(&workspace, &[]).unwrap();
    fs::write(dir.path().join(".git"), "No Git access allowed").unwrap();
    let skill = dir.path().join(".opencode/skills/review");
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "# Uncommitted skill").unwrap();
    fs::write(skill.join("reference.md"), "untracked reference").unwrap();
    let ids = vec!["review".into()];
    verify(&workspace, &ids).unwrap();
    fs::write(skill.join("reference.md"), "edited during the Chat").unwrap();
    verify(&workspace, &ids).unwrap();
    assert!(verify(&workspace, &["../outside".into()]).is_err());
    assert!(verify(&workspace, &["missing".into()]).is_err());
    fs::remove_file(skill.join("SKILL.md")).unwrap();
    assert!(verify(&workspace, &ids).is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join(".git")).unwrap(),
        "No Git access allowed"
    );
}

#[test]
fn verifies_commit_and_rejects_changed_untracked_and_symlinked_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let skill = root.join(".opencode/skills/review");
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "# Review").unwrap();
    fs::write(skill.join("reference.md"), "original").unwrap();
    git(root, &["init"]).unwrap();
    git(root, &["add", "."]).unwrap();
    git(
        root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "Prepare",
        ],
    )
    .unwrap();
    let workspace = Workspace {
        path: root.to_str().unwrap().into(),
        branch: "test".into(),
        base_commit: git(root, &["rev-parse", "HEAD"]).unwrap(),
    };
    let ids = vec!["review".into()];
    verify(&workspace, &ids).unwrap();
    fs::write(skill.join("reference.md"), "changed").unwrap();
    assert!(verify(&workspace, &ids)
        .unwrap_err()
        .to_string()
        .contains("Git-Stand"));
    fs::write(skill.join("reference.md"), "original").unwrap();
    fs::write(skill.join("extra.md"), "extra").unwrap();
    assert!(verify(&workspace, &ids)
        .unwrap_err()
        .to_string()
        .contains("nicht eingecheckte"));
    fs::remove_file(skill.join("extra.md")).unwrap();
    fs::remove_file(skill.join("reference.md")).unwrap();
    crate::test_symlink_file(skill.join("SKILL.md"), skill.join("reference.md")).unwrap();
    assert!(verify(&workspace, &ids).is_err());
}
