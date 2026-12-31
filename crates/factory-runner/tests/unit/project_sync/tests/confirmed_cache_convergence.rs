#[tokio::test(flavor = "multi_thread")]
async fn two_runners_converge_on_confirmed_cache_without_mutating_local_checkouts() {
    use factory_protocol::*;
    use std::time::Duration;
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let a_path = root.join("a");
    let base = checkout(&a_path);
    let b_path = root.join("b");
    git_bulk(
        &root,
        &[
            "clone",
            "--",
            &git_path(&a_path).unwrap(),
            &git_path(&b_path).unwrap(),
        ],
    )
    .unwrap();
    git(&b_path, &["config", "user.name", "Test"]).unwrap();
    git(&b_path, &["config", "user.email", "test@example.com"]).unwrap();
    let store = factoryd::store::Store::open_test(&root.join("server.db")).unwrap();
    let mut p = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "All runner mains".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    let token = "test-runner-main-sync-token-at-least-32-characters";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client =
        FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), token).unwrap();
    let app = factoryd::router(token, store.clone());
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let registration = |name: &str| RegisterRunner {
        id: RunnerId::new(),
        instance_id: InstanceId::new(),
        name: name.into(),
        location: RunnerLocation::Local,
        version: env!("CARGO_PKG_VERSION").into(),
        capabilities: crate::registration_capabilities(false)
            .into_iter()
            .chain([factory_protocol::project_checks::CAPABILITY.into()])
            .collect(),
        opencode: OpenCodeStatus::Ready {
            version: "test".into(),
        },
    };
    let a = registration("Runner A");
    let b = registration("Runner B");
    let a_reg = client.register(&a).await.unwrap().registration_id;
    let b_reg = client.register(&b).await.unwrap().registration_id;
    // Model real online runners even when fixture Git/pack I/O is slow.
    let heartbeats = {
        let client = client.clone();
        let registrations = [(a.id, a_reg), (b.id, b_reg)];
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(10));
            loop {
                interval.tick().await;
                for (id, registration_id) in registrations {
                    let _ = client
                        .heartbeat(
                            id,
                            &Heartbeat {
                                issues: None,
                                claude_catalog: None,
                                claude_usage: None,
                                resources: None,
                                registration_id,
                                opencode: OpenCodeStatus::Ready {
                                    version: "test".into(),
                                },
                            },
                        )
                        .await;
                }
            }
        })
    };
    for (runner_id, path) in [(a.id, &a_path), (b.id, &b_path)] {
        p = store
            .set_project_mirror(
                p.id,
                SetProjectMirror {
                    request_id: RequestId::new(),
                    expected_revision: p.revision,
                    runner_id,
                    path: git_path(path).unwrap().into_owned(),
                },
            )
            .unwrap();
    }
    let a_root = root.join("a-workspaces");
    let b_root = root.join("b-workspaces");
    fs::create_dir(&a_root).unwrap();
    fs::create_dir(&b_root).unwrap();
    for (runner, workspace) in [(a.id, &a_root), (b.id, &b_root)] {
        crate::journal::Journal::open(&workspace.join("runner.db"), client.base_url(), runner)
            .unwrap();
    }
    let spec = client.sync_projects(a.id, a_reg).await.unwrap().remove(0);
    project(
        &client,
        a.id,
        &a_root,
        a_reg,
        spec,
        &a_root.join("runner.db"),
    )
    .await
    .unwrap();
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    project(
        &client,
        b.id,
        &b_root,
        b_reg,
        spec,
        &b_root.join("runner.db"),
    )
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            match client.sync_projects(a.id, a_reg).await {
                Ok(projects) if projects[0].state.head.is_some() => break,
                Ok(_) | Err(factory_protocol::client::ClientError::Transport(_)) => {}
                Err(error) => panic!("Bootstrap sync failed: {error}"),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    for (runner, reg, workspace) in [(a.id, a_reg, &a_root), (b.id, b_reg, &b_root)] {
        let spec = client.sync_projects(runner, reg).await.unwrap().remove(0);
        project(
            &client,
            runner,
            workspace,
            reg,
            spec,
            &workspace.join("runner.db"),
        )
        .await
        .unwrap();
    }
    let status = async |id| {
        client
            .desktop_presence()
            .await
            .unwrap()
            .runners
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
            .project_sync
            .unwrap()
    };
    let current = wire::RunnerStatus {
        projects: 1,
        behind: 0,
        blocked: 0,
        syncing: false,
    };
    assert_eq!(status(a.id).await, current);
    assert_eq!(status(b.id).await, current);
    let presence = client.desktop_presence().await.unwrap();
    let evidence = &presence
        .runners
        .iter()
        .find(|r| r.id == b.id)
        .unwrap()
        .project_sync_status[&p.id];
    assert!(evidence.confirmed && !evidence.repair_pending);
    assert_eq!(evidence.applied.as_deref(), Some(base.as_str()));
    let published = commit_file(&a_path, "reviewer", "approved in green\n");
    assert!(
        confirm_commit(
            &client,
            a.id,
            &a_root,
            a_reg,
            p.id,
            &published,
            Some(&a_path),
            &a_root.join("runner.db")
        )
        .await
        .is_err(),
        "Cache offers cannot bypass explicit project integration after bootstrap"
    );
    client
        .push_git_objects(p.id, None, &a_path, std::slice::from_ref(&published))
        .await
        .unwrap();
    client
        .submit_git_integration(
            &format!("/v1/projects/{}/integrations", p.id),
            None,
            &wire::PersonalSubmission {
                oid: published.clone(),
                runner: Some(a.id),
                desktop: None,
            },
        )
        .await
        .unwrap();
    store.integration_tick().unwrap();
    let validation = client
        .next_project_check(a.id, a_reg)
        .await
        .unwrap()
        .expect("integration validation job");
    assert!(client
        .update_project_check(
            a.id,
            a_reg,
            validation.id,
            &factory_protocol::project_checks::Update {
                exit_code: Some(0),
                ..Default::default()
            }
        )
        .await
        .unwrap());
    store.integration_tick().unwrap();
    confirm_commit(
        &client,
        a.id,
        &a_root,
        a_reg,
        p.id,
        &published,
        None,
        &a_root.join("runner.db"),
    )
    .await
    .unwrap();
    let behind = wire::RunnerStatus {
        behind: 1,
        ..current
    };
    assert_eq!(status(a.id).await, current);
    assert_eq!(status(b.id).await, behind);
    let activity = wire::Activity {
        attempt: RequestId::new(),
        oid: published.clone(),
        active: true,
    };
    assert!(
        client
            .sync_activity(b.id, a_reg, p.id, &activity)
            .await
            .is_err(),
        "Stale registration must not report activity"
    );
    client
        .sync_activity(b.id, b_reg, p.id, &activity)
        .await
        .unwrap();
    assert_eq!(
        status(b.id).await,
        wire::RunnerStatus {
            syncing: true,
            ..behind
        }
    );
    client
        .sync_activity(
            b.id,
            b_reg,
            p.id,
            &wire::Activity {
                active: false,
                ..activity
            },
        )
        .await
        .unwrap();
    assert_eq!(status(b.id).await, behind);
    assert!(
        confirm_commit(
            &client,
            a.id,
            &a_root,
            a_reg,
            p.id,
            &"f".repeat(40),
            None,
            &a_root.join("runner.db")
        )
        .await
        .is_err(),
        "A private or absent commit cannot be called published just because the cache is ready"
    );
    fs::write(b_path.join("base"), "draft\n").unwrap();
    let notes = b_path.join("notes.txt");
    fs::write(&notes, "untracked draft\n").unwrap();
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    project(
        &client,
        b.id,
        &b_root,
        b_reg,
        spec,
        &b_root.join("runner.db"),
    )
    .await
    .unwrap();
    assert_eq!(
        status(b.id).await,
        current,
        "Dirty local sources do not block readiness of the authoritative private cache"
    );
    assert_eq!(tip(&b_path, "HEAD").unwrap(), base);
    assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
    let cache = repo(&b_root, p.id).unwrap();
    let pinned = format!("refs/factory/commits/{published}");
    assert_eq!(tip(&cache, &pinned).as_deref(), Some(published.as_str()));
    // A missing private-cache pin is retried without altering local files.
    git(&cache, &["update-ref", "-d", &pinned]).unwrap();
    let lock = cache.join(format!("{pinned}.lock"));
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, "").unwrap();
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    assert!(project(
        &client,
        b.id,
        &b_root,
        b_reg,
        spec,
        &b_root.join("runner.db")
    )
    .await
    .unwrap_err()
    .to_string()
    .contains("Git-Cache"));
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    assert_eq!(status(b.id).await.blocked, 1);
    assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
    fs::remove_file(lock).unwrap();
    project(
        &client,
        b.id,
        &b_root,
        b_reg,
        spec,
        &b_root.join("runner.db"),
    )
    .await
    .unwrap();
    assert_eq!(tip(&b_path, "HEAD").unwrap(), base);
    assert_eq!(tip(&cache, &pinned).as_deref(), Some(published.as_str()));
    let recovered = client
        .sync_projects(b.id, b_reg)
        .await
        .unwrap()
        .remove(0)
        .state;
    assert!(recovered.blocked.is_empty() && recovered.repairs.is_empty());
    assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
    for _ in 0..2 {
        let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
        project(
            &client,
            b.id,
            &b_root,
            b_reg,
            spec,
            &b_root.join("runner.db"),
        )
        .await
        .unwrap();
        assert_eq!(status(b.id).await, current);
    }
    assert_eq!(fs::read_to_string(&notes).unwrap(), "untracked draft\n");
    assert!(
        client
            .sync_ack(
                b.id,
                p.id,
                &wire::Input {
                    registration: b_reg,
                    source: String::new(),
                    oid: base.clone(),
                    error: None
                }
            )
            .await
            .is_err(),
        "Old cache receipts remain fenced"
    );
    assert_eq!(status(b.id).await, current);

    // Local commits are not silently offered, merged or reset by cache sync.
    let left = commit_file(&a_path, "left", "a\n");
    let right = commit_file(&b_path, "right", "b\n");
    for (runner, reg, workspace) in [
        (a.id, a_reg, &a_root),
        (b.id, b_reg, &b_root),
        (a.id, a_reg, &a_root),
    ] {
        let spec = client.sync_projects(runner, reg).await.unwrap().remove(0);
        project(
            &client,
            runner,
            workspace,
            reg,
            spec,
            &workspace.join("runner.db"),
        )
        .await
        .unwrap();
    }
    let state = client
        .sync_projects(a.id, a_reg)
        .await
        .unwrap()
        .remove(0)
        .state;
    assert_eq!(state.head.as_deref(), Some(published.as_str()));
    assert!(state.conflict.is_empty() && state.blocked.is_empty());
    assert_eq!(tip(&a_path, "HEAD").unwrap(), left);
    assert_eq!(tip(&b_path, "HEAD").unwrap(), right);
    assert_eq!(fs::read_to_string(b_path.join("base")).unwrap(), "draft\n");
    for workspace in [&a_root, &b_root] {
        assert_eq!(
            tip(&repo(workspace, p.id).unwrap(), APPLIED).as_deref(),
            Some(published.as_str())
        );
    }
    let legacy = root.join("private-publication");
    git_bulk(
        &root,
        &[
            "clone",
            "--",
            &git_path(&a_path).unwrap(),
            &git_path(&legacy).unwrap(),
        ],
    )
    .unwrap();
    git(&legacy, &["config", "user.name", "Test"]).unwrap();
    git(&legacy, &["config", "user.email", "test@example.com"]).unwrap();
    let private = commit_file(&legacy, "legacy-result", "not in any configured source\n");
    assert!(
        confirm_commit(
            &client,
            a.id,
            &a_root,
            a_reg,
            p.id,
            &private,
            Some(&legacy),
            &a_root.join("runner.db")
        )
        .await
        .is_err(),
        "Private publications require explicit integration too"
    );
    let spec = client.sync_projects(b.id, b_reg).await.unwrap().remove(0);
    project(
        &client,
        b.id,
        &b_root,
        b_reg,
        spec,
        &b_root.join("runner.db"),
    )
    .await
    .unwrap();
    assert_eq!(tip(&a_path, "HEAD").unwrap(), left);
    assert_eq!(tip(&b_path, "HEAD").unwrap(), right);
    heartbeats.abort();
    server.abort();
}
