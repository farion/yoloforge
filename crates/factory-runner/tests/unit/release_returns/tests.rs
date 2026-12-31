use super::*;

fn fixture() -> (tempfile::TempDir, PathBuf, ReturnJob) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let mut job = ReturnJob {
        release: RequestId::new(),
        project: ProjectId::new(),
        base: String::new(),
        status: Status::Succeeded,
    };
    let path = root
        .join(".project-releases")
        .join(job.project.to_string())
        .join(job.release.to_string());
    std::fs::create_dir_all(&path).unwrap();
    git(&path, &["init", "-b", "main"]).unwrap();
    std::fs::write(path.join("Cargo.toml"), "version = \"0.2.110\"\n").unwrap();
    job.base = commit(&path, "release input");
    (directory, root, job)
}

fn commit(path: &Path, message: &str) -> String {
    git(path, &["add", "--all"]).unwrap();
    git(
        path,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            message,
        ],
    )
    .unwrap();
    git(path, &["rev-parse", "HEAD"]).unwrap()
}

#[test]
fn unchanged_release_needs_no_bundle_and_does_not_create_commits() {
    let (_directory, root, job) = fixture();
    let result = capture(&root, &job).unwrap();
    assert_eq!(result.oid, job.base);
    assert!(
        result.repository.is_none(),
        "Unchanged releases need only an immutable receipt, no history upload"
    );
}

#[test]
fn release_versions_return_after_restart_without_touching_unfinished_work() {
    let (_directory, root, job) = fixture();
    let path = root
        .join(".project-releases")
        .join(job.project.to_string())
        .join(job.release.to_string());
    std::fs::write(path.join("Cargo.toml"), "version = \"0.2.111\"\n").unwrap();
    let released = commit(&path, "Release v0.2.111");
    git(&path, &["tag", "v0.2.111"]).unwrap();
    std::fs::write(path.join("Cargo.toml"), "unfinished staged edit\n").unwrap();
    git(&path, &["add", "Cargo.toml"]).unwrap();
    std::fs::write(path.join("Cargo.toml"), "unfinished working edit\n").unwrap();
    std::fs::write(path.join("artifact"), "keep untracked artifact\n").unwrap();
    let staged = git(&path, &["diff", "--cached"]).unwrap();
    for _ in 0..2 {
        let result = capture(&root, &job).unwrap();
        assert_eq!(result.oid, released);
        let repository = result.repository.unwrap();
        let destination = tempfile::tempdir().unwrap();
        let destination = destination.path().canonicalize().unwrap();
        crate::project_sync::init(&destination, &job.base).unwrap();
        crate::project_sync::fetch(&destination, &path, &job.base).unwrap();
        crate::project_sync::fetch(&destination, &repository, &released).unwrap();
        assert_eq!(
            git(&destination, &["show", &format!("{released}:Cargo.toml")]).unwrap(),
            "version = \"0.2.111\""
        );
        assert_eq!(git(&path, &["rev-parse", "HEAD"]).unwrap(), released);
        assert_eq!(git(&path, &["diff", "--cached"]).unwrap(), staged);
        assert_eq!(
            std::fs::read(path.join("Cargo.toml")).unwrap(),
            b"unfinished working edit\n"
        );
        assert_eq!(
            std::fs::read(path.join("artifact")).unwrap(),
            b"keep untracked artifact\n"
        );
    }
}

#[test]
fn missing_release_directory_is_a_concrete_error_and_never_reruns_or_recreates_it() {
    let root = tempfile::tempdir().unwrap();
    let job = ReturnJob {
        release: RequestId::new(),
        project: ProjectId::new(),
        base: "a".repeat(40),
        status: Status::Succeeded,
    };
    let error = capture(&root.path().canonicalize().unwrap(), &job)
        .err()
        .unwrap();
    assert!(error.to_string().contains("Release-Checkout fehlt"));
    assert!(
        retry_on_change(&error),
        "An unchanged missing checkout cannot be repaired by a timer"
    );
    assert!(!root.path().join(".project-releases").exists());
}

#[test]
fn tag_conflicts_wait_for_changed_inputs_while_transport_failures_keep_their_retry() {
    let a = std::collections::BTreeMap::from([("refs/tags/v1".into(), "a".repeat(40))]);
    let b = std::collections::BTreeMap::from([("refs/tags/v1".into(), "b".repeat(40))]);
    let error = factory_platform::git_tags::additions(&a, &b).unwrap_err();
    assert!(retry_on_change(&error));
    assert!(!retry_on_change(
        &factory_protocol::client::ClientError::Transport("connection reset".into()).into()
    ));
}

#[test]
fn pinned_release_result_survives_lost_receipts_and_later_checkout_commits() {
    let (_directory, root, job) = fixture();
    let path = root
        .join(".project-releases")
        .join(job.project.to_string())
        .join(job.release.to_string());
    std::fs::write(path.join("Cargo.toml"), "version = \"0.2.111\"\n").unwrap();
    let released = commit(&path, "Release v0.2.111");
    assert_eq!(pin_result(&path, &job).unwrap(), released);
    std::fs::write(path.join("Cargo.toml"), "version = \"0.2.112\"\n").unwrap();
    let later = commit(&path, "Later work, not the released result");
    for _ in 0..2 {
        assert_eq!(capture(&root, &job).unwrap().oid, released);
        assert_eq!(git(&path, &["rev-parse", "HEAD"]).unwrap(), later);
    }
}

#[test]
fn unrelated_release_history_cannot_be_submitted_or_pinned() {
    let (_directory, root, mut job) = fixture();
    job.base = "f".repeat(40);
    assert!(capture(&root, &job).is_err());
    let path = root
        .join(".project-releases")
        .join(job.project.to_string())
        .join(job.release.to_string());
    assert!(crate::project_sync::tip(
        &path,
        &format!("refs/factory/release-results/{}", job.release)
    )
    .is_none());
}

#[test]
fn factory_restart_recovers_a_completed_script_without_promoting_failed_partial_work() {
    for completed in [false, true] {
        let (_directory, root, mut job) = fixture();
        let path = root
            .join(".project-releases")
            .join(job.project.to_string())
            .join(job.release.to_string());
        std::fs::write(path.join("Cargo.toml"), "version = \"0.2.111\"\n").unwrap();
        let generated = commit(&path, "Generated version commit");
        if completed {
            pin_result(&path, &job).unwrap();
        }
        job.status = Status::Failed; // execution lease expired during Factory restart
        let returned = capture(&root, &job).unwrap();
        assert_eq!(
            returned.oid,
            if completed {
                generated.clone()
            } else {
                job.base.clone()
            }
        );
        assert_eq!(returned.repository.is_some(), completed);
        assert_eq!(git(&path, &["rev-parse", "HEAD"]).unwrap(), generated);
        assert_eq!(recorded_result(&path, &job).unwrap().is_some(), completed);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_return_response_retries_the_pinned_version_with_the_same_integration_receipt() {
    use axum::{
        body::{to_bytes, Body},
        extract::Query,
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::{get, put},
        Json, Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let (_directory, root, job) = fixture();
    let path = root
        .join(".project-releases")
        .join(job.project.to_string())
        .join(job.release.to_string());
    git(&path, &["tag", "inherited"]).unwrap();
    std::fs::write(path.join("Cargo.toml"), "version = \"0.2.111\"\n").unwrap();
    let released = commit(&path, "Release v0.2.111");
    let attempts = Arc::new(AtomicUsize::new(0));
    let registration = RegistrationId::new();
    let runner = RunnerId::new();
    let route = format!("/v1/runners/{runner}/releases/{}/return", job.release);
    let tag_route = format!("/v1/runners/{runner}/sync/{}/git-tags", job.project);
    let tag_head = job.base.clone();
    let router=Router::new().route(&route,put({
        let attempts=attempts.clone();
        let expected=released.clone();
        let source=format!("release/{}",job.release);
        move |Query(input):Query<ReturnCommit>,headers:HeaderMap,body:Body| {
            let attempts=attempts.clone();let expected=expected.clone();let source=source.clone();
            async move {
                assert_eq!(headers[factory_protocol::RUNNER_HEADER],registration.to_string());
                assert_eq!(input.oid,expected);
                assert!(to_bytes(body,1).await.unwrap().is_empty(),
                    "All receipts follow native Git pushes, never bundle uploads");
                // The receipt was accepted, but its first response was lost.
                if attempts.fetch_add(1,Ordering::SeqCst)==0 {return StatusCode::SERVICE_UNAVAILABLE.into_response();}
                Json(serde_json::json!({"release":source.strip_prefix("release/").unwrap(),"oid":expected,
                    "integration":{"sequence":42,"source":source,"command":null,"oid":expected,
                        "status":"queued","base":null,"resolution":null,"result":null}})).into_response()
            }
        }
    })).route(&tag_route,get(move || {
        let head=tag_head.clone();
        async move {Json(serde_json::json!({"head":head,"tags":{
            "refs/tags/inherited":"f".repeat(40),
            "refs/tags/partial":"e".repeat(40),
        }}))}
    }));
    let remote = root.join("factory.git");
    std::fs::create_dir(&remote).unwrap();
    git(&remote, &["init", "--bare"]).unwrap();
    let router = crate::native_git_fixture::routes(router, remote);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        "release-return-test-token-at-least-32",
    )
    .unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    assert!(return_one(&client, runner, registration, &root, &job)
        .await
        .is_err());
    std::fs::write(path.join("Cargo.toml"), "version = \"0.2.112\"\n").unwrap();
    let later = commit(&path, "Later work");
    git(&path, &["tag", "partial"]).unwrap();
    let tags_before = factory_platform::git_tags::list(&path, git).unwrap();
    return_one(&client, runner, registration, &root, &job)
        .await
        .unwrap();
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        3,
        "One lost response, one replay, one separate tag receipt"
    );
    assert_eq!(git(&path, &["rev-parse", "HEAD"]).unwrap(), later);
    assert_eq!(
        factory_platform::git_tags::list(&path, git).unwrap(),
        tags_before,
        "A release receipt must neither import conflicting project tags nor return unfinished tags"
    );
    server.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn unchanged_release_returns_only_metadata_without_uploading_history() {
    use axum::{
        body::{to_bytes, Body},
        extract::Query,
        routing::{get, put},
        Json, Router,
    };
    let (_directory, root, job) = fixture();
    let runner = RunnerId::new();
    let route = format!("/v1/runners/{runner}/releases/{}/return", job.release);
    let tag_route = format!("/v1/runners/{runner}/sync/{}/git-tags", job.project);
    let tag_head = job.base.clone();
    let expected = job.base.clone();
    let source = format!("release/{}", job.release);
    let router=Router::new().route(&route,put(move |Query(input):Query<ReturnCommit>,body:Body| {
        let expected=expected.clone();let source=source.clone();
        async move {
            assert_eq!(input.oid,expected);
            assert!(to_bytes(body,1).await.unwrap().is_empty());
            Json(serde_json::json!({"release":source.strip_prefix("release/").unwrap(),"oid":expected,"integration":null}))
        }
    })).route(&tag_route,get(move || {
        let head=tag_head.clone();
        async move {Json(serde_json::json!({"head":head,"tags":{}}))}
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = FactoryClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        "release-return-test-token-at-least-32",
    )
    .unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    return_one(&client, runner, RegistrationId::new(), &root, &job)
        .await
        .unwrap();
    server.abort();
}
