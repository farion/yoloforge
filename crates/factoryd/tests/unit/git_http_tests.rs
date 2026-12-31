use super::*;
use axum::{routing::any, Router};
use factory_platform::checkout::git;
use factory_protocol::client::FactoryClient;

const TOKEN: &str = "native-git-fixture-token-0123456789abcdef";

fn commit(path: &FsPath, text: &str) -> String {
    std::fs::write(path.join("file"), text).unwrap();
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
            "fixture",
        ],
    )
    .unwrap();
    git(path, &["rev-parse", "HEAD"]).unwrap()
}

#[test]
fn stateless_git_http_allows_only_native_smart_services() {
    for service in ["git-upload-pack", "git-receive-pack"] {
        assert!(super::service(
            "info/refs",
            Some(&format!("service={service}")),
            &axum::http::Method::GET
        ));
        assert!(super::service(service, None, &axum::http::Method::POST));
    }
    for path in [
        "HEAD",
        "objects/secret",
        "../info/refs",
        "config",
        "hooks/pre-receive",
    ] {
        assert!(!super::service(path, None, &axum::http::Method::GET));
    }
    assert!(!super::service(
        "info/refs",
        Some("service=anything"),
        &axum::http::Method::GET
    ));
    assert!(!super::service(
        "git-upload-pack",
        None,
        &axum::http::Method::GET
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn stateless_native_git_http_negotiates_fetch_push_and_fences_main_without_bundle_files() {
    native_roundtrip("sha1").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stateless_native_git_http_preserves_sha256_object_format() {
    native_roundtrip("sha256").await;
}

async fn native_roundtrip(format: &str) {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let work = root.join("work");
    let server_repo = root.join("server.git");
    std::fs::create_dir(&work).unwrap();
    git(
        &work,
        &["init", "-b", "main", &format!("--object-format={format}")],
    )
    .unwrap();
    let mut random = 7u32;
    let history = (0..256 * 1024)
        .map(|_| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as u8
        })
        .collect::<Vec<_>>();
    std::fs::write(work.join("large-history"), history).unwrap();
    let base = commit(&work, "base");
    git(
        &root,
        &[
            "clone",
            "--bare",
            &factory_platform::git_path(&work).unwrap(),
            &factory_platform::git_path(&server_repo).unwrap(),
        ],
    )
    .unwrap();
    git(
        &server_repo,
        &["update-ref", &format!("refs/factory/commits/{base}"), &base],
    )
    .unwrap();
    git(&server_repo, &["pack-refs", "--all"]).unwrap();
    assert!(!server_repo
        .join(format!("refs/factory/commits/{base}"))
        .exists());
    let repo = server_repo.clone();
    let transferred = Arc::new(AtomicUsize::new(0));
    let bytes = transferred.clone();
    let router = Router::new().route(
        "/v1/projects/{project}/git/{*path}",
        any(
            move |Path((_project, path)): Path<(ProjectId, String)>,
                  OriginalUri(uri): OriginalUri,
                  method: axum::http::Method,
                  headers: HeaderMap,
                  body: Body| {
                let repo = repo.clone();
                let bytes = bytes.clone();
                async move {
                    if headers
                        .get("authorization")
                        .and_then(|value| value.to_str().ok())
                        != Some(&format!("Bearer {TOKEN}"))
                        || headers
                            .get(VERSION_HEADER)
                            .and_then(|value| value.to_str().ok())
                            != Some(factory_protocol::PROTOCOL_VERSION.to_string().as_str())
                    {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    let response = backend(repo, path, uri, method, headers, body)
                        .await
                        .unwrap();
                    let (parts, body) = response.into_parts();
                    let stream = body.into_data_stream().map(move |chunk| {
                        if let Ok(chunk) = &chunk {
                            bytes.fetch_add(chunk.len(), Ordering::SeqCst);
                        }
                        chunk
                    });
                    Response::from_parts(parts, Body::from_stream(stream))
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = FactoryClient::new(&origin, TOKEN).unwrap();
    let project = ProjectId::new();
    let destination = root.join("destination");
    std::fs::create_dir(&destination).unwrap();
    git(
        &destination,
        &["init", "-b", "main", &format!("--object-format={format}")],
    )
    .unwrap();
    client
        .fetch_git_commit(project, None, &destination, &base)
        .await
        .unwrap();
    assert_eq!(
        git(&destination, &["cat-file", "-t", &base]).unwrap(),
        "commit"
    );
    let cold = transferred.swap(0, Ordering::SeqCst);
    assert!(cold > 128 * 1024, "Cold fetch transfers existing history");
    client
        .fetch_git_commit(project, None, &destination, &base)
        .await
        .unwrap();
    assert!(
        transferred.swap(0, Ordering::SeqCst) < cold / 4,
        "Repeated fetch must not repack/resend history"
    );
    let delta = commit(&work, "one small change");
    git(
        &server_repo,
        &[
            "fetch",
            factory_platform::git_path(&work).unwrap().as_ref(),
            &delta,
        ],
    )
    .unwrap();
    git(
        &server_repo,
        &[
            "update-ref",
            &format!("refs/factory/commits/{delta}"),
            &delta,
        ],
    )
    .unwrap();
    client
        .fetch_git_commit(project, None, &destination, &delta)
        .await
        .unwrap();
    assert!(
        transferred.swap(0, Ordering::SeqCst) < cold / 4,
        "Incremental fetch must reuse the shared history"
    );
    assert_eq!(
        git(&destination, &["cat-file", "-t", &delta]).unwrap(),
        "commit"
    );
    let invalid = FactoryClient::new(&origin, &"x".repeat(32)).unwrap();
    assert!(invalid
        .fetch_git_commit(project, None, &destination, &base)
        .await
        .is_err());
    git(&destination, &["checkout", "-B", "main", &base]).unwrap();
    let next = commit(&destination, "new result");
    for _ in 0..2 {
        client
            .push_git_objects(project, None, &destination, std::slice::from_ref(&next))
            .await
            .unwrap();
        git(&server_repo, &["pack-refs", "--all"]).unwrap();
    }
    assert_eq!(
        git(&server_repo, &["rev-parse", "main"]).unwrap(),
        base,
        "Transport must not integrate"
    );
    assert_eq!(
        git(
            &server_repo,
            &["rev-parse", &format!("refs/factory/incoming/{next}")]
        )
        .unwrap(),
        next
    );
    // Test the actual native pre-receive hook, including a deliberately invalid
    // client bypassing our helper. These are fixture credentials, not user keys.
    let output = tokio::process::Command::new("git")
        .arg("-C")
        .arg(&destination)
        .args([
            "-c",
            &format!("http.extraHeader=Authorization: Bearer {TOKEN}"),
            "-c",
            &format!(
                "http.extraHeader={VERSION_HEADER}: {}",
                factory_protocol::PROTOCOL_VERSION
            ),
            "push",
            &client.git_remote_url(project, None),
            &format!("{next}:refs/heads/main"),
        ])
        .output()
        .await
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(git(&server_repo, &["rev-parse", "main"]).unwrap(), base);
    assert_eq!(
        git(&destination, &["remote"]).unwrap(),
        "",
        "No credential-bearing remote configuration"
    );
    assert_eq!(
        std::fs::read_to_string(destination.join("file")).unwrap(),
        "new result"
    );
    assert!(!root.join("base.bundle").exists());
    assert!(!server_repo.join("base.bundle").exists());
    server.abort();
}
