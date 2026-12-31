//! Thin CGI adapter for Git's own smart HTTP backend. No pack/export format is
//! implemented here. Authentication remains the Factory's existing middleware.
use super::*;
use anyhow::Context;
use axum::{body::Body, extract::OriginalUri};
use futures_util::StreamExt;
use std::{
    path::{Path as FsPath, PathBuf},
    process::Stdio,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio_util::io::ReaderStream;

const RECEIVE_HOOK: &str = r#"#!/bin/sh
while read -r old new ref
do
  case "$new" in ''|*[!0-9a-f]*) echo "Invalid Git object identity" >&2; exit 1;; esac
  case "${#new}" in 40|64) ;; *) exit 1;; esac
  if test "$ref" != "refs/factory/incoming/$new"; then
    echo "Push objects to Factory transport refs; main and tags require the integration workflow" >&2
    exit 1
  fi
  case "$old" in "$new"|0000000000000000000000000000000000000000|0000000000000000000000000000000000000000000000000000000000000000) ;;
    *) echo "Factory transport refs are immutable" >&2; exit 1;;
  esac
done
"#;

fn hook_directory(repository: &FsPath) -> anyhow::Result<PathBuf> {
    let hooks = repository.join("factory-transport-hooks");
    factory_platform::repair_private_dir(&hooks)?;
    let hook = hooks.join("pre-receive");
    match std::fs::read(&hook) {
        Ok(bytes) => anyhow::ensure!(
            bytes == RECEIVE_HOOK.as_bytes(),
            "Factory Git receive hook differs from the installed policy"
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            use std::io::Write;
            let mut file = tempfile::NamedTempFile::new_in(&hooks)?;
            file.write_all(RECEIVE_HOOK.as_bytes())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.as_file()
                    .set_permissions(std::fs::Permissions::from_mode(0o700))?;
            }
            match file.persist_noclobber(&hook) {
                Ok(_) => {}
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    anyhow::ensure!(
                        std::fs::read(&hook)? == RECEIVE_HOOK.as_bytes(),
                        "Factory Git receive hook changed"
                    )
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err(error) => return Err(error.into()),
    }
    Ok(hooks)
}

fn service(path: &str, query: Option<&str>, method: &axum::http::Method) -> bool {
    match (method.as_str(), path) {
        ("GET", "info/refs") => matches!(
            query,
            Some("service=git-upload-pack" | "service=git-receive-pack")
        ),
        ("POST", "git-upload-pack" | "git-receive-pack") => query.is_none(),
        _ => false,
    }
}

struct Running {
    child: tokio::process::Child,
    input: tokio::task::JoinHandle<std::io::Result<()>>,
    _permit: tokio::sync::OwnedSemaphorePermit,
    deadline: tokio::time::Instant,
    _group: factory_platform::process::Group,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.input.abort();
        let _ = self.child.start_kill();
        // Closing the pipes also closes Git's upload/receive-pack and pack-objects
        // children. Tokio reaps its child on cancellation; no detached producer.
    }
}

/// Caller must authenticate and authorize the repository before invoking the
/// CGI adapter. Public for database-free wire fixtures shared with the Runner.
#[doc(hidden)]
pub async fn backend(
    repository: PathBuf,
    path: String,
    uri: axum::http::Uri,
    method: axum::http::Method,
    headers: HeaderMap,
    body: Body,
) -> anyhow::Result<Response> {
    anyhow::ensure!(
        service(&path, uri.query(), &method),
        "Unsupported Git HTTP operation"
    );
    static TRANSFERS: std::sync::OnceLock<std::sync::Arc<tokio::sync::Semaphore>> =
        std::sync::OnceLock::new();
    let permit = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        TRANSFERS
            .get_or_init(|| std::sync::Arc::new(tokio::sync::Semaphore::new(2)))
            .clone()
            .acquire_owned(),
    )
    .await??;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(15 * 60);
    let hooks = hook_directory(&repository)?;
    let parent = repository
        .parent()
        .context("Git repository parent missing")?;
    let name = repository
        .file_name()
        .context("Git repository name missing")?
        .to_str()
        .context("Non-UTF8 Git repository")?;
    let mut command = factory_platform::background_command("git");
    for (key, _) in std::env::vars_os().filter(|(key, _)| key.to_string_lossy().starts_with("GIT_"))
    {
        command.env_remove(key);
    }
    command
        .args([
            "-c",
            "http.receivepack=true",
            "-c",
            "receive.fsckObjects=true",
            "-c",
            "receive.autogc=false",
            "-c",
            "gc.auto=0",
            "-c",
            "pack.threads=1",
            "-c",
            "pack.windowMemory=32m",
            "-c",
            "uploadpack.allowAnySHA1InWant=false",
        ])
        .arg("-c")
        .arg(format!(
            "core.hooksPath={}",
            factory_platform::git_path(&hooks)?
        ))
        .arg("http-backend")
        .env(
            "GIT_PROJECT_ROOT",
            factory_platform::git_path(parent)?.as_ref(),
        )
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("PATH_INFO", format!("/{name}/{path}"))
        .env("REQUEST_METHOD", method.as_str())
        .env("QUERY_STRING", uri.query().unwrap_or(""))
        .env("REMOTE_USER", "factory-authenticated")
        .env("REMOTE_ADDR", "127.0.0.1")
        .env(
            "CONTENT_TYPE",
            headers
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or(""),
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(encoding) = headers
        .get("content-encoding")
        .and_then(|v| v.to_str().ok())
    {
        command.env("HTTP_CONTENT_ENCODING", encoding);
    }
    if let Some(length) = headers.get("content-length").and_then(|v| v.to_str().ok()) {
        command.env("CONTENT_LENGTH", length);
    }
    if let Some(protocol) = headers.get("git-protocol").and_then(|v| v.to_str().ok()) {
        anyhow::ensure!(
            protocol == "version=2" || protocol == "version=1",
            "Unsupported Git protocol version"
        );
        command.env("GIT_PROTOCOL", protocol);
    }
    factory_platform::process::isolate(&mut command);
    let mut child = tokio::process::Command::from(command)
        .kill_on_drop(true)
        .spawn()?;
    let group = factory_platform::process::Group::new(child.id());
    let mut input = child.stdin.take().context("Git stdin missing")?;
    let mut stdout = BufReader::new(child.stdout.take().context("Git stdout missing")?);
    let input = tokio::spawn(async move {
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(std::io::Error::other)?;
            input.write_all(&chunk).await?;
        }
        input.shutdown().await
    });
    let running = Running {
        child,
        input,
        _permit: permit,
        deadline,
        _group: group,
    };
    let mut response = axum::http::Response::builder().status(StatusCode::OK);
    let mut bytes = 0;
    loop {
        let mut line = String::new();
        anyhow::ensure!(
            tokio::time::timeout_at(deadline, stdout.read_line(&mut line)).await?? > 0,
            "Git HTTP backend returned no headers"
        );
        bytes += line.len();
        anyhow::ensure!(bytes <= 8192, "Git HTTP headers exceed limit");
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        let (key, value) = line.split_once(':').context("Invalid Git HTTP header")?;
        let value = value.trim();
        if key.eq_ignore_ascii_case("status") {
            response = response.status(
                value
                    .split_whitespace()
                    .next()
                    .context("Missing Git HTTP status")?
                    .parse::<u16>()?,
            );
        } else if [
            "content-type",
            "content-length",
            "cache-control",
            "pragma",
            "expires",
        ]
        .iter()
        .any(|allowed| key.eq_ignore_ascii_case(allowed))
        {
            response = response.header(key, value);
        }
    }
    let stream = futures_util::stream::try_unfold(
        (ReaderStream::with_capacity(stdout, 64 * 1024), running),
        |(mut output, mut running)| async move {
            match tokio::time::timeout_at(running.deadline, output.next())
                .await
                .map_err(|_| {
                    std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "Factory Git transfer timed out",
                    )
                })? {
                Some(chunk) => Ok(Some((chunk?, (output, running)))),
                None => {
                    let status = running.child.wait().await?;
                    running._group.finished();
                    if !status.success() {
                        return Err(std::io::Error::other(
                            "Factory Git transport process failed",
                        ));
                    }
                    Ok(None)
                }
            }
        },
    );
    Ok(response.body(Body::from_stream(stream))?)
}

async fn serve(
    app: App,
    project: ProjectId,
    path: String,
    uri: axum::http::Uri,
    method: axum::http::Method,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if !service(&path, uri.query(), &method) {
        return error(
            StatusCode::NOT_FOUND,
            ErrorCode::NotFound,
            "Unknown Git HTTP service",
        );
    }
    let store = app.store.clone();
    let format = headers
        .get("x-factory-git-object-format")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("sha1")
        .to_owned();
    let repository =
        match tokio::task::spawn_blocking(move || store.git_transport_repository(project, &format))
            .await
        {
            Ok(Ok(path)) => path,
            Ok(Err(error)) => return db_error(error, RequestId::new()),
            Err(_) => return db_error(StoreError::Internal, RequestId::new()),
        };
    match backend(repository, path, uri, method, headers, body).await {
        Ok(response) => response,
        Err(error) => {
            eprintln!("Factory Git HTTP transport failed: {error:#}");
            db_error(StoreError::Internal, RequestId::new())
        }
    }
}

pub(super) async fn desktop(
    State(app): State<App>,
    Path((project, path)): Path<(ProjectId, String)>,
    OriginalUri(uri): OriginalUri,
    method: axum::http::Method,
    headers: HeaderMap,
    body: Body,
) -> Response {
    serve(app, project, path, uri, method, headers, body).await
}

pub(super) async fn runner(
    State(app): State<App>,
    Path((runner, project, path)): Path<(RunnerId, ProjectId, String)>,
    OriginalUri(uri): OriginalUri,
    method: axum::http::Method,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(error) = runner_access(&app, runner, &headers).await {
        return *error;
    }
    serve(app, project, path, uri, method, headers, body).await
}

#[cfg(test)]
#[path = "../tests/unit/git_http_tests.rs"]
mod tests;
