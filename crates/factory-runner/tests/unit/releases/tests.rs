//! Release execution and checkout isolation regressions.
use super::*;
use std::sync::Mutex;

#[tokio::test]
async fn release_reporting_retries_transient_errors_with_one_receipt_and_payload() {
    use factory_protocol::client::ClientError;
    for directive in [Directive::Continue, Directive::Cancel, Directive::Stop] {
        let updates = Mutex::new(Vec::<Update>::new());
        let report = |update: Update| {
            let mut updates = updates.lock().unwrap();
            updates.push(update);
            std::future::ready(match updates.len() {
                1 => Err(ClientError::Transport("connection reset".into())),
                2 => Err(ClientError::Http {
                    status: reqwest::StatusCode::SERVICE_UNAVAILABLE,
                    code: None,
                    current_revision: None,
                    detail: None,
                }),
                _ => Ok(directive),
            })
        };
        let input = Update {
            log: "retained output\n".into(),
            finish: Some(Status::Failed),
            ..Default::default()
        };
        assert_eq!(
            report_reliably(&report, input, Duration::ZERO)
                .await
                .unwrap(),
            directive
        );
        let updates = updates.into_inner().unwrap();
        assert_eq!(updates.len(), 3);
        assert!(updates[0].report_id.is_some());
        for update in &updates {
            assert_eq!(update.report_id, updates[0].report_id);
            assert_eq!(update.log, "retained output\n");
            assert_eq!(update.finish, Some(Status::Failed));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn release_reporting_bounds_outages_and_does_not_retry_permanent_errors() {
    use factory_protocol::client::ClientError;
    for transient in [false, true] {
        let calls = Mutex::new(0);
        let report = |_: Update| {
            *calls.lock().unwrap() += 1;
            std::future::ready(Err(if transient {
                ClientError::Transport("connection reset".into())
            } else {
                ClientError::Http {
                    status: reqwest::StatusCode::FORBIDDEN,
                    code: None,
                    current_revision: None,
                    detail: None,
                }
            }))
        };
        let start = tokio::time::Instant::now();
        assert!(
            report_reliably(&report, Update::default(), Duration::from_millis(250))
                .await
                .is_err()
        );
        assert_eq!(
            start.elapsed(),
            Duration::from_secs(if transient { 30 } else { 0 })
        );
        let calls = *calls.lock().unwrap();
        if transient {
            assert!(calls >= 120);
        } else {
            assert_eq!(calls, 1);
        }
    }
}

#[tokio::test]
async fn release_reporting_does_not_retry_invalid_response_payloads() {
    use factory_protocol::client::ClientError;
    let calls = Mutex::new(0);
    let report = |_: Update| {
        *calls.lock().unwrap() += 1;
        std::future::ready(Err(ClientError::InvalidResponse))
    };
    assert!(matches!(
        report_reliably(&report, Update::default(), Duration::ZERO).await,
        Err(ClientError::InvalidResponse)
    ));
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[tokio::test]
async fn releases_discover_and_execute_the_confirmed_snapshot_without_personal_files() {
    let dir = tempfile::tempdir().unwrap();
    let personal = dir.path().join("personal");
    std::fs::create_dir(&personal).unwrap();
    git(&personal, &["init", "-b", "main"]).unwrap();
    std::fs::create_dir(personal.join(".factory")).unwrap();
    std::fs::write(
        personal.join(SCRIPT),
        "test \"$(git symbolic-ref HEAD)\" = refs/heads/main\n\
         test ! -e personal-only\n\
         test -z \"$(git remote)\"\n\
         printf 'project snapshot\\n'\n",
    )
    .unwrap();
    git(&personal, &["add", "."]).unwrap();
    git(
        &personal,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "Fixture",
        ],
    )
    .unwrap();
    let commit = git(&personal, &["rev-parse", "HEAD"]).unwrap();
    let project = ProjectId::new();
    let workspace = dir.path().join("workspaces");
    let source = crate::project_sync::repo(&workspace, project).unwrap();
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    git(
        dir.path(),
        &[
            "clone",
            "--bare",
            "--",
            personal.to_str().unwrap(),
            source.to_str().unwrap(),
        ],
    )
    .unwrap();
    let checkout = Checkout {
        project,
        branch: "main".into(),
        path: PROJECT_CHECKOUT.into(),
    };
    assert!(
        checked_source(&checkout, &workspace).is_err(),
        "wait for synchronization acknowledgement"
    );
    git(
        &source,
        &["update-ref", "refs/factory/synced-base", &commit],
    )
    .unwrap();
    let (path, observed) = checked_source(&checkout, &workspace).unwrap();
    assert_eq!(observed, commit);
    git(&source, &["update-ref", "-d", "refs/factory/synced-base"]).unwrap();
    assert!(
        checked_source(&checkout, &workspace).is_err(),
        "A prior discovery cannot authorize a missing sync ref"
    );
    git(
        &source,
        &["update-ref", "refs/factory/synced-base", &commit],
    )
    .unwrap();
    let Configuration::Ready(definition) = definition(&path, &commit).unwrap() else {
        panic!("ready");
    };
    std::fs::write(personal.join(SCRIPT), "exit 99\n").unwrap();
    std::fs::write(personal.join("personal-only"), "leave untouched").unwrap();
    let job = Job {
        run: Release {
            id: RequestId::new(),
            project,
            runner: RunnerId::new(),
            status: Status::Running,
            cancel_requested: false,
            started_unix_ms: 0,
            finished_unix_ms: None,
            script: definition.script.clone(),
            checkout_commit: Some(commit.clone()),
            checkout_dirty: None,
            tag: None,
            attributes: Values::new(),
        },
        checkout,
        definition,
        script_inputs: Default::default(),
    };
    let mut stale = job.clone();
    stale.run.checkout_commit = Some("a".repeat(40));
    assert!(snapshot_job(&stale, &workspace).is_err());
    stale = job.clone();
    stale.definition.script = "b".repeat(40);
    assert!(snapshot_job(&stale, &workspace).is_err());
    stale = job.clone();
    stale.definition.manifest_blob = Some("c".repeat(40));
    assert!(
        snapshot_job(&stale, &workspace).is_err(),
        "manifest blob is part of the execution pin"
    );
    stale = job.clone();
    stale.definition.manifest.runner_selection = !stale.definition.manifest.runner_selection;
    assert!(
        snapshot_job(&stale, &workspace).is_err(),
        "manifest content must match the pinned commit too"
    );
    let mut personal_source = job.clone();
    personal_source.checkout.path = personal.to_str().unwrap().into();
    assert!(snapshot_job(&personal_source, &workspace).is_err());
    // An integration after admission must not change or reject this release.
    // Neither the mutable branch nor the sync acknowledgement is its pin.
    git(&personal, &["add", SCRIPT]).unwrap();
    git(
        &personal,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "Concurrent intent merge",
        ],
    )
    .unwrap();
    let next = git(&personal, &["rev-parse", "HEAD"]).unwrap();
    git(
        &source,
        &[
            "fetch",
            "--",
            personal.to_str().unwrap(),
            "main:refs/heads/main",
        ],
    )
    .unwrap();
    git(
        &source,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "tag.gpgsign=false",
            "tag",
            "-a",
            "v1.2.3",
            &commit,
            "-m",
            "original release tag",
        ],
    )
    .unwrap();
    let tag_object = git(&source, &["rev-parse", "refs/tags/v1.2.3"]).unwrap();
    let mut bulk_operations = Vec::new();
    let resolved = snapshot_job_with_bulk_git(&job, &workspace, |path, args| {
        bulk_operations.push(args[0].to_owned());
        git_bulk(path, args)
    })
    .unwrap();
    assert_eq!(bulk_operations, ["clone", "fetch", "checkout"]);
    assert_eq!(
        git(Path::new(&resolved.checkout.path), &["rev-parse", "HEAD"]).unwrap(),
        commit
    );
    assert_eq!(
        git(
            Path::new(&resolved.checkout.path),
            &["rev-parse", "refs/tags/v1.2.3"]
        )
        .unwrap(),
        tag_object,
        "The release snapshot must preserve the Factory tag object despite newer main commits"
    );
    assert_eq!(
        git(&source, &["rev-parse", "refs/heads/main"]).unwrap(),
        next
    );
    // Writes to a release branch cannot compete with the project target.
    std::fs::write(
        Path::new(&resolved.checkout.path).join("release-artifact"),
        "isolated",
    )
    .unwrap();
    assert!(!source.join("release-artifact").exists());
    std::fs::remove_file(Path::new(&resolved.checkout.path).join("release-artifact")).unwrap();
    let updates = Mutex::new(Vec::new());
    execute_inner(&resolved, |update| {
        updates.lock().unwrap().push(update);
        std::future::ready(Ok(Directive::Continue))
    })
    .await
    .unwrap();
    let updates = updates.into_inner().unwrap();
    assert!(
        updates[0].checkout.is_none(),
        "Acknowledge before checkout inspection"
    );
    assert_eq!(
        updates.iter().find_map(|u| u.checkout.as_ref()),
        Some(&(commit, false))
    );
    assert_eq!(updates.last().unwrap().finish, Some(Status::Succeeded));
    assert!(updates.iter().any(|u| u.log.contains("project snapshot")));
    assert!(
        snapshot_job(&job, &workspace).is_err(),
        "never overwrite an earlier release execution"
    );
    assert!(
        Path::new(&resolved.checkout.path).is_dir(),
        "retain execution checkout"
    );
    // A failed bulk operation must stop preparation without deleting its
    // checkout or allowing a retry to overwrite the previous execution.
    let mut failed = job.clone();
    failed.run.id = RequestId::new();
    let failed_path = workspace
        .join(".project-releases")
        .join(failed.run.project.to_string())
        .join(failed.run.id.to_string());
    let mut bulk_operations = Vec::new();
    let error = snapshot_job_with_bulk_git(&failed, &workspace, |path, args| {
        bulk_operations.push(args[0].to_owned());
        if args[0] == "fetch" {
            anyhow::bail!("injected bulk fetch failure");
        }
        git_bulk(path, args)
    })
    .err()
    .expect("injected bulk fetch must fail");
    assert!(error.to_string().contains("injected bulk fetch failure"));
    assert_eq!(bulk_operations, ["clone", "fetch"]);
    assert!(failed_path.join(".git").is_dir());
    assert!(
        !failed_path.join(SCRIPT).exists(),
        "no checkout or release script after failure"
    );
    assert!(snapshot_job(&failed, &workspace).is_err());
    assert!(failed_path.join(".git").is_dir(), "retain failed execution");
    assert_eq!(
        std::fs::read_to_string(personal.join(SCRIPT)).unwrap(),
        "exit 99\n"
    );
    assert_eq!(
        std::fs::read_to_string(personal.join("personal-only")).unwrap(),
        "leave untouched"
    );
}

#[tokio::test]
async fn release_failure_classification_uses_the_receipt_not_console_output() {
    for (script, finish, failure) in [
        (
            "printf 'product\\n' > \"$FACTORY_RELEASE_FAILURE_FILE\"\nexit 7\n",
            Status::Failed,
            Some(FailureKind::Product),
        ),
        (
            "printf 'product test failed\\n'\nexit 7\n",
            Status::Failed,
            Some(FailureKind::Infrastructure),
        ),
        (
            "printf 'timeout\\n' > \"$FACTORY_RELEASE_FAILURE_FILE\"\nexit 7\n",
            Status::Failed,
            Some(FailureKind::Infrastructure),
        ),
        (
            "printf 'product\\n' > \"$FACTORY_RELEASE_FAILURE_FILE\"\nexit 0\n",
            Status::Succeeded,
            None,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path();
        git(path, &["init", "-b", "main"]).unwrap();
        std::fs::create_dir(path.join(".factory")).unwrap();
        let cache = tempfile::tempdir().unwrap();
        std::fs::write(
            path.join(SCRIPT),
            format!(
                "[[ ${{FACTORY_RELEASE_FAILURE_FILE%/*}} -ef $FACTORY_PROJECT_CACHE ]] || exit 81\n\
                 printf 'receipt in project cache\\n'\n{script}"
            ),
        )
        .unwrap();
        git(path, &["add", ".factory"]).unwrap();
        git(
            path,
            &[
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "commit",
                "-m",
                "Fixture",
            ],
        )
        .unwrap();
        let project = ProjectId::new();
        let checkout = Checkout {
            project,
            branch: "main".into(),
            path: path.to_str().unwrap().into(),
        };
        let (_, commit) = checked_checkout(&checkout).unwrap();
        let Configuration::Ready(definition) = definition(path, &commit).unwrap() else {
            panic!("release script");
        };
        let job = Job {
            run: Release {
                tag: None,
                id: RequestId::new(),
                project,
                runner: RunnerId::new(),
                status: Status::Running,
                cancel_requested: false,
                started_unix_ms: 0,
                finished_unix_ms: None,
                script: definition.script.clone(),
                checkout_commit: None,
                checkout_dirty: None,
                attributes: Values::new(),
            },
            checkout,
            definition,
            script_inputs: Default::default(),
        };
        let updates = Mutex::new(Vec::<Update>::new());
        execute_inner_in(
            &job,
            |update| {
                updates.lock().unwrap().push(update);
                std::future::ready(Ok(Directive::Continue))
            },
            Some(cache.path()),
        )
        .await
        .unwrap();
        let updates = updates.into_inner().unwrap();
        assert!(updates
            .iter()
            .any(|update| update.log.contains("receipt in project cache")));
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0);
        let result = updates.last().unwrap();
        assert_eq!(result.finish, Some(finish), "{script}");
        assert_eq!(result.failure, failure, "{script}");
    }
}

#[tokio::test]
async fn releases_run_committed_script_once_despite_transient_reporting_errors_in_dirty_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    git(path, &["init", "-b", "main"]).unwrap();
    std::fs::create_dir(path.join(".factory")).unwrap();
    std::fs::write(
        path.join(SCRIPT),
        "printf 'launched\\n' >> launches\nprintf '%s\\n' \"$FACTORY_RELEASE_NOTE\" \"$FACTORY_INPUT_CHANNEL\"\nprintf '%s\\n' stderr >&2\nsleep 1\n",
    )
    .unwrap();
    std::fs::write(
        path.join(MANIFEST),
        r#"{"attributes":[{"key":"NOTE","label":"Note","kind":"text","required":true}],"inputs":[{"key":"CHANNEL","kind":"value"}]}"#,
    )
    .unwrap();
    git(path, &["add", ".factory"]).unwrap();
    git(
        path,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "Fixture",
        ],
    )
    .unwrap();
    std::fs::write(path.join(SCRIPT), "exit 99\n").unwrap();
    let project = ProjectId::new();
    let checkout = Checkout {
        project,
        branch: "main".into(),
        path: path.to_str().unwrap().into(),
    };
    let (_, commit) = checked_checkout(&checkout).unwrap();
    assert!(checked_checkout(&Checkout {
        branch: "other".into(),
        ..checkout.clone()
    })
    .is_err());
    let Configuration::Ready(definition) = definition(path, &commit).unwrap() else {
        panic!("Expected a release script");
    };
    let literal = "$(touch not-executed)";
    let run = Release {
        tag: None,
        id: RequestId::new(),
        project,
        runner: RunnerId::new(),
        status: Status::Running,
        cancel_requested: false,
        started_unix_ms: 0,
        finished_unix_ms: None,
        script: definition.script.clone(),
        checkout_commit: None,
        checkout_dirty: None,
        attributes: Values::from([("NOTE".into(), serde_json::json!(literal))]),
    };
    let job = Job {
        run,
        checkout,
        definition,
        script_inputs: [("CHANNEL".into(), "$(touch also-not-executed)".into())].into(),
    };
    let updates = Mutex::new(Vec::<Update>::new());
    let attempts = Mutex::new(Vec::<Update>::new());
    let transport = |update: Update| {
        let mut attempts = attempts.lock().unwrap();
        attempts.push(update.clone());
        if attempts.len() % 2 == 1 {
            std::future::ready(Err(factory_protocol::client::ClientError::Transport(
                "connection reset".into(),
            )))
        } else {
            updates.lock().unwrap().push(update);
            std::future::ready(Ok(Directive::Continue))
        }
    };
    execute_inner(&job, |update| {
        report_reliably(&transport, update, Duration::ZERO)
    })
    .await
    .unwrap();
    let attempts = attempts.into_inner().unwrap();
    assert_eq!(attempts.len() % 2, 0);
    for pair in attempts.chunks_exact(2) {
        assert!(pair[0].report_id.is_some());
        assert_eq!(pair[0].report_id, pair[1].report_id);
        assert_eq!(pair[0].log, pair[1].log);
        assert_eq!(pair[0].checkout, pair[1].checkout);
        assert_eq!(pair[0].finish, pair[1].finish);
    }
    assert_eq!(
        std::fs::read_to_string(path.join("launches")).unwrap(),
        "launched\n"
    );
    let updates = updates.into_inner().unwrap();
    assert!(
        updates[0].checkout.is_none(),
        "Acknowledge before checkout inspection"
    );
    let inspected = updates.iter().position(|u| u.checkout.is_some()).unwrap();
    assert_eq!(updates[inspected].checkout, Some((commit, true)));
    assert!(
        updates[inspected + 1..]
            .iter()
            .any(|u| u.checkout.is_none() && u.finish.is_none()),
        "exercise a progress report while the release script is running"
    );
    assert_eq!(updates.last().unwrap().finish, Some(Status::Succeeded));
    let log: String = updates.iter().map(|u| u.log.as_str()).collect();
    assert!(log.contains(literal) && log.contains("stderr"));
    assert!(log.contains("$(touch also-not-executed)"));
    assert!(!path.join("not-executed").exists());
    assert!(!path.join("also-not-executed").exists());
    assert_eq!(
        std::fs::read_to_string(path.join(SCRIPT)).unwrap(),
        "exit 99\n"
    );
}
