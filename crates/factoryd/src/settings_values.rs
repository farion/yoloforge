use super::*;
use axum::Extension;
use factory_protocol::settings_values::{Save, Tool, CAPABILITY};
use store::settings_values::{AgentUse, GithubPublish};

fn private(mut response: Response) -> Response {
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}

fn denied() -> Response {
    error(
        StatusCode::FORBIDDEN,
        ErrorCode::Unauthorized,
        "Factory administrator access required",
    )
}

pub(super) async fn factory_list(
    State(app): State<App>,
    Extension(who): Extension<Principal>,
) -> Response {
    if who.role != DeviceRole::Admin {
        return denied();
    }
    list(app, None).await
}
pub(super) async fn project_list(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
) -> Response {
    list(app, Some(project)).await
}
async fn list(app: App, project: Option<ProjectId>) -> Response {
    private(db_call(RequestId::new(), move || app.store.list_values(project)).await)
}

pub(super) async fn factory_create(
    State(app): State<App>,
    Extension(who): Extension<Principal>,
    body: Result<Json<Save>, JsonRejection>,
) -> Response {
    if who.role != DeviceRole::Admin {
        return denied();
    }
    save(app, None, None, body).await
}
pub(super) async fn factory_edit(
    State(app): State<App>,
    Extension(who): Extension<Principal>,
    Path(key): Path<String>,
    body: Result<Json<Save>, JsonRejection>,
) -> Response {
    if who.role != DeviceRole::Admin {
        return denied();
    }
    save(app, None, Some(key), body).await
}
pub(super) async fn project_create(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    body: Result<Json<Save>, JsonRejection>,
) -> Response {
    save(app, Some(project), None, body).await
}
pub(super) async fn project_edit(
    State(app): State<App>,
    Path((project, key)): Path<(ProjectId, String)>,
    body: Result<Json<Save>, JsonRejection>,
) -> Response {
    save(app, Some(project), Some(key), body).await
}
async fn save(
    app: App,
    project: Option<ProjectId>,
    key: Option<String>,
    body: Result<Json<Save>, JsonRejection>,
) -> Response {
    // Axum's raw rejection can include invalid input. Do not echo it.
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid Values and Secrets form",
        );
    };
    private(
        db_call(RequestId::new(), move || {
            app.store.save_value(project, key.as_deref(), body)?;
            Ok(serde_json::json!({}))
        })
        .await,
    )
}
pub(super) async fn factory_delete(
    State(app): State<App>,
    Extension(who): Extension<Principal>,
    Path(key): Path<String>,
) -> Response {
    if who.role != DeviceRole::Admin {
        return denied();
    }
    delete(app, None, key).await
}
pub(super) async fn project_delete(
    State(app): State<App>,
    Path((project, key)): Path<(ProjectId, String)>,
) -> Response {
    delete(app, Some(project), key).await
}
async fn delete(app: App, project: Option<ProjectId>, key: String) -> Response {
    private(
        db_call(RequestId::new(), move || {
            app.store.delete_value(project, &key)?;
            Ok(serde_json::json!({}))
        })
        .await,
    )
}

pub(super) async fn issue(
    State(app): State<App>,
    Path((runner, command)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
) -> Response {
    let guard = match runner_access(&app, runner, &headers).await {
        Ok(guard) => guard,
        Err(error) => return *error,
    };
    let entry = &guard.entries[&runner];
    if !entry.input.capabilities.iter().any(|cap| cap == CAPABILITY) {
        return private(
            Json(Option::<factory_protocol::settings_values::RunGrant>::None).into_response(),
        );
    }
    let registration = entry.registration;
    drop(guard);
    let store = app.store.clone();
    private(
        db_call(RequestId::new(), move || {
            store.issue_value_grant(runner, Some(registration), command)
        })
        .await,
    )
}

pub(super) async fn agent(
    State(app): State<App>,
    Path((runner, command)): Path<(RunnerId, CommandId)>,
    headers: HeaderMap,
    body: Result<Json<Tool>, JsonRejection>,
) -> Response {
    let Some(token) = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
    else {
        return error(
            StatusCode::UNAUTHORIZED,
            ErrorCode::Unauthorized,
            "Active Values and Secrets grant required",
        );
    };
    let Ok(Json(tool)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid Values and Secrets tool input",
        );
    };
    let guard = app.registry.read().await;
    let registration = if runner == store::factory_merger::actor() {
        None
    } else {
        let Some(entry) = guard
            .entries
            .get(&runner)
            .filter(|entry| entry.connection() != ConnectionState::Unreachable)
        else {
            return db_error(StoreError::NotFound, RequestId::new());
        };
        Some(entry.registration)
    };
    drop(guard);
    let result = tokio::task::spawn_blocking(move || {
        app.store
            .use_agent_value(runner, registration, command, &token, tool)
    })
    .await;
    private(match result {
        Ok(Ok(AgentUse::Metadata(entries))) => {
            Json(serde_json::json!({"entries":entries})).into_response()
        }
        Ok(Ok(AgentUse::Value(value))) => Json(serde_json::json!({"value":value})).into_response(),
        Ok(Ok(AgentUse::Publish(input))) => match publish(input).await {
            Ok(()) => Json(serde_json::json!({"published":true})).into_response(),
            Err(message) => error(StatusCode::BAD_GATEWAY, ErrorCode::Internal, message),
        },
        Ok(Err(err)) => db_error(err, RequestId::new()),
        Err(_) => db_error(StoreError::Internal, RequestId::new()),
    })
}

pub(super) async fn publish(input: GithubPublish) -> Result<(), &'static str> {
    const OFFLINE: &str = "GitHub could not be reached. Check the Factory connection and the GitHub release before retrying.";
    tokio::time::timeout(
        std::time::Duration::from_secs(16),
        publish_draft(input, OFFLINE),
    )
    .await
    .map_err(|_| OFFLINE)?
}

#[derive(serde::Deserialize)]
struct GithubRelease {
    id: u64,
    tag_name: String,
    draft: bool,
}

async fn publish_draft(input: GithubPublish, offline: &'static str) -> Result<(), &'static str> {
    const ACCESS: &str = "GitHub rejected the release request. Verify the token has Contents write access to this repository.";
    const MISSING: &str = "GitHub draft release not found. Push the tag and prepare its draft release before retrying.";
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(6))
        .build()
        .map_err(|_| offline)?;
    let [owner, repo] = input.repository;
    let base = format!("https://api.github.com/repos/{owner}/{repo}");
    let request = |request: reqwest::RequestBuilder| {
        request
            .header("User-Agent", "YoloForge")
            .header("Accept", "application/vnd.github+json")
            .header("Authorization", input.authorization.clone())
    };
    // Publishing is idempotent and only changes a draft for an existing tag.
    // Never use a destination or redirect supplied by a caller or provider.
    let status = request(client.get(format!("{base}/releases/tags/{}", input.tag)))
        .send()
        .await
        .map_err(|_| offline)?
        .status();
    if status.is_success() {
        return Ok(());
    } // This endpoint returns published releases.
    if status != StatusCode::NOT_FOUND {
        return Err(ACCESS);
    }
    let status = request(client.get(format!("{base}/git/ref/tags/{}", input.tag)))
        .send()
        .await
        .map_err(|_| offline)?
        .status();
    if !status.is_success() {
        return Err(MISSING);
    }
    for page in 1..=5 {
        let mut response = request(client.get(format!("{base}/releases?per_page=30&page={page}")))
            .send()
            .await
            .map_err(|_| offline)?;
        if !response.status().is_success() {
            return Err(ACCESS);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| offline)? {
            if body.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err("GitHub's release list is too large. Publish the draft from GitHub.");
            }
            body.extend_from_slice(&chunk);
        }
        let rows: Vec<GithubRelease> = serde_json::from_slice(&body).map_err(|_| ACCESS)?;
        if let Some(release) = rows.iter().find(|row| row.tag_name == input.tag) {
            if !release.draft {
                return Ok(());
            }
            let status = request(client.patch(format!("{base}/releases/{}", release.id)))
                .json(&serde_json::json!({"draft":false}))
                .send()
                .await
                .map_err(|_| offline)?
                .status();
            return if status.is_success() {
                Ok(())
            } else {
                Err(ACCESS)
            };
        }
        if rows.len() < 30 {
            break;
        }
    }
    Err(MISSING)
}
