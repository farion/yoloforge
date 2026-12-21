//! Native Engineer bridge. No device/admin credentials enter the workspace.
use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Tool {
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
    IntentAction { intent: TicketId, body: RunIntentAction },
    CreateIntent { body: CreateTicket },
    PromptSession { root: CommandId, body: PromptSession },
    InterruptSession { root: CommandId, body: InterruptSession },
    ValidationRuns { before: Option<RequestId> },
    ReleaseDetail { release: RequestId },
    Releases { before: Option<RequestId> },
    StartRelease { body: factory_protocol::releases::Start },
}

pub(super) async fn agent(State(app): State<App>,
    Path((runner,command)): Path<(RunnerId,CommandId)>, headers: HeaderMap,
    body: Result<Json<Tool>,JsonRejection>) -> Response {
    let Some(token)=headers.get("authorization").and_then(|v|v.to_str().ok())
        .and_then(|v|v.strip_prefix("Bearer "))
        .filter(|s|s.len()==64 && s.bytes().all(|b|b.is_ascii_hexdigit())).map(str::to_owned)
    else {return error(StatusCode::UNAUTHORIZED,ErrorCode::Unauthorized,"Active Engineer grant required");};
    let Ok(Json(tool))=body else {
        return error(StatusCode::BAD_REQUEST,ErrorCode::InvalidRequest,"Invalid Engineer tool input");
    };
    let store=app.store.clone();
    let scope=tokio::task::spawn_blocking(move ||store.engineer_tool_project(runner,command,&token)).await;
    let project=match scope {
        Ok(Ok(project))=>project,
        Ok(Err(e))=>return db_error(e,RequestId::new()),
        Err(_)=>return db_error(StoreError::Internal,RequestId::new()),
    };
    let response=match tool {
        Tool::ServerLogs {cursor,since_ms,until_ms,lines}=>{
            Json(factory_protocol::process_logs::page(&factory_protocol::runner_diagnostics::Query {
                runner:None,cursor,since_ms,until_ms,lines,
            })).into_response()
        },
        Tool::Releases {before}=>super::releases::overview(State(app),Path(project),
            axum::extract::Query(super::releases::HistoryQuery {before})).await,
        Tool::StartRelease {body}=>super::releases::start(State(app),Path(project),Ok(Json(body))).await,
        tool=>{
            let supported:Vec<_>=if matches!(&tool,Tool::PromptSession {..}) {
                app.registry.read().await.entries.iter()
                    .filter(|(_,r)|r.input.capabilities.iter().any(|c|c==SESSION_PROMPT_QUEUE_CAPABILITY))
                    .map(|(id,_)|*id).collect()
            } else {vec![]};
            db_call(RequestId::new(),move ||app.store.engineer_tool(project,command,tool,&supported)).await
        },
    };
    let mut response=response;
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
