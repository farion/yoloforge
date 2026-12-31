use super::*;
use clap::Parser;

#[test]
fn clone_errors_distinguish_branch_ownership_and_windows_paths_without_echoing_urls() {
    for (stderr, expected) in [
        (
            "fatal: Remote branch main not found in upstream origin",
            "base branch",
        ),
        (
            "fatal: detected dubious ownership in repository at 'C:/work/project'",
            "ownership",
        ),
        (
            "fatal: cannot create directory: Filename too long",
            "too long",
        ),
        (
            "fatal: Authentication failed for 'https://secret@example.invalid/repo'",
            "authentication",
        ),
        (
            "fatal: repository 'https://secret@example.invalid/repo' does not exist",
            "could not find",
        ),
    ] {
        let cause = git_import_cause(stderr);
        assert!(cause.contains(expected), "{cause}");
        assert!(!cause.contains("secret"));
    }
}

#[test]
fn project_parent_failure_reports_runner_path_and_os_error() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("not-a-directory");
    fs::write(&blocked, "keep").unwrap();
    let parent = blocked.join("projects");
    let target = parent.join("example");
    let cause = fs::create_dir_all(&parent).unwrap_err().to_string();
    let error = initialize_local(target.to_str().unwrap(), "main", ProjectId::new())
        .unwrap_err()
        .to_string();
    assert!(error.contains("on the runner"));
    assert!(error.contains(&cause));
    assert!(error.contains(parent.to_str().unwrap()));
    assert_eq!(fs::read_to_string(blocked).unwrap(), "keep");
}

async fn exercise(import: bool, local: bool, existing_empty: bool) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let path = dir.path().join("journal");
    let runner = RunnerId::new();
    let project = ProjectId::new();
    let stream = StreamId::new();
    let source = if local {
        let source = dir.path().join("new-parent/new-project");
        if existing_empty {
            fs::create_dir_all(&source).unwrap();
        }
        source.to_string_lossy().into_owned()
    } else if import {
        let repo = dir.path().join("source");
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-b", "main"]).unwrap();
        git(
            &repo,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-m",
                "initial",
            ],
        )
        .unwrap();
        fs::write(repo.join("user-draft"), "keep").unwrap();
        repo.to_string_lossy().into_owned()
    } else {
        "factory:managed".into()
    };
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        root.to_str().unwrap(),
        "--journal",
        path.to_str().unwrap(),
    ]);
    let c:RunnerCommand=serde_json::from_value(serde_json::json!({"id":CommandId::new(),"stream_id":stream,"runner_id":runner,"ownership_epoch":1,"kind":"prepare_workspace","state":"accepted","created_unix_ms":1,"workspace_spec":{"project_id":project,"branch":format!("factory/{stream}"),"base_branch":"main","setup":{"runner_id":runner,"repository_source":source,"repository_path":"","service_registration":"","harness":null}}})).unwrap();
    let j = Journal::open(&path, &args.server, runner).unwrap();
    let mut r = j.receive(c.clone()).unwrap();
    ensure_repository(&j, &mut r, &args).await.unwrap();
    if local {
        assert!(Path::new(&source).join(".git").is_dir());
        assert_eq!(
            git(Path::new(&source), &["rev-list", "--count", "main"]).unwrap(),
            "1"
        );
        assert!(git(Path::new(&source), &["ls-tree", "-r", "main"])
            .unwrap()
            .is_empty());
    }
    let resolved = resolve(&j.db, c.workspace_spec.as_ref().unwrap(), &root).unwrap();
    let head = git(&resolved, &["rev-parse", "main"]).unwrap();
    let CommandOutput::Workspace { workspace } = crate::workspace::prepare(&j, &c, None, &root)
    else {
        panic!("managed workspace")
    };
    fs::write(Path::new(&workspace.path).join("draft"), "user").unwrap();
    drop(j);
    let j = Journal::open(&path, &args.server, runner).unwrap();
    let mut r = j.receive(c.clone()).unwrap();
    ensure_repository(&j, &mut r, &args).await.unwrap();
    assert_eq!(git(&resolved, &["rev-parse", "main"]).unwrap(), head);
    assert_eq!(
        fs::read_to_string(Path::new(&workspace.path).join("draft")).unwrap(),
        "user"
    );
    let mut other = c.clone();
    other.id = CommandId::new();
    other
        .workspace_spec
        .as_mut()
        .unwrap()
        .setup
        .as_mut()
        .unwrap()
        .repository_source = "different".into();
    let mut record = j.receive(other).unwrap();
    assert!(ensure_repository(&j, &mut record, &args).await.is_err());
    if import {
        assert_eq!(
            fs::read_to_string(Path::new(&source).join("user-draft")).unwrap(),
            "keep"
        );
        assert!(!Path::new(&workspace.path).join("user-draft").exists());
        let source = Path::new(&source);
        fs::write(source.join("new-file"), "new committed source").unwrap();
        git(source, &["add", "new-file"]).unwrap();
        git(
            source,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-m",
                "new source",
            ],
        )
        .unwrap();
        let next = git(source, &["rev-parse", "HEAD"]).unwrap();
        let mut fresh = c.clone();
        fresh.id = CommandId::new();
        fresh.stream_id = StreamId::new();
        fresh.workspace_spec.as_mut().unwrap().branch = format!("factory/{}", fresh.stream_id);
        let mut record = j.receive(fresh).unwrap();
        ensure_repository(&j, &mut record, &args).await.unwrap();
        assert_eq!(git(&resolved, &["rev-parse", "main"]).unwrap(), next);
        assert_eq!(
            git(Path::new(&workspace.path), &["rev-parse", "HEAD"]).unwrap(),
            head
        );
        assert_eq!(
            fs::read_to_string(source.join("user-draft")).unwrap(),
            "keep"
        );
    }
    let mut occupied = c;
    occupied.id = CommandId::new();
    occupied.workspace_spec.as_mut().unwrap().project_id = ProjectId::new();
    let target = directory(&root, occupied.workspace_spec.as_ref().unwrap())
        .unwrap()
        .join(occupied.id.to_string());
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("existing"), "keep").unwrap();
    let mut record = j.receive(occupied).unwrap();
    assert!(ensure_repository(&j, &mut record, &args).await.is_err());
    assert_eq!(fs::read_to_string(target.join("existing")).unwrap(), "keep");
}
#[tokio::test(flavor = "multi_thread")]
async fn empty_project_manages_its_own_repository_and_preserves_work_after_restart() {
    exercise(false, false, false).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn import_preserves_source_and_refuses_occupied_or_rebound_destinations() {
    exercise(true, false, false).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn requested_missing_folder_is_created_and_recovers_after_restart() {
    exercise(false, true, false).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn existing_empty_folder_gets_initial_commit_and_workspace() {
    exercise(false, true, true).await;
}
#[cfg(unix)]
#[test]
fn local_initialization_keeps_the_existing_empty_directory() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("existing");
    fs::create_dir(&path).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
    let original = fs::File::open(&path).unwrap().metadata().unwrap();
    let parent_permissions = fs::metadata(dir.path()).unwrap().permissions();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o500)).unwrap();

    let result = initialize_local(path.to_str().unwrap(), "main", ProjectId::new());
    fs::set_permissions(dir.path(), parent_permissions).unwrap();
    result.unwrap();

    let current = fs::metadata(&path).unwrap();
    assert_eq!(
        (current.dev(), current.ino()),
        (original.dev(), original.ino())
    );
    assert_eq!(current.mode(), original.mode());
    let entries: Vec<_> = fs::read_dir(&path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, [std::ffi::OsString::from(".git")]);
}
#[test]
fn local_initialization_reconciles_its_own_folder_and_never_adopts_occupied_paths() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project");
    let project = ProjectId::new();
    initialize_local(path.to_str().unwrap(), "main", project).unwrap();
    fs::write(path.join("draft"), "preserve").unwrap();
    initialize_local(path.to_str().unwrap(), "main", project).unwrap();
    assert!(initialize_local(path.to_str().unwrap(), "main", ProjectId::new()).is_err());
    assert_eq!(fs::read_to_string(path.join("draft")).unwrap(), "preserve");
    let occupied = dir.path().join("occupied");
    fs::create_dir(&occupied).unwrap();
    fs::write(occupied.join("file"), "user").unwrap();
    assert!(initialize_local(occupied.to_str().unwrap(), "main", project).is_err());
    assert!(!occupied.join(".git").exists());
}
