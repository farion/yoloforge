//! Command inbox reception and transport negotiation.
use super::*;

#[derive(serde::Deserialize)]
pub(crate) struct PollQuery {
    #[serde(default)]
    wait_seconds: u8,
    #[serde(default)]
    known: String,
    #[serde(default)]
    after_revision: Option<u64>,
}

fn known_commands(raw: &str) -> Option<std::collections::BTreeSet<CommandId>> {
    raw.split(',')
        .filter(|id| !id.is_empty())
        .map(str::parse::<CommandId>)
        .collect::<Result<_, _>>()
        .ok()
}

fn validate_poll(query: &PollQuery) -> Result<std::collections::BTreeSet<CommandId>, Response> {
    let Some(known) = known_commands(&query.known) else {
        return Err(error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Invalid command IDs",
        ));
    };
    if query.wait_seconds > 20 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Long poll limited to 20 seconds",
        ));
    }
    Ok(known)
}

fn command_snapshot(
    cached: &crate::work_wakeup::RevisionRead<Vec<RunnerCommand>>,
    revision: u64,
    active: bool,
    read: impl FnOnce() -> Result<Vec<RunnerCommand>, StoreError>,
) -> Result<(Vec<RunnerCommand>, u64), StoreError> {
    if !active {
        return Err(StoreError::NotFound);
    }
    cached
        .read(revision, read)
        .map(|commands| (commands, revision))
}

fn inbox_ready(
    commands: &[RunnerCommand],
    known: &std::collections::BTreeSet<CommandId>,
    revision: u64,
    baseline: u64,
    legacy_woken: bool,
) -> bool {
    commands.iter().any(|command| !known.contains(&command.id))
        || commands.len() != known.len()
        || baseline != revision
        || (legacy_woken && (!commands.is_empty() || !known.is_empty()))
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/work_routes/support/stateless_runner_can_return_its_complete_active_inbox_as_known_commands.rs"));

pub(crate) async fn pending_commands(
    State(app): State<App>,
    Path(id): Path<RunnerId>,
    axum::Extension(principal): axum::Extension<Principal>,
    Query(query): Query<PollQuery>,
    headers: HeaderMap,
) -> Response {
    let streaming = crate::runner_queue::streaming(&headers, query.wait_seconds);
    if streaming {
        let revision = app.store.command_work_revision(id);
        let mut query = query;
        query.after_revision.get_or_insert(revision);
        let scoped = headers
            .get("x-factory-command-scope")
            .is_some_and(|value| value == "1");
        let after = query.after_revision;
        let store = app.store.clone();
        let receive = receive_commands(app, id, principal, query, headers, true);
        let mut response = if scoped {
            let mut response = crate::runner_queue::stream(async move {
                let (commands, revision) = receive.await?;
                let changed = after
                    .and_then(|after| store.0.work_wakeups.changed_commands(id, after, revision))
                    .map(|ids| {
                        let ids = ids.into_iter().collect::<std::collections::BTreeSet<_>>();
                        commands
                            .iter()
                            .filter(|c| ids.contains(&c.id) || ids.contains(&c.session_root()))
                            .map(|c| c.id)
                            .collect::<Vec<_>>()
                    });
                Ok((commands, revision, changed))
            });
            response.headers_mut().insert(
                "x-factory-command-scope",
                axum::http::HeaderValue::from_static("1"),
            );
            response
        } else {
            crate::runner_queue::stream(receive)
        };
        response.headers_mut().insert(
            "x-factory-command-wakeup",
            axum::http::HeaderValue::from_static("1"),
        );
        response.headers_mut().insert(
            "x-factory-command-revision",
            revision.to_string().parse().expect("numeric revision"),
        );
        return response;
    }
    match receive_commands(app, id, principal, query, headers, false).await {
        Ok((commands, revision)) => (
            [
                ("x-factory-command-wakeup", "1".to_owned()),
                ("x-factory-command-revision", revision.to_string()),
            ],
            Json(commands),
        )
            .into_response(),
        Err(response) => response,
    }
}

async fn receive_commands(
    app: App,
    id: RunnerId,
    principal: Principal,
    query: PollQuery,
    headers: HeaderMap,
    streaming: bool,
) -> Result<(Vec<RunnerCommand>, u64), Response> {
    let known = validate_poll(&query)?;
    let deadline = tokio::time::Instant::now()
        + std::time::Duration::from_secs(if streaming {
            3600
        } else {
            query.wait_seconds as u64
        });
    let channel = app.store.command_wakeup(id);
    let baseline = query
        .after_revision
        .unwrap_or_else(|| app.store.command_work_revision(id));
    let access = app.store.0.work_wakeups.background("auth");
    let cached = std::sync::Arc::new(crate::work_wakeup::RevisionRead::default());
    crate::work_wakeup::receive_scheduled_with_events(
        &channel,
        Some(&access),
        deadline,
        |_| {
            let cached = cached.clone();
            async {
                // Never attach a revision published after this MVCC read to older data.
                let revision = app.store.command_work_revision(id);
                if app.stopping.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err(error(
                        StatusCode::SERVICE_UNAVAILABLE,
                        ErrorCode::Internal,
                        "Server stopping",
                    ));
                }
                let guard = match runner_access(&app, id, &headers).await {
                    Ok(g) => g,
                    Err(e) => return Err(*e),
                };
                let store = app.store.clone();
                let identity = principal.clone();
                let support = CommandSupport::from(&guard.entries[&id]);
                drop(guard);
                let result = tokio::task::spawn_blocking(move || {
                    command_snapshot(&cached, revision, identity.active(&store), || {
                        store.pending_with_direct_support(id, support.directs)
                    })
                    .map(|(mut commands, revision)| {
                        commands.retain(|command| support.accepts(command));
                        (commands, revision)
                    })
                })
                .await;
                match result {
                    Ok(Ok(snapshot)) => Ok((snapshot, None)),
                    _ => Err(error(
                        StatusCode::UNAUTHORIZED,
                        ErrorCode::Unauthorized,
                        "Runner credential unavailable",
                    )),
                }
            }
        },
        |(commands, revision), woken| {
            inbox_ready(
                commands,
                &known,
                *revision,
                baseline,
                woken && query.after_revision.is_none(),
            )
        },
    )
    .await
}

impl CommandSupport {
    fn accepts(&self, command: &RunnerCommand) -> bool {
        let agent = command.agent_spec.as_ref();
        runner_can_use_model(self.location, command)
            && agent.is_none_or(|s| s.role != APPROVED_PUBLICATION_ROLE)
            && !matches!(
                command.kind,
                CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview
            )
            && (self.merger || agent.is_none_or(|s| s.role != MERGER_ROLE))
            && (self.merger_recovery || !is_merger_recovery(command))
            && self.allows_merger_source(command)
            && (self.intent_recovery || !is_intent_recovery(command))
            && (self.reviewed_publication || !requires_reviewed_publication(command))
            && (self.files || agent.is_none_or(|s| s.files.is_empty()))
            && (self.repo_skills || agent.is_none_or(|s| s.repo_skills.is_none()))
            && (self.factory_skills || agent.is_none_or(|s| s.factory_skills.is_empty()))
            && (self.setup
                || command
                    .workspace_spec
                    .as_ref()
                    .is_none_or(|s| s.setup.is_none()))
            && (self.lifecycle || !command.requires_session_lifecycle())
            && (self.context_planning || agent.is_none_or(|s| s.profile.context_planning.is_none()))
            && (self.checkpoints || !command.requires_checkpoint())
            && (self.target_git || !command.requires_target_git())
    }
}
