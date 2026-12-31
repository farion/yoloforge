use super::*;

#[cfg(windows)]
#[test]
fn git_paths_use_drive_or_unc_syntax_without_verbatim_prefix() {
    for (path, expected) in [
        (r"\\?\C:\test folder\repo", "C:/test folder/repo"),
        (r"C:\test folder\repo", "C:/test folder/repo"),
        (r"\\?\UNC\server\share\repo", "//server/share/repo"),
        (r"\\server\share\repo", "//server/share/repo"),
    ] {
        assert_eq!(git_path(Path::new(path)).unwrap(), expected);
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    repository: PathBuf,
    mapping: PathBuf,
    root: PathBuf,
    journal_path: PathBuf,
    journal: Journal,
    project: ProjectId,
    runner: RunnerId,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repository = dir.path().join("source");
        fs::create_dir(&repository).unwrap();
        git(&repository, &["init", "-b", "main"]).unwrap();
        git(&repository, &["config", "user.name", "Factory Test"]).unwrap();
        git(
            &repository,
            &["config", "user.email", "factory@example.invalid"],
        )
        .unwrap();
        fs::write(repository.join("file.txt"), "initial\n").unwrap();
        git(&repository, &["add", "file.txt"]).unwrap();
        git(&repository, &["commit", "-m", "initial"]).unwrap();
        let project = ProjectId::new();
        let runner = RunnerId::new();
        let mapping = dir.path().join("repositories.json");
        fs::write(
            &mapping,
            serde_json::to_vec(&BTreeMap::from([(project, repository.clone())])).unwrap(),
        )
        .unwrap();
        let journal_path = dir.path().join("journal.db");
        let journal = Journal::open(&journal_path, "http://localhost:7432", runner).unwrap();
        let root = dir.path().join("workspaces");
        Self {
            _dir: dir,
            repository,
            mapping,
            root,
            journal_path,
            journal,
            project,
            runner,
        }
    }
    fn command(&self) -> RunnerCommand {
        let stream_id = StreamId::new();
        RunnerCommand {
            intent_key: None,
            id: CommandId::new(),
            stream_id,
            runner_id: self.runner,
            ownership_epoch: 1,
            kind: CommandKind::PrepareWorkspace,
            agent_spec: None,
            agent_progress: None,
            state: CommandState::Accepted,
            result: None,
            created_unix_ms: 1,
            workspace_spec: Some(WorkspaceSpec {
                target_git: None,
                setup: None,
                checkpoint: None,
                project_id: self.project,
                branch: format!("factory/{stream_id}"),
                base_branch: "main".into(),
            }),
        }
    }
    fn prepare(&self, command: &RunnerCommand) -> Result<Workspace> {
        prepare_inner(
            &self.journal,
            command,
            Some(&self.mapping),
            &self.root,
            false,
            || {},
        )
    }
    fn plan(&self, command: &RunnerCommand) -> Plan {
        self.journal
            .workspace_plan(&command.stream_id.to_string())
            .unwrap()
            .unwrap()
    }
}
#[test]
fn chat_reuses_journaled_main_after_sync_cache_appears_and_preserves_other_workspaces() {
    let f = Fixture::new();
    let intent = f.command();
    let intent_workspace = f.prepare(&intent).unwrap();
    fs::write(
        Path::new(&intent_workspace.path).join("keep"),
        "intent work",
    )
    .unwrap();
    fs::write(f.repository.join("personal"), "personal work").unwrap();
    let root = f.root.canonicalize().unwrap();
    let mut command = f.command();
    let repository = root
        .join(".repositories")
        .join(f.project.to_string())
        .join(command.id.to_string());
    fs::create_dir_all(repository.parent().unwrap()).unwrap();
    git(
        &root,
        &[
            "clone",
            "--bare",
            "--no-hardlinks",
            "--no-tags",
            &git_path(&f.repository).unwrap(),
            &git_path(&repository).unwrap(),
        ],
    )
    .unwrap();
    command.workspace_spec.as_mut().unwrap().setup = Some(ProjectSetup {
        runner_id: f.runner,
        repository_source: "factory:managed".into(),
        repository_path: String::new(),
        service_registration: String::new(),
        harness: None,
    });
    let mut record = f.journal.receive(command.clone()).unwrap();
    record.repository = Some(crate::managed::Plan {
        source: "factory:managed".into(),
        branch: "main".into(),
        path: repository.clone(),
        attempted: true,
        ready: true,
        create_local: false,
    });
    f.journal.bind_repository(&record).unwrap();
    command.workspace_spec.as_mut().unwrap().branch =
        factory_protocol::directs::CHECKOUT_WORKSPACE.into();
    command.workspace_spec.as_mut().unwrap().setup = None;
    // Even a partially downloaded sync cache must not hide a ready legacy repository.
    let cache = crate::project_sync::repo(&root, f.project).unwrap();
    crate::project_sync::init(&cache, "").unwrap();
    let main = chat_workspace(&f.journal, &command, &root).unwrap();
    assert_eq!(common_dir(Path::new(&main.path)).unwrap(), repository);
    fs::write(Path::new(&main.path).join("file.txt"), "chat work").unwrap();
    crate::project_sync::fetch(&cache, &repository, "refs/heads/main:refs/heads/main").unwrap();
    assert_eq!(chat_workspace(&f.journal, &command, &root).unwrap(), main);
    assert_eq!(
        fs::read_to_string(Path::new(&main.path).join("file.txt")).unwrap(),
        "chat work"
    );
    assert_eq!(
        fs::read_to_string(Path::new(&intent_workspace.path).join("keep")).unwrap(),
        "intent work"
    );
    assert_eq!(
        fs::read_to_string(f.repository.join("personal")).unwrap(),
        "personal work"
    );
    assert!(git(&repository, &["tag", "--list"]).unwrap().is_empty());
    assert!(git(&cache, &["tag", "--list"]).unwrap().is_empty());
}

#[test]
fn chat_reopens_existing_project_main_without_cache_or_repository_binding() {
    for linked in [false, true] {
        let f = Fixture::new();
        fs::create_dir_all(&f.root).unwrap();
        let root = f.root.canonicalize().unwrap();
        let path = root.join(".project-main").join(f.project.to_string());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let repository = if linked {
            let repository = root
                .join(".repositories")
                .join(f.project.to_string())
                .join(CommandId::new().to_string());
            fs::create_dir_all(repository.parent().unwrap()).unwrap();
            git(
                &root,
                &[
                    "clone",
                    "--bare",
                    &git_path(&f.repository).unwrap(),
                    &git_path(&repository).unwrap(),
                ],
            )
            .unwrap();
            git(
                &repository,
                &[
                    "worktree",
                    "add",
                    "--detach",
                    "--",
                    &git_path(&path).unwrap(),
                    "main",
                ],
            )
            .unwrap();
            repository
        } else {
            git(
                &root,
                &[
                    "clone",
                    &git_path(&f.repository).unwrap(),
                    &git_path(&path).unwrap(),
                ],
            )
            .unwrap();
            path.join(".git")
        };
        git(&path, &["switch", "-c", "user-work"]).unwrap();
        fs::write(path.join("file.txt"), "staged").unwrap();
        git(&path, &["add", "file.txt"]).unwrap();
        fs::write(path.join("file.txt"), "unstaged").unwrap();
        fs::write(path.join("untracked"), "keep").unwrap();
        let head = git(&path, &["rev-parse", "HEAD"]).unwrap();
        let git_dir = PathBuf::from(git(&path, &["rev-parse", "--absolute-git-dir"]).unwrap());
        let index = fs::read(git_dir.join("index")).unwrap();
        let mut command = f.command();
        command.workspace_spec.as_mut().unwrap().branch =
            factory_protocol::directs::CHECKOUT_WORKSPACE.into();
        // Both a missing cache and a new, empty cache are independent of
        // existing main. A fresh journal has no legacy repository binding.
        for cache_exists in [false, true] {
            if cache_exists {
                crate::project_sync::init(
                    &crate::project_sync::repo(&root, f.project).unwrap(),
                    "",
                )
                .unwrap();
            }
            let main = chat_workspace(&f.journal, &command, &root).unwrap();
            assert_eq!(Path::new(&main.path).canonicalize().unwrap(), path);
            assert_eq!(common_dir(&path).unwrap(), repository);
            assert_eq!(
                git(&path, &["symbolic-ref", "--short", "HEAD"]).unwrap(),
                "user-work"
            );
            assert_eq!(git(&path, &["rev-parse", "HEAD"]).unwrap(), head);
            assert_eq!(fs::read(git_dir.join("index")).unwrap(), index);
            assert_eq!(
                fs::read_to_string(path.join("file.txt")).unwrap(),
                "unstaged"
            );
            assert_eq!(fs::read_to_string(path.join("untracked")).unwrap(), "keep");
        }
    }
}

#[test]
fn chat_rejects_main_linked_to_another_projects_repository() {
    let f = Fixture::new();
    fs::create_dir_all(&f.root).unwrap();
    let root = f.root.canonicalize().unwrap();
    let foreign = crate::project_sync::repo(&root, ProjectId::new()).unwrap();
    crate::project_sync::init(&foreign, "").unwrap();
    crate::project_sync::fetch(&foreign, &f.repository, "refs/heads/main:refs/heads/main").unwrap();
    let path = root.join(".project-main").join(f.project.to_string());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    git(
        &foreign,
        &[
            "worktree",
            "add",
            "--detach",
            "--",
            &git_path(&path).unwrap(),
            "main",
        ],
    )
    .unwrap();
    fs::write(path.join("keep"), "foreign work").unwrap();
    let mut command = f.command();
    command.workspace_spec.as_mut().unwrap().branch =
        factory_protocol::directs::CHECKOUT_WORKSPACE.into();
    assert!(chat_workspace(&f.journal, &command, &root)
        .unwrap_err()
        .to_string()
        .contains("Runner main belongs to another repository"));
    assert_eq!(
        fs::read_to_string(path.join("keep")).unwrap(),
        "foreign work"
    );
}

#[test]
fn chat_never_adopts_or_overwrites_an_occupied_main_directory() {
    let f = Fixture::new();
    fs::create_dir_all(&f.root).unwrap();
    let root = f.root.canonicalize().unwrap();
    let cache = crate::project_sync::repo(&root, f.project).unwrap();
    crate::project_sync::init(&cache, "").unwrap();
    crate::project_sync::fetch(&cache, &f.repository, "refs/heads/main:refs/heads/main").unwrap();
    let path = root.join(".project-main").join(f.project.to_string());
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("keep"), "existing changes").unwrap();
    let mut command = f.command();
    command.workspace_spec.as_mut().unwrap().branch =
        factory_protocol::directs::CHECKOUT_WORKSPACE.into();
    assert!(chat_workspace(&f.journal, &command, &root).is_err());
    assert_eq!(
        fs::read_to_string(path.join("keep")).unwrap(),
        "existing changes"
    );
    assert!(!path.join(".git").exists());
}

#[test]
fn draft_discard_removes_only_the_verified_linked_worktree_and_is_replayable() {
    let f = Fixture::new();
    let a = f.command();
    let b = f.command();
    let first = f.prepare(&a).unwrap();
    let second = f.prepare(&b).unwrap();
    fs::write(Path::new(&first.path).join("unpublished"), "discard me").unwrap();
    fs::write(Path::new(&second.path).join("unpublished"), "other intent").unwrap();
    fs::write(f.repository.join("file.txt"), "user change").unwrap();
    assert!(discard(&f.journal, &a, &second, &f.root, true, true).is_err());
    assert!(discard(&f.journal, &a, &first, &f.root, false, true).is_err());
    discard(&f.journal, &a, &first, &f.root, false, false).unwrap();
    discard(&f.journal, &a, &first, &f.root, true, true).unwrap();
    assert!(!Path::new(&first.path).exists());
    discard(&f.journal, &a, &first, &f.root, true, true).unwrap();
    assert_eq!(
        fs::read_to_string(Path::new(&second.path).join("unpublished")).unwrap(),
        "other intent"
    );
    assert_eq!(
        fs::read_to_string(f.repository.join("file.txt")).unwrap(),
        "user change"
    );
    fs::create_dir(&first.path).unwrap();
    fs::write(Path::new(&first.path).join("keep"), "replacement").unwrap();
    assert!(discard(&f.journal, &a, &first, &f.root, true, true).is_err());
    assert_eq!(
        fs::read_to_string(Path::new(&first.path).join("keep")).unwrap(),
        "replacement"
    );
}

#[test]
fn two_streams_are_isolated_and_replay_preserves_dirty_source_and_worktrees() {
    let fixture = Fixture::new();
    fs::write(fixture.repository.join("file.txt"), "user source changes\n").unwrap();
    let a = fixture.command();
    let b = fixture.command();
    let first = fixture.prepare(&a).unwrap();
    let second = fixture.prepare(&b).unwrap();
    fs::write(Path::new(&first.path).join("file.txt"), "stream A\n").unwrap();
    fs::write(Path::new(&second.path).join("file.txt"), "stream B\n").unwrap();
    assert_eq!(fixture.prepare(&a).unwrap(), first);
    assert_eq!(
        fs::read_to_string(fixture.repository.join("file.txt")).unwrap(),
        "user source changes\n"
    );
    assert_eq!(
        fs::read_to_string(Path::new(&first.path).join("file.txt")).unwrap(),
        "stream A\n"
    );
    assert_eq!(
        fs::read_to_string(Path::new(&second.path).join("file.txt")).unwrap(),
        "stream B\n"
    );
}
#[test]
fn occupied_path_and_unjournaled_branch_are_never_overwritten() {
    let fixture = Fixture::new();
    let command = fixture.command();
    let path = expected_paths(&command, &fixture.root).unwrap()[0].clone();
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("keep"), "user data").unwrap();
    assert!(fixture.prepare(&command).is_err());
    assert_eq!(fs::read_to_string(path.join("keep")).unwrap(), "user data");
    let other = fixture.command();
    git(
        &fixture.repository,
        &["branch", &other.workspace_spec.as_ref().unwrap().branch],
    )
    .unwrap();
    assert!(fixture.prepare(&other).is_err());
    assert!(!expected_paths(&other, &fixture.root).unwrap()[0]
        .clone()
        .exists());
}
#[test]
fn restart_reconciles_completed_git_operation_and_preserves_local_changes() {
    let mut fixture = Fixture::new();
    let command = fixture.command();
    let workspace = fixture.prepare(&command).unwrap();
    let mut plan = fixture.plan(&command);
    plan.ready = false;
    save(&fixture.journal, command.stream_id, &plan).unwrap();
    let path = Path::new(&workspace.path);
    fs::write(path.join("file.txt"), "staged").unwrap();
    git(path, &["add", "file.txt"]).unwrap();
    fs::write(path.join("file.txt"), "edited").unwrap();
    fs::write(path.join("new.txt"), "untracked").unwrap();
    drop(fixture.journal);
    fixture.journal = Journal::open(
        &fixture.journal_path,
        "http://localhost:7432",
        fixture.runner,
    )
    .unwrap();
    assert_eq!(fixture.prepare(&command).unwrap(), workspace);
    assert!(fixture.plan(&command).ready);
    assert_eq!(git(path, &["show", ":file.txt"]).unwrap(), "staged");
    assert_eq!(fs::read(path.join("file.txt")).unwrap(), b"edited");
    assert_eq!(fs::read(path.join("new.txt")).unwrap(), b"untracked");
    fs::remove_file(path.join("file.txt")).unwrap();
    save(&fixture.journal, command.stream_id, &plan).unwrap();
    assert_eq!(fixture.prepare(&command).unwrap(), workspace);
    assert!(!path.join("file.txt").exists());
}

#[test]
fn restart_completes_partial_checkout_without_overwriting_existing_files() {
    let fixture = Fixture::new();
    let command = fixture.command();
    fs::write(fixture.repository.join("second file"), "second").unwrap();
    git(&fixture.repository, &["add", "second file"]).unwrap();
    git(&fixture.repository, &["commit", "-m", "second"]).unwrap();
    let workspace = fixture.prepare(&command).unwrap();
    let mut plan = fixture.plan(&command);
    plan.ready = false;
    save(&fixture.journal, command.stream_id, &plan).unwrap();
    let path = &plan.path;
    let index = git(
        path,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )
    .unwrap();
    fs::remove_file(index).unwrap();
    fs::remove_file(path.join("second file")).unwrap();
    fs::write(path.join("file.txt"), "existing").unwrap();
    assert_eq!(fixture.prepare(&command).unwrap(), workspace);
    assert_eq!(fs::read(path.join("second file")).unwrap(), b"second");
    assert_eq!(fs::read(path.join("file.txt")).unwrap(), b"existing");
    assert_eq!(
        git(path, &["write-tree"]).unwrap(),
        git(path, &["rev-parse", "HEAD^{tree}"]).unwrap()
    );
    assert!(fixture.plan(&command).ready);
}

#[test]
fn restart_preserves_descendant_commits_and_rejects_diverged_branch() {
    let fixture = Fixture::new();
    let command = fixture.command();
    git(
        &fixture.repository,
        &["commit", "--allow-empty", "-m", "base"],
    )
    .unwrap();
    let workspace = fixture.prepare(&command).unwrap();
    let mut plan = fixture.plan(&command);
    plan.ready = false;
    save(&fixture.journal, command.stream_id, &plan).unwrap();
    git(&plan.path, &["commit", "--allow-empty", "-m", "local"]).unwrap();
    let head = git(&plan.path, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(fixture.prepare(&command).unwrap(), workspace);
    assert_eq!(git(&plan.path, &["rev-parse", "HEAD"]).unwrap(), head);
    save(&fixture.journal, command.stream_id, &plan).unwrap();
    git(&plan.path, &["update-ref", "HEAD", "HEAD~2"]).unwrap();
    assert!(fixture.prepare(&command).is_err());
    assert!(!fixture.plan(&command).ready);
}
#[test]
fn branch_only_interruption_uses_pinned_commit_and_missing_ready_worktree_is_not_recreated() {
    let fixture = Fixture::new();
    let command = fixture.command();
    let workspace = fixture.prepare(&command).unwrap();
    let mut plan = fixture.plan(&command);
    git(
        &fixture.repository,
        &[
            "worktree",
            "remove",
            &git_path(Path::new(&workspace.path)).unwrap(),
        ],
    )
    .unwrap();
    assert!(fixture.prepare(&command).is_err());
    plan.ready = false;
    save(&fixture.journal, command.stream_id, &plan).unwrap();
    fs::write(fixture.repository.join("file.txt"), "new main commit").unwrap();
    git(&fixture.repository, &["commit", "-am", "advance main"]).unwrap();
    assert_eq!(fixture.prepare(&command).unwrap(), workspace);
    assert_eq!(
        fs::read_to_string(Path::new(&workspace.path).join("file.txt")).unwrap(),
        "initial\n"
    );
}
