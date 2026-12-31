//! Real smart-HTTP Git transport, no Factory process or database.
use super::*;
use factory_platform::checkout;

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    head: String,
    client: FactoryClient,
    owner: wire::QuietOwner,
    project: ProjectId,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fixture {
    async fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap().join("checkout");
        fs::create_dir(&root).unwrap();
        checkout::prepare(root.to_str().unwrap(), "main").unwrap();
        fs::write(root.join("file"), "base").unwrap();
        checkout::git(&root, &["add", "."]).unwrap();
        checkout::git(
            &root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-m",
                "base",
            ],
        )
        .unwrap();
        let head = checkout::current(root.to_str().unwrap()).unwrap().unwrap();
        let remote = temp.path().canonicalize().unwrap().join("remote.git");
        checkout::git(
            &root,
            &[
                "clone",
                "--bare",
                ".",
                &crate::workspace::git_path(&remote).unwrap(),
            ],
        )
        .unwrap();
        checkout::git(
            &remote,
            &["update-ref", &format!("refs/factory/commits/{head}"), &head],
        )
        .unwrap();
        let app = crate::native_git_fixture::routes(axum::Router::new(), remote);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Self {
            _temp: temp,
            root,
            head,
            client: FactoryClient::new(
                &url,
                "checkout-recovery-test-token-at-least-thirty-two-bytes",
            )
            .unwrap(),
            owner: wire::QuietOwner::Runner(RunnerId::new(), RegistrationId::new()),
            project: ProjectId::new(),
            server,
        }
    }

    fn remove_object(&self, oid: &str) {
        fs::remove_file(
            self.root
                .join(".git/objects")
                .join(&oid[..2])
                .join(&oid[2..]),
        )
        .unwrap();
    }

    async fn sync(&self) -> Result<wire::TargetReport> {
        let path = self.root.to_str().unwrap();
        let mut report = wire::TargetReport {
            name: "Runner".into(),
            path: path.into(),
            commit: None,
            phase: wire::TargetPhase::Waiting,
            auto_submit_at_ms: None,
        };
        self.client
            .synchronize_checkout(
                self.project,
                path,
                false,
                wire::CheckoutState {
                    head: Some(self.head.clone()),
                    branch: "main".into(),
                    conflicted: false,
                },
                self.owner,
                &mut report,
                &mut checkout::QuietPeriod::default(),
                false,
                |_| {},
            )
            .await?;
        Ok(report)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn checkout_recovery_refetches_missing_head_without_touching_staged_or_untracked_work() {
    let fixture = Fixture::new().await;
    fs::write(fixture.root.join("file"), "staged").unwrap();
    checkout::git(&fixture.root, &["add", "file"]).unwrap();
    fs::write(fixture.root.join("file"), "working").unwrap();
    fs::write(fixture.root.join("new"), "untracked").unwrap();
    let index = fs::read(fixture.root.join(".git/index")).unwrap();
    fixture.remove_object(&fixture.head);
    let report = fixture.sync().await.unwrap();
    assert_eq!(report.phase, wire::TargetPhase::LocalChanges);
    assert!(report.auto_submit_at_ms.is_some());
    assert_eq!(
        checkout::current(fixture.root.to_str().unwrap()).unwrap(),
        Some(fixture.head.clone())
    );
    assert_eq!(fs::read(fixture.root.join(".git/index")).unwrap(), index);
    assert_eq!(
        fs::read_to_string(fixture.root.join("file")).unwrap(),
        "working"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("new")).unwrap(),
        "untracked"
    );
    assert_eq!(
        checkout::git(&fixture.root, &["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "main"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn checkout_recovery_repairs_missing_tree_even_when_the_commit_is_present() {
    let fixture = Fixture::new().await;
    let tree = checkout::git(&fixture.root, &["rev-parse", "HEAD^{tree}"]).unwrap();
    fixture.remove_object(&tree);
    assert!(checkout::contains(
        fixture.root.to_str().unwrap(),
        &fixture.head
    ));
    assert_eq!(
        fixture.sync().await.unwrap().phase,
        wire::TargetPhase::Current
    );
    factory_platform::checkout_recovery::verify(fixture.root.to_str().unwrap(), &fixture.head)
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn checkout_recovery_routes_unavailable_local_commit_to_integrator_without_replacing_head() {
    let fixture = Fixture::new().await;
    checkout::git(
        &fixture.root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "commit",
            "--allow-empty",
            "-m",
            "local only",
        ],
    )
    .unwrap();
    let local = checkout::current(fixture.root.to_str().unwrap())
        .unwrap()
        .unwrap();
    fixture.remove_object(&local);
    let error = fixture.sync().await.unwrap_err();
    assert!(
        error
            .downcast_ref::<factory_platform::checkout_recovery::RepairRequired>()
            .is_some(),
        "{error:#}"
    );
    assert_eq!(
        checkout::current(fixture.root.to_str().unwrap()).unwrap(),
        Some(local)
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("file")).unwrap(),
        "base"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn checkout_recovery_replaces_a_broken_split_commit_graph() {
    let fixture = Fixture::new().await;
    let graphs = fixture.root.join(".git/objects/info/commit-graphs");
    fs::create_dir_all(&graphs).unwrap();
    fs::write(
        graphs.join("commit-graph-chain"),
        format!("{}\n", "f".repeat(40)),
    )
    .unwrap();
    assert_eq!(
        fixture.sync().await.unwrap().phase,
        wire::TargetPhase::Current
    );
    checkout::git(&fixture.root, &["commit-graph", "verify"]).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn checkout_repair_can_be_requested_even_when_git_metadata_prevents_locking() {
    let fixture = Fixture::new().await;
    fs::remove_file(fixture.root.join(".git/HEAD")).unwrap();
    let error = fixture.sync().await.unwrap_err();
    assert!(
        error
            .downcast_ref::<factory_platform::checkout_recovery::RepairRequired>()
            .is_some(),
        "{error:#}"
    );
    assert!(
        !fixture.root.join(".git/HEAD").exists(),
        "no reinitialization before the Integrator"
    );
    assert_eq!(
        fs::read_to_string(fixture.root.join("file")).unwrap(),
        "base"
    );
}
