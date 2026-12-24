//! Read-only project analysis for native Chats. No admin credentials enter the workspace.
use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Tool {
    AdminContext { stream: Option<StreamId>, grant_root: Option<CommandId> },
    AdminManage { request: factory_protocol::chat_admin::Manage },
    Project,
    ListIntents { query: factory_protocol::desktop_reads::IntentQuery },
    ListSessions { before: Option<u64> },
    ReadIntent { intent: TicketId, before: Option<u64> },
    IntentHistory { intent: TicketId, before: Option<u64> },
    ReadSession { root: CommandId, before: Option<u64> },
    SessionLog { command: CommandId, after: Option<u64>, before: Option<u64> },
    ProjectLog { before: Option<u64> },
    ServerLogs {
        cursor: Option<String>,
        since_ms: Option<u64>,
        until_ms: Option<u64>,
        lines: Option<usize>,
    },
    ValidationRuns { run: Option<RequestId>, before: Option<RequestId> },
    ReleaseDetail { release: RequestId },
    Releases { before: Option<RequestId> },
}

pub(super) async fn agent(State(app): State<App>,
    Path((runner,command)): Path<(RunnerId,CommandId)>, headers: HeaderMap,
    body: Result<Json<Tool>,JsonRejection>) -> Response {
    let Some(token)=headers.get("authorization").and_then(|v|v.to_str().ok())
        .and_then(|v|v.strip_prefix("Bearer "))
        .filter(|s|s.len()==64 && s.bytes().all(|b|b.is_ascii_hexdigit())).map(str::to_owned)
    else {return error(StatusCode::UNAUTHORIZED,ErrorCode::Unauthorized,"Active Chat grant required");};
    let Ok(Json(tool))=body else {
        return error(StatusCode::BAD_REQUEST,ErrorCode::InvalidRequest,
            "Invalid Chat tool input; read factory_admin_context for administration operation bodies, request IDs and revision fields");
    };
    let guard = app.registry.read().await;
    let Some(entry) = guard.entries.get(&runner)
        .filter(|entry| entry.connection() != ConnectionState::Unreachable) else {
        return db_error(StoreError::NotFound, RequestId::new());
    };
    let registration = entry.registration;
    let store=app.store.clone();
    let scope_token=token.clone();
    let scope=tokio::task::spawn_blocking(move ||store.chat_tool_project(runner,registration,command,&scope_token)).await;
    let project=match scope {
        Ok(Ok(project))=>project,
        Ok(Err(e))=>return db_error(e,RequestId::new()),
        Err(_)=>return db_error(StoreError::Internal,RequestId::new()),
    };
    // Keep the registration stable through a write, not just its initial lookup.
    let _registration_guard=matches!(&tool,Tool::AdminManage {..}).then_some(guard);
    let response=match tool {
        Tool::AdminContext {stream,grant_root}=>db_call(RequestId::new(),
            move ||app.store.chat_admin_context(runner,registration,command,&token,stream,grant_root)).await,
        Tool::AdminManage {request}=>db_call(request.operation.request_id(),
            move ||app.store.chat_admin_manage(runner,registration,command,&token,request)).await,
        Tool::ServerLogs {cursor,since_ms,until_ms,lines}=>{
            Json(factory_protocol::process_logs::page(&factory_protocol::runner_diagnostics::Query {
                runner:None,cursor,since_ms,until_ms,lines,
            })).into_response()
        },
        Tool::Releases {before}=>super::releases::overview(State(app.clone()),Path(project),
            axum::extract::Query(super::releases::HistoryQuery {before})).await,
        tool=>{
            db_call(RequestId::new(),move ||app.store.chat_tool(project,tool)).await
        },
    };
    let mut response=response;
    response.headers_mut().insert(axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"));
    response
}

pub(super) async fn admin_grant(State(app): State<App>,
    Path((project,root)): Path<(ProjectId,CommandId)>,
    axum::Extension(who): axum::Extension<Principal>) -> Response {
    if who.role!=DeviceRole::Admin {
        return error(StatusCode::FORBIDDEN,ErrorCode::Unauthorized,"Factory administrator access required for Chat grants");
    }
    no_cache(db_call(RequestId::new(),move ||app.store.chat_admin_grant(project,root)).await)
}

pub(super) async fn set_admin_grant(State(app): State<App>,
    Path((project,root)): Path<(ProjectId,CommandId)>,
    axum::Extension(who): axum::Extension<Principal>,
    body: Result<Json<factory_protocol::chat_admin::SetGrant>,JsonRejection>) -> Response {
    if who.role!=DeviceRole::Admin {
        return error(StatusCode::FORBIDDEN,ErrorCode::Unauthorized,"Factory administrator access required for Chat grants");
    }
    let Ok(Json(body))=body else {
        return error(StatusCode::BAD_REQUEST,ErrorCode::InvalidRequest,"Invalid Chat administration grant");
    };
    no_cache(db_call(body.request_id,move ||app.store.set_chat_admin_grant(project,root,body,who.device_id)).await)
}

fn no_cache(mut response: Response) -> Response {
    response.headers_mut().insert(axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_server_logs_only_accept_bounded_log_query_fields() {
        let tool: Tool = serde_json::from_value(serde_json::json!({
            "action":"server_logs", "lines":20, "since_ms":1, "until_ms":2, "cursor":"boot:0"
        })).unwrap();
        assert!(matches!(tool, Tool::ServerLogs {lines:Some(20),..}));
        for field in ["project", "runner", "path", "command", "token"] {
            assert!(serde_json::from_value::<Tool>(serde_json::json!({
                "action":"server_logs", field:"not-allowed"
            })).is_err());
        }
        assert!(serde_json::from_value::<Tool>(serde_json::json!({"action":"server_logs"})).is_ok());
    }
}
