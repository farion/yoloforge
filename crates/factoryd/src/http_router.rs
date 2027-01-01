//! Factory http router.
use super::*;
mod resources;

#[cfg(test)]
#[path = "../tests/unit/intent_transport.rs"]
mod intent_transport_tests;

pub(super) async fn complete_intent(
    store: Store,
    ticket: TicketId,
    headers: HeaderMap,
) -> Response {
    let prepared = match db_read(move || store.intent_document(ticket)).await {
        Ok(value) => value,
        Err(response) => return response,
    };
    document_response(&headers, &prepared.tag, prepared.json, prepared.compressed)
}

fn document_response(
    headers: &HeaderMap,
    tag: &str,
    json: bytes::Bytes,
    compressed: bytes::Bytes,
) -> Response {
    let unchanged = headers
        .get_all("if-none-match")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|v| {
            v.trim() == "*" || v.trim().trim_start_matches("W/") == tag.trim_start_matches("W/")
        });
    let zstd = headers
        .get_all("accept-encoding")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|v| v.trim().eq_ignore_ascii_case("zstd"));
    let response = if unchanged {
        StatusCode::NOT_MODIFIED.into_response()
    } else if zstd {
        (
            [
                ("content-type", "application/json"),
                ("content-encoding", "zstd"),
            ],
            compressed,
        )
            .into_response()
    } else {
        ([("content-type", "application/json")], json).into_response()
    };
    (
        [
            ("etag", tag),
            ("vary", "Accept-Encoding"),
            ("cache-control", "private, no-cache"),
        ],
        response,
    )
        .into_response()
}

pub fn router(token: &str, store: Store) -> Router {
    router_with_shutdown(
        token,
        store,
        Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
}

pub fn router_with_shutdown(
    token: &str,
    store: Store,
    stopping: Arc<std::sync::atomic::AtomicBool>,
) -> Router {
    let state = App {
        runner_background: Default::default(),
        runner_catalog_background: Default::default(),
        runner_mutations: Default::default(),
        registry: Arc::default(),
        token_hash: (!token.is_empty()).then(|| Sha256::digest(token.as_bytes()).into()),
        boot_id: BootId::new(),
        snapshot_work: snapshot_work::Gate::new(store.0.reader_capacity()),
        live_pages: Default::default(),
        store,
        stopping,
        mcp_probes: Default::default(),
        releases: Default::default(),
        bundle_uploads: Arc::new(tokio::sync::Semaphore::new(1)),
        file_previews: Default::default(),
        runner_diagnostics: Default::default(),
        sync_cli: sync_cli::Hub::start(),
    };
    desktop_observations::start(state.clone());
    resources::routes()
        .route("/v1/projects/{id}/directs", get(direct_routes::list))
        .route(
            "/v1/projects/{id}/releases",
            get(releases::overview).post(releases::start),
        )
        .route(
            "/v1/projects/{id}/validations",
            get(releases::validation_runs),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/validations",
            get(releases::runner_validation_runs),
        )
        .route(
            "/v1/runners/{id}/validations/next",
            post(releases::next_validation),
        )
        .route(
            "/v1/runners/{id}/model-catalog/events",
            get(model_routes::catalog_changes),
        )
        .route(
            "/v1/runners/{id}/validations/{run}",
            post(releases::validation_update),
        )
        .route(
            "/v1/projects/{project}/releases/{id}",
            get(releases::detail).delete(releases::cancel),
        )
        .route(
            "/v1/runners/{runner}/releases/checkouts",
            get(releases::checkouts),
        )
        .route(
            "/v1/runners/{runner}/releases/listen",
            post(releases::listen),
        )
        .route(
            "/v1/runners/{runner}/releases/returns",
            get(releases::pending_returns),
        )
        .route(
            "/v1/runners/{runner}/releases/{id}/return",
            axum::routing::put(releases::return_result).post(releases::return_failure),
        )
        .route("/v1/runners/{runner}/releases/{id}", post(releases::update))
        .route(
            "/v1/directs",
            post(direct_routes::create)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/directs/{id}/prompt",
            post(direct_routes::prompt)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/commands/{id}/manual",
            post(review_routes::set_session_manual),
        )
        .route(
            "/v1/tasks/{id}/discussion",
            post(review_routes::set_discussion),
        )
        .route(
            "/v1/tasks/{id}/inputs",
            get(review_routes::intent_inputs)
                .post(review_routes::submit_intent_input)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/tasks/{id}/discussion-prompt",
            post(review_routes::reopen_discussion_with_prompt)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/tasks/{id}/implementation-prompt",
            post(review_routes::restart_implementation_with_prompt)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/commands/{id}/queued-prompt",
            post(review_routes::queue_session_prompt)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/commands/{id}/steer-prompt",
            post(review_routes::steer_session_prompt),
        )
        .route(
            "/v1/commands/{id}/interrupt",
            post(review_routes::interrupt_session),
        )
        .route(
            "/v1/commands/{id}/prompt-delivery",
            post(review_routes::change_prompt_delivery),
        )
        .route(
            "/v1/commands/{id}/idle/manual-prompt",
            post(review_routes::idle_manual_session_prompt),
        )
        .route(
            "/v1/directs/{id}/idle/prompt",
            post(direct_routes::idle_prompt),
        )
        .route(
            "/v1/commands/{id}/manual-prompt",
            post(review_routes::manual_prompt)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route("/v1/directs/{id}/archive", post(direct_routes::archive))
        .route(
            "/v1/directs/{id}/defer-release",
            post(direct_routes::defer_release),
        )
        .route("/v1/directs/{id}", delete(direct_routes::delete))
        .route(
            "/v1/commands/{id}/session-options",
            get(direct_routes::session_options).put(direct_routes::set_session_options),
        )
        .route(
            "/v1/directs/{id}/finish",
            get(direct_routes::preview).post(direct_routes::finish),
        )
        .route(
            "/v1/directs/{id}/finish/intent/{source}/{mode}",
            post(direct_routes::convert)
                .layer(axum::extract::DefaultBodyLimit::max(32 * 1024 * 1024)),
        )
        .route(
            "/v1/directs/{id}/result-intent",
            get(direct_routes::result_intent),
        )
        .route(
            "/v1/projects/{id}/supervisor",
            get(supervisor_routes::read).put(supervisor_routes::configure),
        )
        .route(
            "/v1/projects/{id}/supervisor/evaluations",
            get(supervisor_routes::evaluations),
        )
        .route(
            "/v1/commands/{id}/closure",
            get(compaction_routes::closure).post(compaction_routes::close_session),
        )
        .route(
            "/v1/streams/{id}/continue",
            post(compaction_routes::continue_agent),
        )
        .route(
            "/v1/commands/{id}/compaction",
            get(compaction_routes::read).post(compaction_routes::create),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/compaction",
            get(compaction_routes::runner_read).put(compaction_routes::report),
        )
        .route("/v1/commands/{id}/archive", get(archive_routes::read))
        .route("/v1/commands/{id}/file-preview", post(file_preview::read))
        .route("/v1/runners/{runner}/file-preview", get(file_preview::poll))
        .route(
            "/v1/runners/{runner}/diagnostics",
            get(runner_diagnostics::poll),
        )
        .route(
            "/v1/runners/{runner}/diagnostics/{id}",
            post(runner_diagnostics::report),
        )
        .route(
            "/runner-diagnostics-runtime/{runner}/{command}",
            post(runner_diagnostics::agent),
        )
        .route(
            "/v1/runners/{runner}/file-preview/{id}",
            post(file_preview::report).layer(axum::extract::DefaultBodyLimit::max(
                factory_protocol::file_preview::LIMIT * 2 + 4096,
            )),
        )
        .route(
            "/v1/commands/{id}/subagents",
            get(archive_routes::subagents),
        )
        .route(
            "/v1/commands/{id}/shells/{shell}",
            get(archive_routes::shell),
        )
        .route(
            "/v1/runners/{runner}/navigation",
            post(archive_routes::navigation_inventory),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/navigation",
            axum::routing::put(archive_routes::navigation)
                .get(archive_routes::navigation_cache)
                .layer(axum::extract::DefaultBodyLimit::max(9 * 1024 * 1024)),
        )
        .route(
            "/v1/commands/{id}/subagents/{child}",
            get(archive_routes::subagent_window).layer(
                tower_http::compression::CompressionLayer::new()
                    .quality(tower_http::CompressionLevel::Fastest),
            ),
        )
        .route(
            "/v1/commands/{id}/subagent-assets/{hash}/{offset}",
            get(archive_routes::subagent_asset_chunk),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/statistics-source",
            axum::routing::put(archive_routes::statistics_source)
                .get(archive_routes::statistics_paths)
                .layer(axum::extract::DefaultBodyLimit::max(
                    factory_protocol::statistics::IMPORT_BYTES,
                )),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/subagent-scan",
            axum::routing::put(archive_routes::scan_subagent)
                .layer(axum::extract::DefaultBodyLimit::max(9 * 1024 * 1024)),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/subagent-assets",
            axum::routing::put(archive_routes::write_subagent_asset)
                .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/subagents",
            axum::routing::put(archive_routes::write_subagent)
                .layer(axum::extract::DefaultBodyLimit::max(9 * 1024 * 1024)),
        )
        .route("/v1/commands/{id}/files", get(archive_routes::files))
        .route(
            "/v1/commands/{id}/files/{hash}/{offset}",
            get(archive_routes::file_chunk),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/files",
            axum::routing::put(archive_routes::write_file)
                .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/archive",
            axum::routing::put(archive_routes::write)
                .get(archive_routes::runner_read)
                .layer::<_, std::convert::Infallible>(axum::extract::DefaultBodyLimit::max(
                    9 * 1024 * 1024,
                ))
                .layer(tower_http::decompression::RequestDecompressionLayer::new()),
        )
        .route("/v1/knowledge", post(knowledge_routes::create))
        .route("/v1/knowledge/{id}", get(knowledge_routes::read))
        .route("/v1/knowledge/{id}/retire", post(knowledge_routes::retire))
        .route("/v1/projects/{id}/knowledge", get(knowledge_routes::list))
        .route("/v1/projects/{id}/usage", get(knowledge_routes::usage))
        .route(
            "/v1/tickets/{id}/statistics",
            get(statistics_routes::intent),
        )
        .route("/v1/directs/{id}/statistics", get(statistics_routes::chat))
        .route(
            "/v1/projects/{id}/token-budget",
            get(knowledge_routes::budget).put(knowledge_routes::set_budget),
        )
        .route("/v1/projects/{id}/context", get(knowledge_routes::context))
        .route("/healthz", get(health))
        .route("/v1/health", get(health))
        .route(
            "/v1/devices",
            post(issue_device)
                .layer(axum::extract::DefaultBodyLimit::max(4096))
                .get(list_devices),
        )
        .route("/v1/devices/{id}/revoke", post(revoke))
        .route("/v1/snapshot", get(snapshot))
        .route("/v1/projects", get(scoped_projects).post(create_project))
        .route(
            "/v1/projects/{project}/chat-admin/{root}",
            get(chat_tools::admin_grant).put(chat_tools::set_admin_grant),
        )
        .route("/v1/tickets/{id}/cancel", post(desktop::cancel_intent))
        .route("/v1/commands", get(scoped_commands))
        .route(
            "/v1/commands/{id}/execution-context",
            get(scoped_command_execution_context),
        )
        .route(
            "/v1/projects/{project}/hosting-candidates/{runner}",
            get(scoped_hosting_candidates),
        )
        .route("/v1/questions", get(scoped_questions))
        .route("/v1/commands/{id}/excerpt", get(command_excerpt))
        .route(
            "/v1/runners/{runner}/commands/{command}/excerpt",
            axum::routing::put(report_excerpt)
                .layer(tower_http::decompression::RequestDecompressionLayer::new()),
        )
        .route(
            "/v1/projects/{id}",
            get(indexed_project_detail)
                .patch(update_project)
                .delete(review_routes::delete_project),
        )
        .route(
            "/v1/projects/{id}/mirror",
            axum::routing::put(set_project_mirror),
        )
        .route(
            "/v1/questions/{id}/answer",
            post(answer_question)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route("/v1/questions/{id}", get(scoped_question_detail))
        .route("/v1/questions/{id}/retry", post(retry_form_answer))
        .route("/v1/questions/details", post(scoped_question_details))
        .route(
            "/v1/runners/{runner}/commands/{command}/questions",
            post(sync_questions),
        )
        .route(
            "/v1/runners/{runner}/questions/{id}/delivery",
            post(answer_delivery),
        )
        .route("/v1/projects/{id}/profile", patch(update_profile))
        .route("/v1/commands/{id}/hosting", post(review_routes::hosted))
        .route("/v1/tickets", get(scoped_tickets).post(create_ticket))
        .route("/v1/tickets/{id}", patch(update_ticket))
        .route(
            "/v1/projects/{id}/intent-order",
            post(scheduler_routes::reorder),
        )
        .route(
            "/v1/tickets/{id}/reconcile-publication",
            post(reconcile_publication),
        )
        .route("/v1/streams", get(scoped_streams).post(create_stream))
        .route("/v1/streams/{id}/control", post(set_control))
        .route("/v1/projects/setup", post(review_routes::setup))
        .route(
            "/v1/projects/{id}/session-limit",
            post(review_routes::session_limit),
        )
        .route(
            "/v1/projects/{id}/pause",
            post(review_routes::pause_project),
        )
        .route(
            "/v1/tasks/submit",
            post(review_routes::submit_task)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/tasks/submit-with-model",
            post(model_routes::submit)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .route(
            "/v1/projects/{id}/scheduler",
            get(scheduler_routes::read).post(scheduler_routes::configure),
        )
        .route(
            "/v1/projects/{id}/dependencies",
            get(scheduler_routes::choices),
        )
        .route(
            "/v1/tickets/{id}/dependencies",
            post(scheduler_routes::dependencies),
        )
        .route(
            "/v1/runners/{runner}/runtime-cleanups",
            get(termination_routes::pending),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/input-cleanup",
            get(termination_routes::input_cleanup),
        )
        .route(
            "/v1/runners/{runner}/worktree-cleanups/check",
            post(termination_routes::worktree_cleanup),
        )
        .route(
            "/v1/tasks/{id}/input-purge",
            get(input_purge_routes::status),
        )
        .route(
            "/v1/tasks/{id}/input-purge/scope",
            axum::routing::put(input_purge_routes::scope),
        )
        .route(
            "/v1/runners/{runner}/input-purges",
            get(input_purge_routes::pending),
        )
        .route(
            "/v1/runners/{runner}/agent-session-deletions",
            get(input_purge_routes::agent_sessions),
        )
        .route(
            "/v1/runners/{runner}/agent-session-deletions/{root}",
            axum::routing::put(input_purge_routes::agent_session_report),
        )
        .route(
            "/v1/runners/{runner}/input-purges/{request}",
            axum::routing::put(input_purge_routes::report),
        )
        .route(
            "/v1/runners/{runner}/direct-discard",
            get(direct_routes::pending_discard),
        )
        .route(
            "/v1/runners/{runner}/direct-discard/{request}",
            post(direct_routes::confirm_discard),
        )
        .route("/v1/streams/{id}/handoff", post(checkpoint_routes::handoff))
        .route(
            "/v1/runners/{runner}/commands/{command}/checkpoint-bundle",
            get(checkpoint_routes::download)
                .post(checkpoint_routes::upload)
                .layer(axum::extract::DefaultBodyLimit::max(
                    CHECKPOINT_BUNDLE_LIMIT,
                )),
        )
        .route("/v1/commands/{id}/checkpoint", get(checkpoint_routes::read))
        .route(
            "/v1/runners/{runner}/commands/{command}/checkpoint-bundle/receipt",
            get(checkpoint_routes::receipt),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/checkpoint",
            get(checkpoint_routes::runner_read),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/runtime-binding",
            post(termination_routes::bind),
        )
        .route(
            "/v1/commands/{id}/termination",
            get(termination_routes::read).post(termination_routes::create),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/termination",
            get(termination_routes::runner_read).post(termination_routes::report),
        )
        .route("/v1/streams/{id}/control/retry", post(retry_control))
        .route(
            "/v1/runners/{runner}/commands/{command}/control",
            get(runner_control).post(report_control),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/observe",
            post(observe_agent),
        )
        .route("/v1/streams/{id}/commands", post(enqueue))
        .route(
            "/v1/runners/{runner}/commands/{id}/prompt-queue",
            post(work_routes::poll_session_prompt_queue),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/waiting-turn",
            post(work_routes::settle_waiting_turn),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/prompt-steering",
            post(work_routes::poll_session_prompt_steering),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/interrupt",
            post(work_routes::poll_session_interrupt),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/selection",
            post(work_routes::poll_session_selection),
        )
        .route(
            "/v1/runners/{runner}/session-interrupts",
            get(work_routes::pending_session_interrupts),
        )
        .route(
            "/v1/runners/{runner}/commands/{id}/prompt-delivery",
            post(work_routes::poll_prompt_delivery),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/project-knowledge-grant",
            post(project_knowledge_tool::issue),
        )
        .route(
            "/project-knowledge-runtime/{runner}/{command}",
            post(project_knowledge_tool::lookup).layer(axum::extract::DefaultBodyLimit::max(4096)),
        )
        .route("/v1/runners/{id}/commands", get(pending_commands))
        .route(
            "/v1/runners/{id}/draft-reset",
            get(work_routes::pending_draft_reset),
        )
        .route(
            "/v1/runners/{runner}/draft-reset/{request}",
            post(work_routes::confirm_draft_reset),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/ack",
            post(ack_command),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/result",
            post(command_result),
        )
        .route(
            "/v1/runners/{runner}/publication-recovery",
            get(work_routes::pending_publication_recoveries),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/publication-recovery",
            axum::routing::put(work_routes::publication_recovery)
                .post(work_routes::report_recovered_publication)
                .delete(work_routes::release_publication_recovery),
        )
        .route(
            "/v1/runners/{runner}/review-snapshot-recovery",
            get(work_routes::pending_review_snapshot_recoveries),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/review-snapshot-recovery",
            axum::routing::put(work_routes::claim_review_snapshot_recovery)
                .post(work_routes::report_recovered_review_snapshot),
        )
        .route("/v1/events", get(events))
        .route("/v1/events/stream", get(event_stream))
        .route("/v1/runners/register", post(register))
        .route("/v1/runners/{id}/heartbeat", post(heartbeat))
        .route("/v1/runners/{id}/presence", get(runner_presence::connect))
        .route("/v1/runners/{id}/reports", get(runner_reports::connect))
        .route(
            "/v1/runners/{id}/registrations/{registration}",
            axum::routing::delete(depart),
        )
        .route("/v1/runners/{id}/snapshot", get(runner_snapshot))
        .route(
            "/v1/runners/{id}/presence-candidates",
            get(runner_presence_candidates).layer(
                tower_http::compression::CompressionLayer::new()
                    .quality(tower_http::CompressionLevel::Fastest),
            ),
        )
        .route(
            "/v1/commands/{root}/prompt",
            post(review_routes::prompt_session)
                .layer(axum::extract::DefaultBodyLimit::max(TASK_INPUT_BODY_BYTES)),
        )
        .fallback(|| async {
            error(
                StatusCode::NOT_FOUND,
                ErrorCode::NotFound,
                "Route not found",
            )
        })
        .route(
            "/v1/factory/values",
            get(settings_values::factory_list).post(settings_values::factory_create),
        )
        .route(
            "/v1/factory/values/{key}",
            axum::routing::put(settings_values::factory_edit)
                .delete(settings_values::factory_delete),
        )
        .route(
            "/v1/projects/{id}/values",
            get(settings_values::project_list).post(settings_values::project_create),
        )
        .route(
            "/v1/projects/{id}/values/{key}",
            axum::routing::put(settings_values::project_edit)
                .delete(settings_values::project_delete),
        )
        .route(
            "/v1/runners/{runner}/commands/{command}/values-grant",
            post(settings_values::issue),
        )
        .route("/chat-runtime/{runner}/{command}", post(chat_tools::agent))
        .route(
            "/values-runtime/{runner}/{command}",
            post(settings_values::agent).layer(axum::extract::DefaultBodyLimit::max(4096)),
        )
        .layer(middleware::from_fn_with_state(state.clone(), authenticate))
        .layer(middleware::map_response(json_encoding::response))
        .layer(middleware::from_fn(crate::read_diagnostics::http))
        .with_state(state)
}

pub fn router_with_model_gateway(
    token: &str,
    store: Store,
    stopping: Arc<std::sync::atomic::AtomicBool>,
    gateway: Option<model_gateway::Gateway>,
) -> Router {
    let router = router_with_shutdown(token, store.clone(), stopping.clone());
    match gateway {
        Some(gateway) => {
            gateway.start_usage_refresh(store.clone(), stopping.clone());
            model_gateway::start_credential_cleanup(gateway.clone(), store.clone(), stopping);
            router
                .layer(axum::Extension(gateway.clone()))
                .merge(model_gateway::routes(gateway, store))
        }
        None => router,
    }
}
