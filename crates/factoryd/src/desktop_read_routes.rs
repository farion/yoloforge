//! Scoped resource reads and desktop snapshot projection.
use super::*;

pub(super) async fn snapshot() -> Response {
    retired_snapshot()
}
fn retired_snapshot() -> Response {
    error(StatusCode::GONE, ErrorCode::InvalidRequest,
        "Full snapshots were retired. Update the client and use /v1/desktop/view or scoped paginated resource endpoints.")
}
pub(super) async fn runner_snapshot() -> Response {
    retired_snapshot()
}
pub(super) async fn runner_presence_candidates(
    State(app): State<App>,
    Path(id): Path<RunnerId>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.runner_presence_candidates(id)
    })
    .await
}
pub(super) async fn activity_count(State(app): State<App>) -> Response {
    let online = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, entry)| entry.connection() == ConnectionState::Online)
        .map(|(id, _)| id.to_string())
        .collect::<Vec<_>>();
    db_call(RequestId::new(), move || {
        app.store
            .running_agent_count(online)
            .map(|count| serde_json::json!({"running":count}))
    })
    .await
}
#[derive(serde::Deserialize, Default)]
pub(super) struct ScopedProjectFilter {
    project: Option<ProjectId>,
    before: Option<String>,
}
#[derive(serde::Deserialize, Default)]
pub(super) struct ScopedStreamFilter {
    stream: Option<StreamId>,
    before: Option<String>,
}
#[derive(serde::Deserialize, Default)]
pub(super) struct ScopedCommandFilter {
    command: Option<CommandId>,
    before: Option<String>,
}
pub(super) async fn scoped_projects(
    State(app): State<App>,
    Query(q): Query<ScopedProjectFilter>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.resource_page("projects", None, q.before)
    })
    .await
}
pub(super) async fn scoped_streams(
    State(app): State<App>,
    Query(q): Query<ScopedProjectFilter>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store
            .resource_page("streams", q.project.map(|id| id.to_string()), q.before)
    })
    .await
}
pub(super) async fn scoped_commands(
    State(app): State<App>,
    Query(q): Query<ScopedStreamFilter>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store
            .resource_page("commands", q.stream.map(|id| id.to_string()), q.before)
    })
    .await
}
pub(super) async fn scoped_questions(
    State(app): State<App>,
    Query(q): Query<ScopedCommandFilter>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store
            .resource_page("questions", q.command.map(|id| id.to_string()), q.before)
    })
    .await
}
pub(super) async fn scoped_question_detail(
    State(app): State<App>,
    Path(id): Path<QuestionId>,
) -> Response {
    db_call(RequestId::new(), move || app.store.question_payload(id)).await
}
pub(super) async fn scoped_question_details(
    State(app): State<App>,
    Json(body): Json<factory_protocol::desktop_reads::QuestionDetailQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.question_payloads(&body.ids)
    })
    .await
}
pub(super) async fn scoped_tickets(
    State(app): State<App>,
    Query(q): Query<ScopedProjectFilter>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store
            .resource_page("tickets", q.project.map(|id| id.to_string()), q.before)
    })
    .await
}
pub(super) async fn scoped_command_execution_context(
    State(app): State<App>,
    Path(id): Path<CommandId>,
    axum::Extension(principal): axum::Extension<Principal>,
) -> Response {
    if principal.role == DeviceRole::Runner {
        let registry = app.registry.read().await;
        let compatible = principal
            .runner_id
            .and_then(|runner| registry.entries.get(&runner))
            .is_some_and(|entry| {
                entry
                    .input
                    .capabilities
                    .iter()
                    .any(|c| factory_core::supports_intent_state_capability(c))
            });
        if !compatible {
            return error(StatusCode::CONFLICT,ErrorCode::WorkConflict,
                "Runner aktualisieren: Der Ausführungskontext benötigt typisierte Intent-Zustände mit Abnahme; kein Auftrag wurde erneut gestartet.");
        }
    }
    db_call(RequestId::new(), move || {
        app.store.command_execution_context(id)
    })
    .await
}
pub(super) async fn scoped_hosting_candidates(
    State(app): State<App>,
    Path((project, runner)): Path<(ProjectId, RunnerId)>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.hosting_candidates(project, runner)
    })
    .await
}
pub(super) async fn indexed_intents(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
    Query(query): Query<factory_protocol::desktop_reads::IntentQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.intent_list(project, query)
    })
    .await
}
pub(super) async fn indexed_intent_counts(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.intent_list_counts(project)
    })
    .await
}
pub(super) async fn indexed_project_detail(
    State(app): State<App>,
    Path(project): Path<ProjectId>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.desktop_project_detail(project)
    })
    .await
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ContextQuery {
    before: Option<u64>,
    #[serde(default)]
    complete: bool,
}
pub(super) async fn indexed_intent_context(
    State(app): State<App>,
    Path(ticket): Path<TicketId>,
    Query(query): Query<ContextQuery>,
    headers: HeaderMap,
) -> Response {
    if query.complete {
        if query.before.is_some() {
            return error(
                StatusCode::BAD_REQUEST,
                ErrorCode::InvalidRequest,
                "Complete Intent reads do not accept a cursor",
            );
        }
        http_router::complete_intent(app.store, ticket, headers).await
    } else {
        db_call(RequestId::new(), move || {
            app.store.intent_context(ticket, query.before)
        })
        .await
    }
}
pub(super) async fn indexed_session_context(
    State(app): State<App>,
    Path(root): Path<CommandId>,
    Query(query): Query<ContextQuery>,
) -> Response {
    db_call(RequestId::new(), move || {
        app.store.session_context(root, query.before)
    })
    .await
}
pub(super) async fn tab_activity(
    State(app): State<App>,
    Json(query): Json<factory_protocol::desktop_reads::TabActivityQuery>,
) -> Response {
    let online = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, entry)| entry.connection() == ConnectionState::Online)
        .map(|(id, _)| id.to_string())
        .collect::<Vec<_>>();
    db_call(RequestId::new(), move || {
        app.store.tab_activity(&query.roots, &online)
    })
    .await
}
pub(super) async fn tab_status(
    State(app): State<App>,
    Json(query): Json<factory_protocol::desktop_reads::TabStatusQuery>,
) -> Response {
    let online = app
        .registry
        .read()
        .await
        .entries
        .iter()
        .filter(|(_, entry)| entry.connection() == ConnectionState::Online)
        .map(|(id, _)| id.to_string())
        .collect::<Vec<_>>();
    db_call(RequestId::new(), move || {
        app.store.tab_status(&query.tabs, &online)
    })
    .await
}
pub(super) async fn indexed_desktop_view(
    State(app): State<App>,
    Query(query): Query<factory_protocol::desktop_reads::ViewQuery>,
) -> Response {
    indexed_desktop_response(app, query).await
}
pub(super) async fn indexed_desktop_view_json(
    State(app): State<App>,
    Json(query): Json<factory_protocol::desktop_reads::ViewQuery>,
) -> Response {
    indexed_desktop_response(app, query).await
}
async fn indexed_desktop_response(
    app: App,
    mut query: factory_protocol::desktop_reads::ViewQuery,
) -> Response {
    if query.shared_boot != Some(app.boot_id) {
        query.shared_since = None;
    }
    let started = std::time::Instant::now();
    let gate = app.snapshot_work.clone();
    match gate
        .run(move || {
            let _diagnostics =
                read_diagnostics::Request::new("desktop_view", started).view(&query.view);
            let read = match app.store.desktop_view(&query) {
                Ok(value) => value,
                Err(error) => return db_error(error, RequestId::new()),
            };
            let mut snapshot = snapshot_value(&app, read.snapshot, true);
            snapshot
                .server_capabilities
                .push(factory_protocol::desktop_reads::CAPABILITY.into());
            snapshot
                .server_capabilities
                .push(factory_protocol::desktop_reads::SHARED_METADATA_CAPABILITY.into());
            if read.shared_unchanged {
                snapshot
                    .server_capabilities
                    .push(factory_protocol::desktop_reads::SHARED_UNCHANGED.into());
            }
            snapshot
                .server_capabilities
                .push(factory_protocol::desktop_reads::SCROLL_CAPABILITY.into());
            snapshot
                .server_capabilities
                .push(factory_protocol::desktop_reads::TAB_ACTIVITY_CAPABILITY.into());
            snapshot
                .server_capabilities
                .push(factory_protocol::project_sync::INTEGRATION_CAPABILITY.into());
            snapshot
                .server_capabilities
                .push(factory_protocol::project_sync::TARGETS_CAPABILITY.into());
            snapshot
                .server_capabilities
                .push(factory_protocol::project_sync::REMOVE_TARGET_CAPABILITY.into());
            snapshot
                .server_capabilities
                .push(factory_protocol::project_sync::STATUS_CAPABILITY.into());
            let mut response = factory_protocol::desktop_reads::ViewResponse {
                overview_counts: read.overview_counts,
                activity_counts: read.activity_counts,
                direct_counts: read.direct_counts,
                navigation: read.navigation,
                snapshot,
                rows: read.rows,
                next: read.next,
                previous: read.previous,
                next_sequence: read.next_sequence,
                counts: read.counts,
                runner_offline: read.runner_offline,
                project_picker: read.project_picker,
            };
            loop {
                let encoded = {
                    let _serialization =
                        read_diagnostics::span(read_diagnostics::Phase::Serialization);
                    factory_protocol::desktop_reads::encode_view_response(&response, &query.view)
                };
                match encoded {
                    Ok(body) => {
                        read_diagnostics::response(body.len(), false);
                        return (
                            [(axum::http::header::CONTENT_TYPE, "application/json")],
                            body,
                        )
                            .into_response();
                    }
                    Err(factory_protocol::desktop_reads::ResponseEncodingError::TooLarge(
                        bytes,
                    )) => {
                        read_diagnostics::response(bytes, false);
                        if !matches!(query.view.as_str(), "" | "tasks")
                            || !factory_protocol::desktop_reads::shrink_intent_page(
                                &mut response,
                                query.reverse,
                            )
                        {
                            return error(StatusCode::INTERNAL_SERVER_ERROR,ErrorCode::Internal,
                        "Desktop metadata exceeds its byte budget; no detail payload was returned");
                        }
                        // Only serialize a smaller in-memory projection. Shared facts,
                        // SQL and token totals are never recomputed for the byte budget.
                        read_diagnostics::response(bytes, true);
                        continue;
                    }
                    Err(_) => return db_error(StoreError::Internal, RequestId::new()),
                }
            }
        })
        .await
    {
        Ok(response) => response,
        Err(snapshot_work::Error::Busy) => error(
            StatusCode::SERVICE_UNAVAILABLE,
            ErrorCode::Internal,
            "Desktop read capacity busy",
        ),
        Err(snapshot_work::Error::Worker) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            ErrorCode::Internal,
            "Desktop read worker failed",
        ),
    }
}
pub(super) async fn desktop_snapshot() -> Response {
    retired_snapshot()
}

fn snapshot_value(app: &App, durable: store::DurableSnapshot, compact: bool) -> Snapshot {
    // Keep the registry lock only for the small transient projection, never
    // while serializing the historical command list.
    let (revision, runners) = {
        let registry = app.registry.blocking_read();
        (
            registry.revision,
            registry
                .entries
                .iter()
                .map(|(id, e)| e.view(*id, None))
                .collect(),
        )
    };
    let mut snapshot = Snapshot {
        runner_names: durable.runner_names,
        project_capacity: app.store.observed_capacity(),
        session_states: Default::default(),
        server_resources: factory_platform::resources::latest(),
        intent_archive: durable.intent_archive,
        intent_archive_context: durable.intent_archive_context,
        project_sync: durable.project_sync,
        release_failures: durable.release_failures,
        intent_routing_commands: durable.intent_routing_commands,
        intent_integration_activity: durable.intent_integration_activity,
        manual_sessions: durable.manual_sessions,
        prompt_deliveries: durable.prompt_deliveries,
        deferred_manual_turns: durable.deferred_manual_turns,
        draft_resets: durable.draft_resets,
        intent_problems: durable.intent_problems,
        directs: durable.directs,
        server_capabilities: vec![
            SESSION_INTERRUPT_CAPABILITY.into(),
            QUESTION_ANSWER_IMAGES_CAPABILITY.into(),
            DESKTOP_PRESENCE_CAPABILITY.into(),
            RUNNER_MANAGEMENT_CAPABILITY.into(),
            DISCUSSION_CAPABILITY.into(),
            DISCUSSION_PROMPT_CAPABILITY.into(),
            IMPLEMENTATION_PROMPT_CAPABILITY.into(),
            MANUAL_SESSION_CAPABILITY.into(),
            SESSION_CHAT_CAPABILITY.into(),
            SESSION_PROMPT_QUEUE_CAPABILITY.into(),
            SESSION_PROMPT_CONTINUATION_CAPABILITY.into(),
            SESSION_PROMPT_STEERING_CAPABILITY.into(),
            TARGET_GIT_CAPABILITY.into(),
            factory_protocol::directs::CAPABILITY.into(),
            DELETE_FAILED_TASK_CAPABILITY.into(),
            DELETE_INACTIVE_TASK_CAPABILITY.into(),
            factory_protocol::MANUAL_INTENT_ACCEPTANCE_CAPABILITY.into(),
            DELETE_TASK_CAPABILITY.into(),
            DRAFT_RESET_CAPABILITY.into(),
            MERGER_DRAFT_RESET_CAPABILITY.into(),
            CANCEL_INTENT_CAPABILITY.into(),
            factory_protocol::releases::CAPABILITY.into(),
            factory_protocol::project_checks::CAPABILITY.into(),
            INTENT_ACTION_CAPABILITY.into(),
            factory_protocol::project_sync::REPAIR_CAPABILITY.into(),
        ],
        token_totals: durable.token_totals,
        intent_line_counts: durable.intent_line_counts,
        session_activity_unix_ms: durable.session_activity_unix_ms,
        command_failed_unix_ms: durable.command_failed_unix_ms,
        editable_tasks: durable.editable_tasks,
        session_titles: durable.session_titles,
        intent_session_activity: durable.intent_session_activity,
        payloads_deferred: compact,
        session_closures: durable.session_closures,
        session_models: durable.session_models,
        execution_workspaces: durable.execution_workspaces,
        session_reasoning: durable.session_reasoning,
        compactions: durable.compactions,
        runtime_terminations: durable.runtime_terminations,
        scheduler_policies: durable.scheduler_policies,
        token_budgets: durable.token_budgets,
        protocol_version: PROTOCOL_VERSION,
        server_version: env!("CARGO_PKG_VERSION").into(),
        boot_id: app.boot_id,
        revision,
        runners,
        projects: durable.projects,
        tickets: durable.tickets,
        event_cursor: durable.cursor,
        streams: durable.streams,
        commands: durable.commands,
        questions: durable.questions,
        controls: durable.controls,
    };
    snapshot
        .server_capabilities
        .push(factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(SESSION_PROMPT_DELIVERY_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::intent_history::CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::project_sync::MERGER_TIMELINE_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::project_sync::MAIN_DELIVERY_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::project_sync::RUNNER_CHECKOUT_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_core::INTENT_STATE_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(INTENT_RUNNER_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(UNARCHIVE_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(INTENT_GRILL_ME_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::models::INTENT_MODEL_SELECTION_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::mcp::INTENT_MCP_SELECTION_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::subagents::CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::FOLLOW_UP_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::DELETE_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::EMPTY_DELETE_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::ARCHIVE_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::DEFER_RELEASE_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::SESSION_OPTIONS_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::directs::PROMPT_QUEUE_CAPABILITY.into());
    snapshot
        .server_capabilities
        .push(factory_protocol::desktop_reads::TAB_STATUS_CAPABILITY.into());
    snapshot.session_states = factory_protocol::interactive::project(&snapshot);
    snapshot
}
