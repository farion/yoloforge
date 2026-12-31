use super::*;
#[path = "worktree_cleanup_retry_tests.rs"]
mod retries;

#[test]
fn housekeeping_has_no_idle_timer_and_only_retries_concrete_failures() {
    use CleanupStep as Step;
    assert_eq!(retry_delay(&Ok(Step::Empty)), None);
    assert_eq!(retry_delay(&Ok(Step::Completed)), None);
    assert_eq!(retry_delay(&Ok(Step::Busy(StreamId::new()))), None);
    assert_eq!(
        retry_delay(&Ok(Step::Deferred("failed-worktree".into()))),
        Some(Duration::from_secs(30))
    );
    assert_eq!(
        retry_delay(&Err(anyhow::anyhow!("Filesystem access denied"))),
        Some(Duration::from_secs(30))
    );
}
use clap::Parser;

fn cleanup_decisions(input: &serde_json::Value, allowed: bool) -> serde_json::Value {
    if let Some(candidates) = input.as_array() {
        serde_json::json!(vec![allowed; candidates.len()])
    } else {
        serde_json::json!(allowed)
    }
}

#[tokio::test]
async fn historical_denied_worktrees_are_checked_in_one_batch_not_one_request_each() {
    use axum::{routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let f = fixture();
    for _ in 0..12 {
        let stream = StreamId::new();
        let path = f.root.join(stream.to_string().replace('-', ""));
        git_bulk(
            &f.repository,
            &[
                "worktree",
                "add",
                "-b",
                &format!("factory/{stream}"),
                &git_path(&path).unwrap(),
                &f.head,
            ],
        )
        .unwrap();
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let router = Router::new().route(
        "/v1/runners/{runner}/worktree-cleanups/check",
        post(move |Json(input): Json<Vec<Candidate>>| {
            count.fetch_add(1, Ordering::SeqCst);
            assert_eq!(input.len(), 13);
            async move { Json(vec![false; input.len()]) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let runner = RunnerId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        f.root.to_str().unwrap(),
    ]);
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let result = step(
        &client,
        &f.journal,
        &args,
        RegistrationId::new(),
        &mut VecDeque::new(),
        &crate::health::Health::default(),
        &BTreeMap::new(),
    )
    .await
    .unwrap();
    assert!(matches!(result, CleanupStep::Empty));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(f.worktree.path.exists());
    server.abort();
}

#[tokio::test]
async fn claimed_worktrees_wait_for_their_claim_release_without_rechecking_the_factory() {
    use axum::{routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let f = fixture();
    let calls = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(tokio::sync::Notify::new());
    let router = Router::new().route(
        "/v1/runners/{runner}/worktree-cleanups/check",
        post({
            let (calls, entered) = (calls.clone(), entered.clone());
            move |Json(input): Json<serde_json::Value>| {
                calls.fetch_add(1, Ordering::SeqCst);
                entered.notify_one();
                async move { Json(cleanup_decisions(&input, false)) }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let runner = RunnerId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        f.root.to_str().unwrap(),
    ]);
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let (_wake, changes) = tokio::sync::watch::channel(None);
    let health = crate::health::Health::default();
    let lane = f.journal.maintenance_lane().unwrap();
    let claim = f
        .journal
        .claim(Some(f.worktree.candidate.stream), CommandId::new())
        .unwrap();
    let consumer = run(
        &client,
        &lane,
        &args,
        RegistrationId::new(),
        &health,
        changes,
    );
    tokio::pin!(consumer);
    tokio::select! {
        result=&mut consumer=>panic!("Cleanup consumer stopped: {result:?}"),
        result=tokio::time::timeout(Duration::from_secs(3),async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert_eq!(calls.load(Ordering::SeqCst),0);
            drop(f.journal.claim(Some(StreamId::new()),CommandId::new()).unwrap());
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert_eq!(calls.load(Ordering::SeqCst),0,"Unrelated claim releases do not recheck worktrees");
            drop(claim);
            entered.notified().await;
            assert_eq!(calls.load(Ordering::SeqCst),1,"Releasing the actual stream resumes cleanup immediately");
            assert!(f.worktree.path.exists());
        })=>result.unwrap(),
    }
    server.abort();
}

#[tokio::test]
async fn cleanup_waits_for_command_changes_and_ignores_unrelated_journal_writes() {
    use axum::{routing::post, Json, Router};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let f = fixture();
    let calls = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(tokio::sync::Notify::new());
    let router = Router::new().route(
        "/v1/runners/{runner}/worktree-cleanups/check",
        post({
            let (calls, entered) = (calls.clone(), entered.clone());
            move |Json(input): Json<serde_json::Value>| {
                calls.fetch_add(1, Ordering::SeqCst);
                entered.notify_one();
                async move { Json(cleanup_decisions(&input, false)) }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let runner = RunnerId::new();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--workspace-root",
        f.root.to_str().unwrap(),
    ]);
    let client = FactoryClient::new(&url, &"t".repeat(32)).unwrap();
    let (wake, changes) = tokio::sync::watch::channel(None);
    let health = crate::health::Health::default();
    let consumer = run(
        &client,
        &f.journal,
        &args,
        RegistrationId::new(),
        &health,
        changes,
    );
    tokio::pin!(consumer);
    tokio::select! {
        result=&mut consumer=>panic!("Cleanup consumer stopped: {result:?}"),
        result=tokio::time::timeout(Duration::from_secs(3),async {
            entered.notified().await;
            f.journal.changed().notify_waiters();
            tokio::time::sleep(Duration::from_millis(40)).await;
            assert_eq!(calls.load(Ordering::SeqCst),1);
            wake.send(Some(1)).unwrap();
            entered.notified().await;
            assert_eq!(calls.load(Ordering::SeqCst),2);
            assert!(f.worktree.path.exists());
        })=>result.unwrap(),
    }
    server.abort();
}

struct Fixture {
    _directory: tempfile::TempDir,
    root: PathBuf,
    repository: PathBuf,
    journal: Journal,
    worktree: Worktree,
    head: String,
}

fn fixture() -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let project = ProjectId::new();
    let repository = root.join(".project-sync").join(project.to_string());
    fs::create_dir_all(&repository).unwrap();
    git(&repository, &["init", "--bare"]).unwrap();
    let tree = git(&repository, &["mktree"]).unwrap();
    let head = git_env(
        &repository,
        &["commit-tree", &tree, "-m", "base"],
        &[
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
        ],
    )
    .unwrap();
    git(&repository, &["update-ref", "refs/heads/main", &head]).unwrap();
    let stream = StreamId::new();
    let key = stream.to_string();
    let path = root.join(key.replace('-', ""));
    git_bulk(
        &repository,
        &[
            "worktree",
            "add",
            "-b",
            &format!("factory/{key}"),
            &git_path(&path).unwrap(),
            &head,
        ],
    )
    .unwrap();
    let journal = Journal::open(
        &root.join("runner.sqlite3"),
        "http://factory.invalid",
        RunnerId::new(),
    )
    .unwrap();
    Fixture {
        worktree: Worktree {
            candidate: Candidate {
                project,
                stream,
                epoch: 1,
            },
            repository: repository.clone(),
            path,
            key,
        },
        _directory: directory,
        root,
        repository,
        journal,
        head,
    }
}

#[test]
fn identity_accepts_only_runner_intent_branches_and_exact_owned_paths() {
    let stream = StreamId::new();
    for epoch in [1, 2, 100] {
        let key = if epoch == 1 {
            stream.to_string()
        } else {
            format!("{stream}-epoch-{epoch}")
        };
        let (_, got, parsed) = identity(&format!("factory/{key}")).unwrap();
        assert_eq!(got, epoch);
        assert_eq!(parsed, key);
        let root = Path::new("/runner");
        assert!(managed_path(root, &root.join(&key), &key).unwrap());
        for path in [
            root.join(".project-main").join(stream.to_string()),
            root.join("personal"),
            root.join("nested").join(&key),
        ] {
            assert!(!managed_path(root, &path, &key).unwrap());
        }
    }
    for branch in [
        "main",
        "chat-existing-checkout",
        "factory/not-a-stream",
        &format!("factory/{stream}-epoch-0"),
        &format!("factory/{stream}-epoch-1"),
        &format!("factory/{stream}-epoch-02"),
    ] {
        assert!(identity(branch).is_none(), "{branch}");
    }
}

#[test]
fn orphan_discovery_and_restart_cleanup_leave_main_and_personal_worktrees_untouched() {
    let f = fixture();
    let main = f
        .root
        .join(".project-main")
        .join(f.worktree.candidate.project.to_string());
    fs::create_dir_all(main.parent().unwrap()).unwrap();
    git_bulk(
        &f.repository,
        &[
            "worktree",
            "add",
            "--detach",
            &git_path(&main).unwrap(),
            &f.head,
        ],
    )
    .unwrap();
    let personal = f.root.join("personal");
    git_bulk(
        &f.repository,
        &[
            "worktree",
            "add",
            "-b",
            "feature",
            &git_path(&personal).unwrap(),
            &f.head,
        ],
    )
    .unwrap();
    assert_eq!(
        discover(&f.journal, &f.root).unwrap().len(),
        1,
        "No local command/plan is needed for historical discovery"
    );
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(!f.worktree.path.exists());
    assert!(discover(&f.journal, &f.root).unwrap().is_empty());
    assert!(main.join(".git").is_file());
    assert!(personal.join(".git").is_file());
    assert_eq!(git(&f.repository, &["rev-parse", "main"]).unwrap(), f.head);
    assert!(
        git(
            &f.repository,
            &["for-each-ref", "refs/yoloforge/workspace-results"]
        )
        .unwrap()
        .is_empty(),
        "Clean worktrees need no extra snapshots"
    );
}

#[test]
fn dirty_terminal_results_keep_commits_staged_work_and_untracked_files_reachable() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::write(path.join("file"), "committed").unwrap();
    git(path, &["add", "file"]).unwrap();
    let tree = git(path, &["write-tree"]).unwrap();
    let committed = snapshot(path, &tree, &f.head).unwrap();
    git(path, &["reset", "--soft", &committed]).unwrap();
    fs::write(path.join("file"), "staged").unwrap();
    git(path, &["add", "file"]).unwrap();
    fs::write(path.join("file"), "working").unwrap();
    fs::write(path.join("untracked"), "draft").unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(!path.exists());
    assert_eq!(
        git(
            &f.repository,
            &["rev-parse", &format!("factory/{}", f.worktree.key)]
        )
        .unwrap(),
        committed
    );
    assert_eq!(
        git(&f.repository, &["rev-parse", "main"]).unwrap(),
        f.head,
        "Drafts are not published"
    );
    let results = git(
        &f.repository,
        &[
            "for-each-ref",
            "--format=%(objectname)",
            &format!("refs/yoloforge/workspace-results/{}", f.worktree.key),
        ],
    )
    .unwrap();
    assert_eq!(results.lines().count(), 2);
    let contents: Vec<_> = results
        .lines()
        .map(|oid| git(&f.repository, &["show", &format!("{oid}:file")]).unwrap())
        .collect();
    assert!(contents.contains(&"staged".to_string()));
    assert!(contents.contains(&"working".to_string()));
    assert!(results.lines().any(
        |oid| git(&f.repository, &["show", &format!("{oid}:untracked")])
            .ok()
            .as_deref()
            == Some("draft")
    ));
}

fn retained(f: &Fixture, name: &str) -> String {
    fs::read_dir(f.root.join(".retained"))
        .unwrap()
        .find_map(|dir| fs::read_to_string(dir.unwrap().path().join(name)).ok())
        .unwrap_or_else(|| panic!("Missing {name}"))
}

#[test]
fn ignored_user_files_and_foreign_input_folders_are_moved_outside_git() {
    let f = fixture();
    let path = &f.worktree.path;
    fs::write(path.join(".gitignore"), "secret\n").unwrap();
    fs::write(path.join("secret"), "private").unwrap();
    fs::create_dir(path.join(".factory-inputs")).unwrap();
    fs::write(path.join(".factory-inputs/foreign"), "preserve").unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert!(!path.exists());
    assert_eq!(retained(&f, "secret"), "private");
    assert_eq!(retained(&f, ".factory-inputs/foreign"), "preserve");
    let oid = git(
        &f.repository,
        &[
            "for-each-ref",
            "--format=%(objectname)",
            "refs/yoloforge/workspace-results",
        ],
    )
    .unwrap();
    assert_eq!(
        git(&f.repository, &["ls-tree", "-r", "--name-only", &oid]).unwrap(),
        ".gitignore"
    );
}

#[test]
fn interruption_after_result_pinning_is_idempotent() {
    let f = fixture();
    fs::write(f.worktree.path.join("draft"), "preserve").unwrap();
    let tree = working_tree(&f.worktree.path, &f.root).unwrap();
    let oid = snapshot(&f.worktree.path, &tree, &f.head).unwrap();
    let reference = format!("refs/yoloforge/workspace-results/{}/{oid}", f.worktree.key);
    git(&f.repository, &["update-ref", &reference, &oid]).unwrap();
    retire(&f.journal, &f.root, &f.worktree).unwrap();
    assert_eq!(
        git(
            &f.repository,
            &[
                "for-each-ref",
                "--format=%(objectname)",
                &format!("refs/yoloforge/workspace-results/{}", f.worktree.key)
            ]
        )
        .unwrap(),
        oid
    );
    assert_eq!(
        git(&f.repository, &["show", &format!("{reference}:draft")]).unwrap(),
        "preserve"
    );
}

include!("worktree_cleanup_retention.rs");
