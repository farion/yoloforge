//! Project analysis and scoped mutations for native Chats.
use super::*;
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IntentWrite {
    pub(crate) reason: String,
    pub(crate) operation: Write,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Write {
    CreateIntent {
        body: Creation,
    },
    SetDependencies {
        resource: TicketId,
        body: SetDependencies,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Creation {
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) acceptance_criteria: String,
    pub(crate) settings: factory_protocol::models::SubmitTaskWithModel,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Tool {
    AdminContext {
        intent: Option<TicketId>,
        message: Option<RequestId>,
        stream: Option<StreamId>,
        grant_root: Option<CommandId>,
    },
    AdminManage {
        request: factory_protocol::chat_admin::Manage,
    },
    IntentWrite {
        request: IntentWrite,
    },
    Project {},
    ListIntents {
        query: factory_protocol::desktop_reads::IntentQuery,
    },
    ListSessions {
        before: Option<u64>,
    },
    ReadIntent {
        intent: TicketId,
        before: Option<u64>,
    },
    IntentHistory {
        intent: TicketId,
        before: Option<u64>,
    },
    ReadSession {
        root: CommandId,
        before: Option<u64>,
    },
    SessionLog {
        command: CommandId,
        after: Option<u64>,
        before: Option<u64>,
    },
    ProjectLog {
        project: Option<ProjectId>,
        before: Option<u64>,
    },
    ServerLogs {
        cursor: Option<String>,
        since_ms: Option<u64>,
        until_ms: Option<u64>,
        lines: Option<usize>,
    },
    ValidationRuns {
        run: Option<RequestId>,
        before: Option<RequestId>,
    },
    ReleaseDetail {
        release: RequestId,
    },
    Releases {
        before: Option<RequestId>,
    },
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
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_owned)
    else {
        return error(
            StatusCode::UNAUTHORIZED,
            ErrorCode::Unauthorized,
            "Active Chat grant required",
        );
    };
    let Ok(Json(tool)) = body else {
        return error(StatusCode::BAD_REQUEST,ErrorCode::InvalidRequest,
            "Invalid Chat tool input; read factory_admin_context for administration operation bodies, request IDs and revision fields");
    };
    let registration = analysis_registration(&app.registry, runner).await;
    let store = app.store.clone();
    let scope_token = token.clone();
    if matches!(tool, Tool::ProjectLog { .. } | Tool::ServerLogs { .. }) {
        if registration.is_none() && runner != store::factory_merger::actor() {
            return db_error(StoreError::NotFound, RequestId::new());
        }
        return no_cache(
            db_call(RequestId::new(), move || {
                store.agent_log(runner, registration, command, &scope_token, tool)
            })
            .await,
        );
    }
    let Some(registration) = registration else {
        return db_error(StoreError::NotFound, RequestId::new());
    };
    let project =
        match db_read(move || store.chat_tool_project(runner, registration, command, &scope_token))
            .await
        {
            Ok(project) => project,
            Err(response) => return response,
        };
    let response = match tool {
        Tool::AdminContext {
            intent,
            message,
            stream,
            grant_root,
        } => {
            db_call(RequestId::new(), move || {
                app.store.chat_admin_context(
                    runner,
                    registration,
                    command,
                    &token,
                    stream,
                    grant_root,
                    intent,
                    message,
                )
            })
            .await
        }
        Tool::IntentWrite { request } => {
            db_call(request.id(), move || {
                app.store
                    .chat_intent_write(runner, registration, command, &token, request)
            })
            .await
        }
        Tool::AdminManage { request } => {
            let supported = super::review_routes::intent_input_runners(&app).await;
            db_call(request.operation.request_id(), move || {
                app.store.chat_admin_manage(
                    runner,
                    registration,
                    command,
                    &token,
                    request,
                    &supported,
                )
            })
            .await
        }
        Tool::Releases { before } => {
            super::releases::overview(
                State(app.clone()),
                Path(project),
                axum::extract::Query(super::releases::HistoryQuery { before }),
            )
            .await
        }
        tool => db_call(RequestId::new(), move || app.store.chat_tool(project, tool)).await,
    };
    let mut response = response;
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}

async fn analysis_registration(
    registry: &RwLock<Registry>,
    runner: RunnerId,
) -> Option<RegistrationId> {
    let registry = registry.read().await;
    // The pinned Chat grant authenticates the request below. Losing the
    // independent presence stream must not turn stored diagnostics into a 404.
    registry
        .entries
        .get(&runner)
        .filter(|entry| !entry.departed)
        .map(|entry| entry.registration)
}

pub(super) async fn admin_grant(
    State(app): State<App>,
    Path((project, root)): Path<(ProjectId, CommandId)>,
    axum::Extension(who): axum::Extension<Principal>,
) -> Response {
    if who.role != DeviceRole::Admin {
        return error(
            StatusCode::FORBIDDEN,
            ErrorCode::Unauthorized,
            "Factory administrator access required for Chat grants",
        );
    }
    no_cache(
        db_call(RequestId::new(), move || {
            app.store.chat_admin_grant(project, root)
        })
        .await,
    )
}

pub(super) async fn set_admin_grant(
    State(app): State<App>,
    Path((project, root)): Path<(ProjectId, CommandId)>,
    axum::Extension(who): axum::Extension<Principal>,
    body: Result<Json<factory_protocol::chat_admin::SetGrant>, JsonRejection>,
) -> Response {
    if who.role != DeviceRole::Admin {
        return error(
            StatusCode::FORBIDDEN,
            ErrorCode::Unauthorized,
            "Factory administrator access required for Chat grants",
        );
    }
    let Ok(Json(body)) = body else {
        return error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid Chat administration grant",
        );
    };
    no_cache(
        db_call(body.request_id, move || {
            app.store
                .set_chat_admin_grant(project, root, body, who.device_id)
        })
        .await,
    )
}

fn no_cache(mut response: Response) -> Response {
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"),
    );
    response
}

#[cfg(test)]
#[path = "../tests/unit/chat_tools/tests.rs"]
mod tests;
