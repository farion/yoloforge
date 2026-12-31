use super::*;
use clap::Parser;
#[cfg(windows)]
#[test]
fn windows_checkpoint_bundle_exports_pinned_commit_from_long_repository_path() {
    let parent = tempfile::tempdir().unwrap();
    let mut repository = fs::canonicalize(parent.path()).unwrap();
    // The metadata root fits MAX_PATH, but refs and object filenames do
    // not, matching the runner's .project-sync/<project> layout.
    while repository.as_os_str().len() < 230 {
        repository.push("sync");
    }
    fs::create_dir_all(&repository).unwrap();
    git(&repository, &["init", "--bare"]).unwrap();
    git(&repository, &["config", "user.name", "Test"]).unwrap();
    git(
        &repository,
        &["config", "user.email", "test@example.invalid"],
    )
    .unwrap();
    let blob =
        workspace::git_input(&repository, &["hash-object", "-w", "--stdin"], b"pinned").unwrap();
    let tree = workspace::git_input(
        &repository,
        &["mktree"],
        format!("100644 blob {blob}\tresult\n").as_bytes(),
    )
    .unwrap();
    let commit = git(
        &repository,
        &["commit-tree", &tree, "-m", "Pinned snapshot"],
    )
    .unwrap();
    let reference = "refs/yoloforge/direct-snapshots/test";
    git(&repository, &["update-ref", reference, &commit]).unwrap();
    let later = git(
        &repository,
        &["commit-tree", &tree, "-p", &commit, "-m", "Later changes"],
    )
    .unwrap();
    git(&repository, &["update-ref", reference, &later]).unwrap();
    fs::write(repository.join("user-notes"), "user changes").unwrap();
    let bundle = repository.join("snapshot.bundle");
    let common = workspace::common_dir(&repository).unwrap();
    create_bundle(&common, &git_path(&bundle).unwrap(), reference, &commit).unwrap();
    let imported = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(imported.path()).unwrap();
    crate::project_sync::init(&root, &commit).unwrap();
    assert_eq!(
        git(
            &root,
            &["bundle", "list-heads", &git_path(&bundle).unwrap()]
        )
        .unwrap(),
        format!("{commit} {reference}")
    );
    workspace::git_bulk(&root, &["bundle", "unbundle", &git_path(&bundle).unwrap()]).unwrap();
    assert_eq!(
        git(&root, &["show", &format!("{commit}:result")]).unwrap(),
        "pinned"
    );
    fs::remove_file(bundle).unwrap();
    assert_eq!(git(&repository, &["rev-parse", reference]).unwrap(), later);
    assert_eq!(
        fs::read_to_string(repository.join("user-notes")).unwrap(),
        "user changes"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn dirty_snapshot_preserves_index_and_worktree_imports_and_replays_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repository");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]).unwrap();
    // Test Git commands ignore global configuration. Keep symlinks enabled
    // in both repositories even when Git for Windows defaults to false.
    git(&repo, &["config", "--local", "core.symlinks", "true"]).unwrap();
    git(&repo, &["config", "user.name", "Test"]).unwrap();
    git(&repo, &["config", "user.email", "test@example.invalid"]).unwrap();
    fs::write(repo.join("tracked"), "initial").unwrap();
    fs::write(repo.join("deleted"), "remove me").unwrap();
    fs::write(repo.join(".gitignore"), "ignored\n").unwrap();
    git(&repo, &["add", "."]).unwrap();
    git(&repo, &["commit", "-m", "initial"]).unwrap();
    let runner = RunnerId::new();
    let stream = StreamId::new();
    let project = ProjectId::new();
    let mapping = dir.path().join("mapping.json");
    fs::write(
        &mapping,
        serde_json::json!({project.to_string():repo}).to_string(),
    )
    .unwrap();
    let root = dir.path().join("worktrees");
    let db = dir.path().join("journal");
    let journal = Journal::open(&db, "http://localhost:7432", runner).unwrap();
    let mut cmd = RunnerCommand {
        intent_key: None,
        id: CommandId::new(),
        stream_id: stream,
        runner_id: runner,
        ownership_epoch: 1,
        kind: CommandKind::PrepareWorkspace,
        state: CommandState::Accepted,
        result: None,
        workspace_spec: Some(WorkspaceSpec {
            target_git: None,
            setup: None,
            checkpoint: None,
            project_id: project,
            branch: format!("factory/{stream}"),
            base_branch: "main".into(),
        }),
        agent_spec: None,
        agent_progress: None,
        created_unix_ms: 1770000000000,
    };
    let CommandOutput::Workspace { workspace: work } =
        workspace::prepare(&journal, &cmd, Some(&mapping), &root)
    else {
        panic!("prepare failed")
    };
    let path = Path::new(&work.path);
    fs::write(path.join("tracked"), "staged version").unwrap();
    git(path, &["add", "tracked"]).unwrap();
    fs::write(path.join("tracked"), "working version").unwrap();
    fs::remove_file(path.join("deleted")).unwrap();
    fs::write(path.join("untracked-ü"), [0, 1, 2, 255]).unwrap();
    fs::write(path.join("ignored"), "do not archive").unwrap();
    crate::test_symlink_file("tracked", path.join("link")).unwrap();
    let head = git(path, &["rev-parse", "HEAD"]).unwrap();
    let status = git(path, &["status", "--porcelain=v1"]).unwrap();
    let staged = git(path, &["diff", "--cached", "--binary"]).unwrap();
    cmd.id = CommandId::new();
    cmd.kind = CommandKind::Checkpoint;
    let mut record = journal.receive(cmd.clone()).unwrap();
    let args = Args::try_parse_from([
        "factory-runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--repositories",
        mapping.to_str().unwrap(),
        "--workspace-root",
        root.to_str().unwrap(),
    ])
    .unwrap();
    let spec = CheckpointSpec {
        committed_only: false,
        project_result: None,
        command_id: cmd.id,
        source_commands: vec![],
        stopped_runtimes: vec![],
        context: serde_json::to_value(CheckpointContext {
            project_id: cmd.workspace_spec.as_ref().unwrap().project_id,
            stream_id: cmd.stream_id,
            goal: "test context".into(),
            ticket_ids: vec![],
            branch: cmd.workspace_spec.as_ref().unwrap().branch.clone(),
            predecessor_checkpoint: None,
            profile: ExecutionProfile::default(),
            knowledge: String::new(),
            archives_may_be_incomplete: false,
        })
        .unwrap()
        .to_string(),
    };
    // A rejected plan must leave the record saveable, including on the
    // next poll after an optional Direct snapshot failed.
    let invalid = CheckpointSpec {
        context: String::new(),
        ..spec.clone()
    };
    assert!(capture(&journal, &mut record, &args, &invalid).is_err());
    assert!(record.checkpoint.is_none());
    journal.save(&record).unwrap();
    let result = capture(&journal, &mut record, &args, &spec).unwrap();
    assert!(result.manifest_path.is_empty());
    assert!(!Path::new(&result.bundle_path)
        .parent()
        .unwrap()
        .join("manifest.json")
        .exists());
    assert_eq!(git(path, &["rev-parse", "HEAD"]).unwrap(), head);
    assert_eq!(git(path, &["status", "--porcelain=v1"]).unwrap(), status);
    assert_eq!(
        git(path, &["diff", "--cached", "--binary"]).unwrap(),
        staged
    );
    let imported = dir.path().join("imported");
    fs::create_dir(&imported).unwrap();
    git(&imported, &["init"]).unwrap();
    git(&imported, &["config", "--local", "core.symlinks", "true"]).unwrap();
    git(
        &imported,
        &[
            "fetch",
            &git_path(Path::new(&result.bundle_path)).unwrap(),
            &format!("refs/yoloforge/checkpoints/{}", cmd.id),
        ],
    )
    .unwrap();
    let link = git(&imported, &["ls-tree", &result.commit, "--", "link"]).unwrap();
    assert!(
        link.starts_with("120000 blob "),
        "Expected a Git symlink: {link}"
    );
    git(&imported, &["checkout", "--detach", &result.commit]).unwrap();
    assert_eq!(
        fs::read_to_string(imported.join("tracked")).unwrap(),
        "working version"
    );
    assert_eq!(
        fs::read(imported.join("untracked-ü")).unwrap(),
        vec![0, 1, 2, 255]
    );
    assert_eq!(
        fs::read_link(imported.join("link")).unwrap(),
        Path::new("tracked")
    );
    assert!(!imported.join("deleted").exists());
    assert!(!imported.join("ignored").exists());
    // Automatic transfer uses committed files only and the target has no
    // mapping, clone or access to the source folder.
    let mut automatic = cmd.clone();
    automatic.id = CommandId::new();
    let mut auto_record = journal.receive(automatic.clone()).unwrap();
    let committed = capture(
        &journal,
        &mut auto_record,
        &args,
        &CheckpointSpec {
            command_id: automatic.id,
            committed_only: true,
            ..spec.clone()
        },
    )
    .unwrap();
    let mut result_cmd = automatic.clone();
    result_cmd.id = CommandId::new();
    let mut result_record = journal.receive(result_cmd.clone()).unwrap();
    let error = capture(
        &journal,
        &mut result_record,
        &args,
        &CheckpointSpec {
            command_id: result_cmd.id,
            committed_only: true,
            project_result: Some(ProjectCheckpointOrigin {
                runner_id: runner,
                repository: "/source".into(),
                repository_path: String::new(),
                base_branch: "main".into(),
            }),
            ..spec.clone()
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("Commit the intended changes"));
    let import = CheckpointImport {
        command_id: automatic.id,
        commit: committed.commit.clone(),
        bundle_sha256: committed.bundle_sha256.clone(),
        bundle_bytes: committed.bundle_bytes,
    };
    let target = RunnerId::new();
    // Exercise a deeply nested workspace root. Managed checkpoint
    // repositories must keep Git metadata in their separate flat layout.
    let target_root = fs::canonicalize(dir.path())
        .unwrap()
        .join("target")
        .join("checkpoint-handoff".repeat(5));
    install_bundle(&target_root, &import, &bundle_bytes(&committed).unwrap()).unwrap();
    let target_journal =
        Journal::open(&dir.path().join("target.sqlite3"), &args.server, target).unwrap();
    let mut target_command = cmd.clone();
    target_command.id = CommandId::new();
    target_command.runner_id = target;
    target_command.kind = CommandKind::PrepareWorkspace;
    target_command.ownership_epoch = 2;
    let workspace_spec = target_command.workspace_spec.as_mut().unwrap();
    workspace_spec.branch = format!("factory/{stream}-epoch-2");
    workspace_spec.setup = Some(ProjectSetup {
        runner_id: target,
        repository_source: CHECKPOINT_REPOSITORY.into(),
        repository_path: String::new(),
        service_registration: String::new(),
        harness: None,
    });
    workspace_spec.checkpoint = Some(import);
    let mut record = target_journal.receive(target_command.clone()).unwrap();
    let target_args = Args {
        id: target,
        repositories: None,
        workspace_root: Some(target_root.clone()),
        ..args.clone()
    };
    crate::managed::ensure_repository(&target_journal, &mut record, &target_args)
        .await
        .unwrap();
    let prepared = workspace::prepare(&target_journal, &target_command, None, &target_root);
    let CommandOutput::Workspace { workspace } = prepared else {
        panic!("checkpoint did not prepare a new target workspace: {prepared:?}")
    };
    let restored = Path::new(&workspace.path);
    assert_eq!(
        fs::read_to_string(restored.join("tracked")).unwrap(),
        "initial"
    );
    assert!(restored.join("deleted").exists());
    assert!(!restored.join("untracked-ü").exists());
    fs::write(restored.join("tracked"), "remote result").unwrap();
    git(restored, &["add", "tracked"]).unwrap();
    git(
        restored,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "remote result",
        ],
    )
    .unwrap();
    let mut result_command = target_command.clone();
    result_command.id = CommandId::new();
    result_command.kind = CommandKind::Checkpoint;
    let mut result_record = target_journal.receive(result_command.clone()).unwrap();
    let result_checkpoint = capture(
        &target_journal,
        &mut result_record,
        &target_args,
        &CheckpointSpec {
            command_id: result_command.id,
            committed_only: true,
            project_result: Some(ProjectCheckpointOrigin {
                runner_id: runner,
                repository: "/source".into(),
                repository_path: String::new(),
                base_branch: "main".into(),
            }),
            ..spec.clone()
        },
    )
    .unwrap();
    assert_eq!(
        git(
            restored,
            &["show", &format!("{}:tracked", result_checkpoint.commit)]
        )
        .unwrap(),
        "remote result"
    );
    assert_eq!(
        fs::read_to_string(path.join("tracked")).unwrap(),
        "working version"
    );
    let returned = CheckpointImport {
        command_id: result_command.id,
        commit: result_checkpoint.commit.clone(),
        bundle_sha256: result_checkpoint.bundle_sha256.clone(),
        bundle_bytes: result_checkpoint.bundle_bytes,
    };
    install_bundle(&root, &returned, &bundle_bytes(&result_checkpoint).unwrap()).unwrap();
    let mut return_spec = cmd.workspace_spec.clone().unwrap();
    return_spec.checkpoint = Some(returned);
    return_spec.setup = Some(ProjectSetup {
        runner_id: runner,
        repository_source: CHECKPOINT_RETURN.into(),
        repository_path: repo.display().to_string(),
        service_registration: String::new(),
        harness: None,
    });
    fs::write(repo.join("tracked"), "personal edit").unwrap();
    assert!(crate::publication::return_checkpoint(&root, &return_spec).is_err());
    assert_eq!(
        fs::read_to_string(repo.join("tracked")).unwrap(),
        "personal edit"
    );
    fs::write(repo.join("tracked"), "initial").unwrap();
    let receipt = crate::publication::return_checkpoint(&root, &return_spec).unwrap();
    assert_eq!(receipt.base_commit, result_checkpoint.commit);
    assert_eq!(
        fs::read_to_string(repo.join("tracked")).unwrap(),
        "remote result"
    );
    assert_eq!(
        crate::publication::return_checkpoint(&root, &return_spec).unwrap(),
        receipt
    );
    let mirror = fs::canonicalize(dir.path())
        .unwrap()
        .join("mirrors")
        .join("project");
    fs::create_dir(mirror.parent().unwrap()).unwrap();
    return_spec.setup.as_mut().unwrap().repository_path = mirror.display().to_string();
    let mirror_receipt = crate::publication::return_checkpoint(&root, &return_spec).unwrap();
    assert_eq!(Path::new(&mirror_receipt.path), mirror);
    assert_eq!(mirror_receipt.base_commit, result_checkpoint.commit);
    assert_eq!(
        fs::read_to_string(mirror.join("tracked")).unwrap(),
        "remote result"
    );
    assert_eq!(
        git(&mirror, &["status", "--porcelain", "--untracked-files=all"]).unwrap(),
        ""
    );
    // Replay must retain the pinned tree even if a human edits the worktree later.
    fs::write(path.join("tracked"), "later user edit").unwrap();
    drop(journal);
    let journal = Journal::open(&db, "http://localhost:7432", runner).unwrap();
    let mut record = journal.record(cmd.id).unwrap().unwrap();
    assert_eq!(
        capture(&journal, &mut record, &args, &spec).unwrap(),
        result
    );
    // Recover a crash after saving artifact intent but before publishing the bundle.
    fs::remove_file(&result.bundle_path).unwrap();
    assert_eq!(
        capture(&journal, &mut record, &args, &spec).unwrap(),
        result
    );
    fs::write(&result.bundle_path, "foreign artifact").unwrap();
    assert!(capture(&journal, &mut record, &args, &spec).is_err());
    assert_eq!(
        fs::read_to_string(&result.bundle_path).unwrap(),
        "foreign artifact"
    );
    assert_eq!(
        fs::read_to_string(path.join("tracked")).unwrap(),
        "later user edit"
    );
}

#[test]
fn imported_direct_snapshot_keeps_its_inherited_changes_in_the_review_base() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&target).unwrap();
    git(&source, &["init", "-b", "main"]).unwrap();
    git(&target, &["init", "-b", "main"]).unwrap();
    git(
        &source,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "base",
        ],
    )
    .unwrap();
    let base = git(&source, &["rev-parse", "HEAD"]).unwrap();
    fs::write(source.join("change"), "from the Direct").unwrap();
    git(&source, &["add", "change"]).unwrap();
    git(
        &source,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "-m",
            "snapshot",
        ],
    )
    .unwrap();
    let commit = git(&source, &["rev-parse", "HEAD"]).unwrap();
    let command_id = CommandId::new();
    let reference = direct_snapshot_ref(command_id);
    git(&source, &["update-ref", &reference, &commit]).unwrap();
    let bundle = dir.path().join("test.bundle");
    git(
        &source,
        &["bundle", "create", &git_path(&bundle).unwrap(), &reference],
    )
    .unwrap();
    let (bundle_sha256, bundle_bytes) = digest(&bundle).unwrap();
    let import = CheckpointImport {
        command_id,
        commit: commit.clone(),
        bundle_sha256,
        bundle_bytes,
    };
    install_bundle(dir.path(), &import, &fs::read(bundle).unwrap()).unwrap();
    assert_eq!(
        import_objects(&target, dir.path(), &import).unwrap(),
        commit
    );
    assert_eq!(
        git(&target, &["show", &format!("{commit}:change")]).unwrap(),
        "from the Direct"
    );
    assert_eq!(
        publication_base(&target, dir.path(), Some(&import), commit).unwrap(),
        base
    );
}
