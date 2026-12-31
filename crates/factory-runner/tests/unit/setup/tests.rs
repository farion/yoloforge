use super::*;
#[test]
fn workspace_diagnostics_fit_the_single_line_wire_limit_in_bytes() {
    let error = workspace_error(format!("Git-Basis fehlt:\n{}", "ä".repeat(240)));
    let CommandOutput::WorkspaceError { workspace_error } = error else {
        panic!()
    };
    assert!(workspace_error.starts_with("Git-Basis fehlt: "));
    assert!(!workspace_error.chars().any(char::is_control));
    assert!(workspace_error.ends_with('…'));
    assert!(workspace_error.len() <= 240);
}
#[tokio::test(flavor = "multi_thread")]
async fn chat_resolves_runner_main_and_preserves_changes_across_turns_and_restart() {
    use clap::Parser;
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let root = dir
        .path()
        .canonicalize()
        .unwrap()
        .join("runner root with spaces");
    let project = ProjectId::new();
    let cache = crate::project_sync::repo(&root, project).unwrap();
    crate::project_sync::init(&cache, "").unwrap();
    let tree = workspace::git(&cache, &["mktree"]).unwrap();
    let commit = workspace::git_env(
        &cache,
        &["commit-tree", &tree, "-m", "fixture"],
        &[
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
        ],
    )
    .unwrap();
    workspace::git(&cache, &["update-ref", "refs/heads/main", &commit]).unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
    let mut record = journal.receive(serde_json::from_value(json!({
        "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":runner,"ownership_epoch":1,
        "kind":"prepare_workspace","state":"accepted","created_unix_ms":1,
        "workspace_spec":{"project_id":project,"branch":factory_protocol::directs::CHECKOUT_WORKSPACE,
            "base_branch":"main"}
    })).unwrap()).unwrap();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        root.to_str().unwrap(),
    ])
    .unwrap();
    let output = prepare(
        &journal,
        &mut record,
        &args,
        &crate::startup::Updates::default(),
        None,
    )
    .await
    .unwrap();
    let CommandOutput::Workspace { workspace } = output else {
        panic!("{output:?}");
    };
    let checkout = root.join(".project-main").join(project.to_string());
    assert_eq!(Path::new(&workspace.path).canonicalize().unwrap(), checkout);
    assert_eq!(workspace::common_dir(&checkout).unwrap(), cache);
    assert_eq!(
        workspace::git(&checkout, &["rev-parse", "HEAD"]).unwrap(),
        commit
    );
    fs::write(checkout.join("staged.txt"), "staged work").unwrap();
    workspace::git(&checkout, &["add", "staged.txt"]).unwrap();
    fs::write(checkout.join("staged.txt"), "unstaged work").unwrap();
    fs::write(checkout.join("dirty.txt"), "untracked work").unwrap();
    fs::write(checkout.join("opencode.json"), "{}").unwrap();
    workspace::git(&checkout, &["switch", "-c", "user-branch"]).unwrap();
    let status = workspace::git(&checkout, &["status", "--porcelain"]).unwrap();
    let index = fs::read(
        PathBuf::from(workspace::git(&checkout, &["rev-parse", "--absolute-git-dir"]).unwrap())
            .join("index"),
    )
    .unwrap();
    let newer = workspace::git_env(
        &cache,
        &["commit-tree", &tree, "-p", &commit, "-m", "new shared base"],
        &[
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
        ],
    )
    .unwrap();
    workspace::git(&cache, &["update-ref", "refs/heads/main", &newer, &commit]).unwrap();
    assert!(
        workspace.base_commit.is_empty(),
        "Chat does not inspect or pin HEAD"
    );
    assert!(
        !workspace::has_plan(&journal, &record.command).unwrap(),
        "Chat creates no worktree plan"
    );
    let mut command = record.command.clone();
    command.id = CommandId::new();
    command.kind = CommandKind::RunAgent;
    command.agent_spec = Some(serde_json::from_value(json!({
        "role":factory_protocol::directs::ROLE,"prompt":"hello","profile":ExecutionProfile::default()
    })).unwrap());
    record = journal.receive(command).unwrap();
    assert_eq!(
        crate::publication::execution_workspace(&journal, &record, &args, true).unwrap(),
        workspace
    );
    assert!(record.checkpoint.is_none());
    assert!(record.publication_notice.is_none());
    assert_eq!(
        fs::read_to_string(checkout.join("dirty.txt")).unwrap(),
        "untracked work"
    );
    assert_eq!(
        fs::read_to_string(checkout.join("opencode.json")).unwrap(),
        "{}"
    );
    record.agent = Some(
        serde_json::from_value(json!({
            "workspace":workspace,
            "endpoint":"http://127.0.0.1:1",
            "session_attempted":true,"prompt_attempted":true
        }))
        .unwrap(),
    );
    record.reported = true;
    journal.save(&record).unwrap();
    let mut next = record.command.clone();
    next.id = CommandId::new();
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: record.command.id,
        previous_command_id: record.command.id,
    });
    for personal in [
        "/personal/project",
        "C:/Users/project",
        r"\\?\C:\Users\project",
        r"\\server\share\project",
        "relative/project",
    ] {
        next.workspace_spec.as_mut().unwrap().setup = Some(ProjectSetup {
            runner_id: runner,
            repository_source: personal.into(),
            repository_path: personal.into(),
            service_registration: String::new(),
            harness: None,
        });
        assert_eq!(
            workspace::chat_workspace(&journal, &next, &root).unwrap(),
            workspace
        );
    }
    drop(journal);
    let journal = Journal::open(&dir.path().join("journal"), "http://127.0.0.1:1", runner).unwrap();
    assert_eq!(
        workspace::chat_workspace(&journal, &next, &root).unwrap(),
        workspace
    );
    assert_eq!(
        workspace::git(&checkout, &["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "user-branch"
    );
    assert_eq!(
        workspace::git(&checkout, &["rev-parse", "HEAD"]).unwrap(),
        commit,
        "Advancing the background cache must not advance the Chat's HEAD"
    );
    assert_eq!(
        workspace::git(&checkout, &["status", "--porcelain"]).unwrap(),
        status
    );
    assert_eq!(
        fs::read(
            PathBuf::from(workspace::git(&checkout, &["rev-parse", "--absolute-git-dir"]).unwrap())
                .join("index")
        )
        .unwrap(),
        index
    );
    assert_eq!(
        fs::read_to_string(checkout.join("staged.txt")).unwrap(),
        "unstaged work"
    );
    next.workspace_spec.as_mut().unwrap().branch = "factory/old-chat".into();
    assert!(
        workspace::chat_workspace(&journal, &next, &root).is_err(),
        "Chat cannot fall back to a Factory workspace"
    );
    assert!(!record.archive.finished);
    assert!(!journal.has_conversation_archive(record.command.id));
    let other = ProjectId::new();
    next.workspace_spec.as_mut().unwrap().branch =
        factory_protocol::directs::CHECKOUT_WORKSPACE.into();
    next.workspace_spec.as_mut().unwrap().project_id = other;
    assert!(
        workspace::chat_workspace(&journal, &next, &root).is_err(),
        "Never fall back to a personal checkout"
    );
    assert!(!root.join(".project-main").join(other.to_string()).exists());
}

#[test]
fn harness_replay_never_overwrites_existing_configuration_or_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let config = serde_json::json!({"mcp":{"servers":{}},"instructions":["RULES.md"]});
    harness(dir.path(), &config).unwrap();
    harness(dir.path(), &config).unwrap();
    fs::write(dir.path().join("opencode.json"), "user changes").unwrap();
    assert!(harness(dir.path(), &config).is_err());
    assert_eq!(
        fs::read_to_string(dir.path().join("opencode.json")).unwrap(),
        "user changes"
    );
    let second = tempfile::tempdir().unwrap();
    fs::write(second.path().join("opencode.jsonc"), "{}").unwrap();
    assert!(harness(second.path(), &config).is_err());
    let third = tempfile::tempdir().unwrap();
    crate::test_symlink_file(
        dir.path().join("opencode.json"),
        third.path().join("opencode.json"),
    )
    .unwrap();
    assert!(harness(third.path(), &config).is_err());
}
