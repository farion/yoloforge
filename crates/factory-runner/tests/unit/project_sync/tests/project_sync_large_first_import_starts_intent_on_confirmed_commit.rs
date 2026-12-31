#[tokio::test(flavor = "multi_thread")]
async fn project_sync_large_first_import_starts_intent_on_confirmed_commit() {
    use factory_protocol::*;
    use std::{
        io::Write,
        sync::{
            atomic::{AtomicU64, Ordering},
            Arc,
        },
        time::Duration,
    };

    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let source = root.join("source");
    fs::create_dir(&source).unwrap();
    git(&source, &["init", "-b", "main"]).unwrap();
    git(&source, &["config", "user.name", "Test"]).unwrap();
    git(&source, &["config", "user.email", "test@example.com"]).unwrap();
    // Reproducible, effectively incompressible content: test the packed size, not the checkout size.
    let mut blob = fs::File::create(source.join("payload.bin")).unwrap();
    let mut block = vec![0; 1024 * 1024];
    let mut seed = 0x1234_5678_9abc_def0_u64;
    for _ in 0..65 {
        for word in block.chunks_exact_mut(8) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            word.copy_from_slice(&seed.to_le_bytes());
        }
        blob.write_all(&block).unwrap();
    }
    drop(blob);
    git_bulk(&source, &["add", "payload.bin"]).unwrap();
    git(&source, &["commit", "-m", "Large basis"]).unwrap();
    let oid = tip(&source, "HEAD").unwrap();
    assert!(
        fs::metadata(source.join("payload.bin")).unwrap().len() > CHECKPOINT_BUNDLE_LIMIT as u64
    );

    let store = factoryd::store::Store::open_test(&root.join("server.db")).unwrap();
    let p = store
        .create_project(CreateProject {
            request_id: RequestId::new(),
            name: "Large bundle".into(),
            key: None,
            logo: None,
            repository: "factory:managed".into(),
            base_branch: "main".into(),
        })
        .unwrap();
    store
        .update_profile(
            p.id,
            UpdateProfile {
                request_id: RequestId::new(),
                expected_revision: p.revision,
                profile: ExecutionProfile {
                    provider_id: "openai".into(),
                    model_id: "test".into(),
                    ..Default::default()
                },
            },
        )
        .unwrap();

    let token = "test-project-sync-token-at-least-32-characters";
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let downloaded = Arc::new(AtomicU64::new(0));
    let observed = downloaded.clone();
    let router = factoryd::router(token, store.clone()).layer(axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            let observed = observed.clone();
            async move {
                let is_fetch = request.method() == axum::http::Method::POST
                    && request.uri().path().ends_with("/git-upload-pack");
                let response = next.run(request).await;
                if is_fetch && response.status().is_success() {
                    use futures_util::StreamExt;
                    let (parts, body) = response.into_parts();
                    let stream = body.into_data_stream().map(move |chunk| {
                        if let Ok(chunk) = &chunk {
                            observed.fetch_add(chunk.len() as u64, Ordering::Relaxed);
                        }
                        chunk
                    });
                    return axum::response::Response::from_parts(
                        parts,
                        axum::body::Body::from_stream(stream),
                    );
                }
                response
            }
        },
    ));
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let client = FactoryClient::new(&url, token).unwrap();
    let registration = |name: &str| RegisterRunner {
        id: RunnerId::new(),
        instance_id: InstanceId::new(),
        name: name.into(),
        location: RunnerLocation::Local,
        version: env!("CARGO_PKG_VERSION").into(),
        capabilities: crate::registration_capabilities(false)
            .into_iter()
            .chain([REVIEWED_PUBLICATION_CAPABILITY.to_owned()])
            .collect(),
        opencode: OpenCodeStatus::Ready {
            version: "test".into(),
        },
    };
    let upstream = registration("Source runner");
    let upstream_reg = client.register(&upstream).await.unwrap().registration_id;
    client
        .sync_projects(upstream.id, upstream_reg)
        .await
        .unwrap();
    client
        .push_git_objects(
            p.id,
            Some((upstream.id, upstream_reg)),
            &source,
            std::slice::from_ref(&oid),
        )
        .await
        .unwrap();
    client
        .sync_offer(
            upstream.id,
            p.id,
            &wire::Input {
                registration: upstream_reg,
                source: "cache".into(),
                oid: oid.clone(),
                error: None,
            },
        )
        .await
        .unwrap();
    let confirmed = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let spec = client
                .sync_projects(upstream.id, upstream_reg)
                .await
                .unwrap()
                .remove(0);
            if spec.state.head.is_some() {
                break spec.state.head;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(confirmed.as_deref(), Some(oid.as_str()));

    let new = registration("Fresh runner");
    let reg = client.register(&new).await.unwrap().registration_id;
    let workspace_root = root.join("fresh-workspaces");
    assert!(!repo(&workspace_root, p.id).unwrap().exists());
    store
        .set_scheduler(
            p.id,
            SetScheduler {
                request_id: RequestId::new(),
                expected_revision: Revision(0),
                enabled: true,
                runner_ids: vec![upstream.id],
                max_parallel: 1,
            },
        )
        .unwrap();
    let ticket = store
        .create_ticket(CreateTicket {
            request_id: RequestId::new(),
            project_id: p.id,
            title: "New intent".into(),
            description: "Implement a change".into(),
            acceptance_criteria: "Use the confirmed basis".into(),
            priority: 1,
        })
        .unwrap();
    assert_eq!(ticket.status, TicketState::Backlog);
    store.scheduler_tick().unwrap();
    assert!(store.snapshot().unwrap().commands.is_empty());

    let spec = client.sync_projects(new.id, reg).await.unwrap().remove(0);
    let journal = crate::journal::Journal::open(&root.join("runner.db"), &url, new.id).unwrap();
    project(
        &client,
        new.id,
        &workspace_root,
        reg,
        spec,
        &root.join("runner.db"),
    )
    .await
    .unwrap();
    assert!(downloaded.load(Ordering::Relaxed) > CHECKPOINT_BUNDLE_LIMIT as u64);
    assert_eq!(
        tip(&repo(&workspace_root, p.id).unwrap(), APPLIED).as_deref(),
        Some(oid.as_str())
    );
    store.scheduler_tick().unwrap();
    let next = |command: &RunnerCommand| AckCommand {
        request_id: RequestId::new(),
        ownership_epoch: command.ownership_epoch,
    };
    let prepare = client
        .pending(new.id, reg)
        .await
        .unwrap()
        .into_iter()
        .next()
        .expect("Fresh runner should receive workspace preparation after syncing");
    assert_eq!(prepare.kind, CommandKind::PrepareWorkspace);
    let accepted = client
        .acknowledge(new.id, reg, prepare.id, &next(&prepare))
        .await
        .unwrap();
    let result = crate::workspace::prepare(&journal, &accepted, None, &workspace_root);
    let CommandOutput::Workspace { workspace } = &result else {
        panic!("Workspace preparation failed: {result:?}");
    };
    assert_eq!(workspace.base_commit, oid);
    assert_eq!(
        tip(Path::new(&workspace.path), "HEAD").as_deref(),
        Some(oid.as_str())
    );
    client
        .command_result(
            new.id,
            reg,
            prepare.id,
            &CommandResult {
                request_id: RequestId::new(),
                ownership_epoch: prepare.ownership_epoch,
                result,
            },
        )
        .await
        .unwrap();
    store.scheduler_tick().unwrap();
    let run = client
        .pending(new.id, reg)
        .await
        .unwrap()
        .into_iter()
        .next()
        .expect(
            "Fresh runner should receive the first agent command after preparing the workspace",
        );
    assert_eq!(run.kind, CommandKind::RunAgent);
    assert_eq!(run.stream_id, prepare.stream_id);
    assert_eq!(
        run.workspace_spec
            .as_ref()
            .and_then(|spec| spec.setup.as_ref())
            .and_then(|setup| sync_commit(&setup.repository_source)),
        Some(oid.as_str())
    );
    let run = client
        .acknowledge(new.id, reg, run.id, &next(&run))
        .await
        .unwrap();
    assert_eq!(run.state, CommandState::Accepted);
    client
        .observe_agent(
            new.id,
            reg,
            run.id,
            &ObserveAgent {
                ownership_epoch: run.ownership_epoch,
                progress: AgentProgress {
                    session_id: run.session_id(),
                    message_id: agent_message_id(run.id),
                    phase: AgentPhase::Starting,
                    summary: AGENT_START_GRANT.into(),
                },
            },
        )
        .await
        .unwrap();
    server.abort();
}

#[test]
fn chosen_revision_updates_clean_checkout_only_and_retains_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap();
    let path = root.join("local");
    fs::create_dir(&path).unwrap();
    git(&path, &["init", "-b", "main"]).unwrap();
    git(&path, &["config", "user.name", "Test"]).unwrap();
    git(&path, &["config", "user.email", "test@example.com"]).unwrap();
    git(&path, &["commit", "--allow-empty", "-m", "base"]).unwrap();
    let base = tip(&path, "HEAD").unwrap();
    fs::write(path.join("file"), "local").unwrap();
    git(&path, &["add", "file"]).unwrap();
    git(&path, &["commit", "-m", "local"]).unwrap();
    let local = tip(&path, "HEAD").unwrap();
    let cache = root.join("cache");
    init(&cache, &base).unwrap();
    fetch(&cache, &path, &format!("{base}:refs/heads/main")).unwrap();
    let tree = git(&cache, &["rev-parse", "refs/heads/main^{tree}"]).unwrap();
    let selected = git_env(
        &cache,
        &["commit-tree", &tree, "-p", &base, "-m", "other"],
        &[
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.com"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.com"),
        ],
    )
    .unwrap();
    git(&cache, &["update-ref", "refs/heads/main", &selected]).unwrap();
    assert!(align(&path, &cache, "main", &selected, None).is_err());
    assert_eq!(tip(&path, "HEAD").as_deref(), Some(local.as_str()));
    fs::write(path.join("file"), "dirty").unwrap();
    assert!(align(&path, &cache, "main", &selected, Some(&local)).is_err());
    assert_eq!(fs::read_to_string(path.join("file")).unwrap(), "dirty");
    fs::write(path.join("file"), "local").unwrap();
    align(&path, &cache, "main", &selected, Some(&local)).unwrap();
    assert_eq!(tip(&path, "HEAD").as_deref(), Some(selected.as_str()));
    assert_eq!(
        tip(&path, &format!("refs/yoloforge/sync-backups/{local}")).as_deref(),
        Some(local.as_str())
    );
    assert!(!path.join("file").exists());
}
