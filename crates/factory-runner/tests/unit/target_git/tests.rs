use super::*;

#[test]
fn version_bumps_preserve_prefix_and_ignore_non_release_tags() {
    let tags = "v1.9.4\nv1.10.0\nv42.0.0-rc.1\nv8.03.0\nrelease\n";
    assert_eq!(next_tag(tags, &TargetTag::Patch).unwrap(), "v1.10.1");
    assert_eq!(next_tag(tags, &TargetTag::Minor).unwrap(), "v1.11.0");
    assert_eq!(next_tag(tags, &TargetTag::Major).unwrap(), "v2.0.0");
    assert_eq!(next_tag("1.0.0", &TargetTag::Patch).unwrap(), "1.0.1");
    assert_eq!(next_tag("nightly", &TargetTag::Patch).unwrap(), "v0.1.0");
}

#[test]
fn direct_plan_stages_project_changes_and_tags_the_target_commit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    git(path, &["init", "-b", "main"]).unwrap();
    git(path, &["config", "user.name", "Test"]).unwrap();
    git(path, &["config", "user.email", "test@example.invalid"]).unwrap();
    git(path, &["commit", "--allow-empty", "-m", "Initial"]).unwrap();
    git(path, &["tag", "v2.3.4"]).unwrap();
    fs::write(path.join(".gitignore"), "ignored\n").unwrap();
    fs::write(path.join("ignored"), "generated data").unwrap();
    fs::write(path.join("result"), "staged").unwrap();
    git(path, &["add", "result"]).unwrap();
    fs::write(path.join("result"), "unstaged").unwrap();
    fs::write(path.join("private"), "untracked").unwrap();
    let mut spec = WorkspaceSpec {
        target_git: Some(TargetGitPlan {
            resume: false,
            commit: true,
            tag: Some(TargetTag::Patch),
            push: true,
            commit_message: Some("Requested message".into()),
            remote: None,
        }),
        setup: Some(ProjectSetup {
            repository_source: path.display().to_string(),
            runner_id: RunnerId::new(),
            repository_path: String::new(),
            service_registration: String::new(),
            harness: None,
        }),
        checkpoint: None,
        project_id: ProjectId::new(),
        branch: "factory/unused".into(),
        base_branch: "main".into(),
    };
    let before = git(path, &["rev-parse", "HEAD"]).unwrap();
    let index_before = git(path, &["write-tree"]).unwrap();
    let mut steps = vec![];
    assert!(execute_inner(&spec, None, &mut steps)
        .unwrap_err()
        .to_string()
        .contains("Upstream"));
    assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), before);
    assert_eq!(
        git(path, &["write-tree"]).unwrap(),
        index_before,
        "Invalid push configuration must not stage any files"
    );
    assert_eq!(git(path, &["tag", "--list"]).unwrap(), "v2.3.4");

    git(
        path,
        &[
            "remote",
            "add",
            "upstream",
            "https://example.invalid/project",
        ],
    )
    .unwrap();
    git(path, &["config", "branch.main.remote", "upstream"]).unwrap();
    git(path, &["config", "branch.main.merge", "refs/heads/release"]).unwrap();
    assert_eq!(
        push_destination(
            path,
            &spec,
            spec.target_git.as_ref().unwrap(),
            "refs/heads/main"
        )
        .unwrap(),
        ("upstream".into(), "refs/heads/release".into())
    );
    git(path, &["config", "remote.upstream.mirror", "true"]).unwrap();
    assert!(push_destination(
        path,
        &spec,
        spec.target_git.as_ref().unwrap(),
        "refs/heads/main"
    )
    .is_err());
    spec.target_git.as_mut().unwrap().push = false;
    execute_inner(&spec, None, &mut steps).unwrap();
    assert_eq!(git(path, &["show", "HEAD:result"]).unwrap(), "unstaged");
    assert_eq!(git(path, &["show", "HEAD:private"]).unwrap(), "untracked");
    assert_eq!(
        git(path, &["ls-tree", "--name-only", "HEAD", "--", "ignored"]).unwrap(),
        ""
    );
    assert_eq!(
        git(path, &["log", "-1", "--format=%s"]).unwrap(),
        "Requested message"
    );
    assert_eq!(
        git(path, &["rev-parse", "HEAD"]).unwrap(),
        git(path, &["rev-parse", "v2.3.5"]).unwrap()
    );
    assert_eq!(git(path, &["status", "--porcelain"]).unwrap(), "");
    assert_eq!(git(path, &["branch", "--list", "factory/*"]).unwrap(), "");

    spec.target_git = Some(TargetGitPlan {
        tag: Some(TargetTag::Patch),
        ..Default::default()
    });
    assert!(execute_inner(&spec, Some(&before), &mut vec![]).is_err());
    assert_eq!(git(path, &["tag", "--list"]).unwrap(), "v2.3.4\nv2.3.5");
}

#[test]
fn clean_checkout_still_tags_existing_commits_and_stages_later_deletions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    git(path, &["init", "-b", "main"]).unwrap();
    git(path, &["config", "user.name", "Test"]).unwrap();
    git(path, &["config", "user.email", "test@example.invalid"]).unwrap();
    fs::write(path.join("tracked"), "existing work").unwrap();
    git(path, &["add", "--all"]).unwrap();
    git(path, &["commit", "-m", "Existing local commit"]).unwrap();
    git(path, &["tag", "v1.0.0"]).unwrap();
    let spec = WorkspaceSpec {
        target_git: Some(TargetGitPlan {
            commit: true,
            tag: Some(TargetTag::Patch),
            ..Default::default()
        }),
        setup: Some(ProjectSetup {
            repository_source: path.display().to_string(),
            runner_id: RunnerId::new(),
            repository_path: String::new(),
            service_registration: String::new(),
            harness: None,
        }),
        checkpoint: None,
        project_id: ProjectId::new(),
        branch: "factory/unused".into(),
        base_branch: "main".into(),
    };
    let before = git(path, &["rev-parse", "HEAD"]).unwrap();
    let mut steps = vec![];
    execute_inner(&spec, None, &mut steps).unwrap();
    assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), before);
    assert_eq!(git(path, &["rev-parse", "v1.0.1"]).unwrap(), before);
    assert!(steps
        .iter()
        .any(|s| s.starts_with("Keine offenen Änderungen")));
    fs::remove_file(path.join("tracked")).unwrap();
    execute_inner(&spec, None, &mut vec![]).unwrap();
    assert_eq!(git(path, &["ls-tree", "--name-only", "HEAD"]).unwrap(), "");
    assert_eq!(git(path, &["status", "--porcelain"]).unwrap(), "");
    assert_eq!(
        git(path, &["rev-parse", "v1.0.2"]).unwrap(),
        git(path, &["rev-parse", "HEAD"]).unwrap()
    );
}

#[test]
fn interrupted_git_operation_does_not_stage_uncommitted_work() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    git(path, &["init", "-b", "main"]).unwrap();
    git(path, &["config", "user.name", "Test"]).unwrap();
    git(path, &["config", "user.email", "test@example.invalid"]).unwrap();
    git(path, &["commit", "--allow-empty", "-m", "Initial"]).unwrap();
    fs::write(path.join("untracked"), "preserve").unwrap();
    fs::write(
        path.join(".git/MERGE_HEAD"),
        git(path, &["rev-parse", "HEAD"]).unwrap(),
    )
    .unwrap();
    let spec = WorkspaceSpec {
        target_git: Some(TargetGitPlan {
            commit: true,
            ..Default::default()
        }),
        setup: Some(ProjectSetup {
            repository_source: path.display().to_string(),
            runner_id: RunnerId::new(),
            repository_path: String::new(),
            service_registration: String::new(),
            harness: None,
        }),
        checkpoint: None,
        project_id: ProjectId::new(),
        branch: "factory/unused".into(),
        base_branch: "main".into(),
    };
    assert!(execute_inner(&spec, None, &mut vec![])
        .unwrap_err()
        .to_string()
        .contains("Git-Operation"));
    assert_eq!(git(path, &["diff", "--cached", "--name-only"]).unwrap(), "");
    assert_eq!(
        fs::read_to_string(path.join("untracked")).unwrap(),
        "preserve"
    );
}

fn recovery_fixture(root: &Path, push: bool) -> (Journal, Record, std::path::PathBuf) {
    let path = root.join("project");
    fs::create_dir(&path).unwrap();
    git(&path, &["init", "-b", "main"]).unwrap();
    git(&path, &["config", "user.name", "Test"]).unwrap();
    git(&path, &["config", "user.email", "test@example.invalid"]).unwrap();
    git(&path, &["commit", "--allow-empty", "-m", "Initial"]).unwrap();
    git(&path, &["tag", "v1.0.0"]).unwrap();
    git(
        &path,
        &["remote", "add", "origin", "https://127.0.0.1:1/unreachable"],
    )
    .unwrap();
    git(&path, &["config", "branch.main.remote", "origin"]).unwrap();
    git(&path, &["config", "branch.main.merge", "refs/heads/main"]).unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&root.join("runner.db"), "http://factory.invalid", runner).unwrap();
    let record = journal
        .receive(RunnerCommand {
            intent_key: Some("YOLO-123".into()),
            id: CommandId::new(),
            stream_id: StreamId::new(),
            runner_id: runner,
            ownership_epoch: 1,
            kind: CommandKind::TargetGit,
            state: CommandState::Pending,
            result: None,
            agent_spec: None,
            agent_progress: None,
            created_unix_ms: 1,
            workspace_spec: Some(WorkspaceSpec {
                target_git: Some(TargetGitPlan {
                    commit: true,
                    tag: Some(TargetTag::Patch),
                    push,
                    ..Default::default()
                }),
                setup: Some(ProjectSetup {
                    repository_source: path.display().to_string(),
                    runner_id: runner,
                    repository_path: String::new(),
                    service_registration: String::new(),
                    harness: None,
                }),
                checkpoint: None,
                project_id: ProjectId::new(),
                branch: "factory/unused".into(),
                base_branch: "main".into(),
            }),
        })
        .unwrap();
    (journal, record, path)
}

#[test]
fn failed_push_retry_after_restart_reuses_commit_and_tag_without_staging_new_work() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut record, path) = recovery_fixture(dir.path(), true);
    fs::write(path.join("change"), "requested change").unwrap();
    let (success, summary) = execute(&journal, &mut record, None);
    assert!(!success);
    assert!(
        summary.contains("Remote-Stand konnte nicht gelesen werden"),
        "{summary}"
    );
    let commit = git(&path, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(
        git(&path, &["log", "-1", "--format=%s"]).unwrap(),
        "YOLO-123: Commit project changes"
    );
    assert_eq!(git(&path, &["rev-parse", "v1.0.1"]).unwrap(), commit);
    record.result = Some(CommandOutput::TargetGit {
        git_succeeded: success,
        git_summary: summary,
    });
    journal.save(&record).unwrap();
    let mut next = record.command.clone();
    next.id = CommandId::new();
    next.created_unix_ms += 1;
    next.workspace_spec
        .as_mut()
        .unwrap()
        .target_git
        .as_mut()
        .unwrap()
        .resume = true;
    drop(journal);
    fs::write(path.join("later-user-work"), "do not include on retry").unwrap();
    let journal = Journal::open(
        &dir.path().join("runner.db"),
        "http://factory.invalid",
        next.runner_id,
    )
    .unwrap();
    let mut retry = journal.receive(next).unwrap();
    let (success, summary) = execute(&journal, &mut retry, None);
    assert!(!success);
    assert!(
        summary.contains("Remote-Stand konnte nicht gelesen werden"),
        "{summary}"
    );
    assert_eq!(git(&path, &["rev-parse", "HEAD"]).unwrap(), commit);
    assert_eq!(git(&path, &["tag", "--list"]).unwrap(), "v1.0.0\nv1.0.1");
    assert_eq!(
        git(&path, &["status", "--porcelain"]).unwrap(),
        "?? later-user-work"
    );
    git(
        &path,
        &[
            "remote",
            "set-url",
            "origin",
            "https://127.0.0.1:2/different",
        ],
    )
    .unwrap();
    let (_, summary) = execute(&journal, &mut retry, None);
    assert!(summary.contains("Push-Ziel wurde"), "{summary}");
}

#[test]
fn interrupted_ref_update_reconciles_only_the_pinned_commit_and_refuses_branch_drift() {
    let dir = tempfile::tempdir().unwrap();
    let (_journal, record, path) = recovery_fixture(dir.path(), false);
    fs::write(path.join("change"), "requested change").unwrap();
    let spec = record.command.workspace_spec.as_ref().unwrap();
    let mut saved = None;
    let error = execute_saved(spec, None, None, &mut vec![], &mut saved, |receipt| {
        if receipt.commit.is_some() {
            anyhow::bail!("Simulated crash after write-ahead receipt");
        }
        Ok(())
    })
    .unwrap_err();
    assert!(error.to_string().contains("Simulated crash"));
    let pinned = saved.as_ref().unwrap().commit.clone().unwrap();
    assert_ne!(git(&path, &["rev-parse", "HEAD"]).unwrap(), pinned);
    execute_saved(spec, None, None, &mut vec![], &mut saved, |_| Ok(())).unwrap();
    assert_eq!(git(&path, &["rev-parse", "HEAD"]).unwrap(), pinned);
    execute_saved(spec, None, None, &mut vec![], &mut saved, |_| Ok(())).unwrap();
    assert_eq!(git(&path, &["tag", "--list"]).unwrap(), "v1.0.0\nv1.0.1");
    git(
        &path,
        &["commit", "--allow-empty", "-m", "User changed branch"],
    )
    .unwrap();
    assert!(
        execute_saved(spec, None, None, &mut vec![], &mut saved, |_| Ok(()))
            .unwrap_err()
            .to_string()
            .contains("Zielbranch wurde")
    );
}

#[test]
fn legacy_no_staged_changes_can_be_retried_but_unknown_partial_git_cannot() {
    for known_preflight in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (journal, mut old, path) = recovery_fixture(dir.path(), false);
        old.target_git_started = true;
        old.result = Some(CommandOutput::TargetGit {
            git_succeeded: false,
            git_summary: if known_preflight {
                "Git-Schritte angehalten: Keine gestagten Änderungen zum Committen"
            } else {
                "Git-Schritte angehalten: Push nicht bestätigt"
            }
            .into(),
        });
        journal.save(&old).unwrap();
        fs::write(path.join("change"), "include on first safe attempt").unwrap();
        let mut command = old.command.clone();
        command.id = CommandId::new();
        command.created_unix_ms += 1;
        command
            .workspace_spec
            .as_mut()
            .unwrap()
            .target_git
            .as_mut()
            .unwrap()
            .resume = true;
        let mut next = journal.receive(command).unwrap();
        let (success, summary) = execute(&journal, &mut next, None);
        assert_eq!(success, known_preflight, "{summary}");
        if known_preflight {
            assert_eq!(
                git(&path, &["show", "HEAD:change"]).unwrap(),
                "include on first safe attempt"
            );
        } else {
            assert!(summary.contains("ohne Ausführungsjournal"), "{summary}");
            assert_eq!(git(&path, &["tag", "--list"]).unwrap(), "v1.0.0");
        }
    }
}

#[test]
fn retry_with_missing_journal_never_creates_another_release() {
    let dir = tempfile::tempdir().unwrap();
    let (journal, mut record, path) = recovery_fixture(dir.path(), false);
    // A new pending retry command can arrive after the old journal was lost.
    // Its explicit resume bit must prevent treating it as a fresh release.
    record
        .command
        .workspace_spec
        .as_mut()
        .unwrap()
        .target_git
        .as_mut()
        .unwrap()
        .resume = true;
    fs::write(path.join("user-work"), "preserve").unwrap();
    let (success, summary) = execute(&journal, &mut record, None);
    assert!(!success);
    assert!(summary.contains("Ausführungsjournal"), "{summary}");
    assert_eq!(git(&path, &["tag", "--list"]).unwrap(), "v1.0.0");
    assert_eq!(
        git(&path, &["status", "--porcelain"]).unwrap(),
        "?? user-work"
    );
}
