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
    raw.split(',').filter(|id| !id.is_empty()).map(str::parse::<CommandId>)
        .collect::<Result<_, _>>().ok()
}

fn inbox_ready(commands:&[RunnerCommand],known:&std::collections::BTreeSet<CommandId>,
    revision:u64,baseline:u64,legacy_woken:bool)->bool {
    commands.iter().any(|command|!known.contains(&command.id))
        || commands.len()!=known.len()
        || baseline!=revision || (legacy_woken && (!commands.is_empty() || !known.is_empty()))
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
    let streaming=crate::runner_queue::streaming(&headers,query.wait_seconds);
    if streaming {
        let revision=app.store.command_work_revision(id);
        let mut query=query;
        query.after_revision.get_or_insert(revision);
        let scoped=headers.get("x-factory-command-scope").is_some_and(|value|value=="1");
        let after=query.after_revision;
        let store=app.store.clone();
        let receive=receive_commands(app,id,principal,query,headers,true);
        let mut response=if scoped {
            let mut response=crate::runner_queue::stream(async move {
                let (commands,revision)=receive.await?;
                let changed=after.and_then(|after|store.0.work_wakeups.changed_commands(id,after,revision))
                    .map(|ids|{
                        let ids=ids.into_iter().collect::<std::collections::BTreeSet<_>>();
                        commands.iter().filter(|c|ids.contains(&c.id) || ids.contains(&c.session_root()))
                            .map(|c|c.id).collect::<Vec<_>>()
                    });
                Ok((commands,revision,changed))
            });
            response.headers_mut().insert("x-factory-command-scope",axum::http::HeaderValue::from_static("1"));
            response
        } else {crate::runner_queue::stream(receive)};
        response.headers_mut().insert("x-factory-command-wakeup",axum::http::HeaderValue::from_static("1"));
        response.headers_mut().insert("x-factory-command-revision",revision.to_string().parse().expect("numeric revision"));
        return response;
    }
    match receive_commands(app,id,principal,query,headers,false).await {
        Ok((commands,revision))=>([
            ("x-factory-command-wakeup","1".to_owned()),
            ("x-factory-command-revision",revision.to_string()),
        ],Json(commands)).into_response(),
        Err(response)=>response,
    }
}

async fn receive_commands(app:App,id:RunnerId,principal:Principal,query:PollQuery,headers:HeaderMap,
    streaming:bool)->Result<(Vec<RunnerCommand>,u64),Response> {
    let Some(known) = known_commands(&query.known) else {
        return Err(error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, "Invalid command IDs"));
    };
    if query.wait_seconds > 20 {
        return Err(error(
            StatusCode::BAD_REQUEST,
            ErrorCode::InvalidRequest,
            "Long poll limited to 20 seconds",
        ));
    }
    let deadline =
        tokio::time::Instant::now() + std::time::Duration::from_secs(if streaming {3600} else {query.wait_seconds as u64});
    let channel = app.store.command_wakeup(id);
    let baseline=query.after_revision.unwrap_or_else(||app.store.command_work_revision(id));
    let access=app.store.0.work_wakeups.background("auth");
    let cached=std::sync::Arc::new(crate::work_wakeup::RevisionRead::default());
    crate::work_wakeup::receive_scheduled_with_events(&channel,Some(&access), deadline, |_| {
        let cached=cached.clone();
        async {
        // Never attach a revision published after this MVCC read to older data.
        let revision=app.store.command_work_revision(id);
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
        let setup = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == PROJECT_SETUP_CAPABILITY);
        let reviews = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == REVIEW_CAPABILITY);
        let checkpoints = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == CHECKPOINT_CAPABILITY);
        let lifecycle = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == SESSION_LIFECYCLE_CAPABILITY);
        let context_planning = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == CONTEXT_PLANNING_CAPABILITY);
        let files = guard.entries[&id]
            .input
            .capabilities
            .iter()
            .any(|c| c == TASK_FILES_CAPABILITY);
        let repo_skills = guard.entries[&id].input.capabilities.iter().any(|c| c == REPO_SKILLS_CAPABILITY);
        let factory_skills = guard.entries[&id].input.capabilities.iter().any(|c| c == skills::FACTORY_SKILLS_CAPABILITY);
        let target_git = guard.entries[&id].input.capabilities.iter().any(|c| c == TARGET_GIT_CAPABILITY);
        let directs = guard.entries[&id].input.capabilities.iter().any(|c| c == factory_protocol::directs::CAPABILITY);
        let merger = guard.entries[&id].input.capabilities.iter().any(|c| c == MERGER_CAPABILITY);
        let merger_recovery = guard.entries[&id].input.capabilities.iter().any(|c| c == MERGER_RECOVERY_CAPABILITY);
        let reviewed_merger_supported = guard.entries[&id].input.capabilities.iter().any(|c| c == REVIEWED_MERGER_CAPABILITY);
        let intent_recovery = guard.entries[&id].input.capabilities.iter().any(|c| c == INTENT_RECOVERY_CAPABILITY);
        let reviewed_publication = guard.entries[&id].input.capabilities.iter().any(|c| c == REVIEWED_PUBLICATION_CAPABILITY);
        let location = guard.entries[&id].input.location;
        drop(guard);
        let result = tokio::task::spawn_blocking(move || {
            if !identity.active(&store) {
                return Err(StoreError::NotFound);
            }
            cached.read(revision,||store.pending_with_direct_support(id, directs)).map(|mut commands| {
                commands.retain(|c| runner_can_use_model(location, c));
                commands.retain(|c| c.agent_spec.as_ref().is_none_or(|s| s.role != APPROVED_PUBLICATION_ROLE)
                    && !matches!(c.kind, CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview));
                commands.retain(|c| merger || c.agent_spec.as_ref().is_none_or(|s| s.role != MERGER_ROLE));
                commands.retain(|c| merger_recovery || !is_merger_recovery(c));
                commands.retain(|c| reviewed_merger_supported
                    || (!reviewed_merger(c) && direct_merge_source(c).is_none()));
                commands.retain(|c| intent_recovery || !is_intent_recovery(c));
                commands.retain(|c| reviewed_publication || !requires_reviewed_publication(c));
                commands
                    .retain(|c| files || c.agent_spec.as_ref().is_none_or(|s| s.files.is_empty()));
                commands.retain(|c| repo_skills || c.agent_spec.as_ref().is_none_or(|s| s.repo_skills.is_none()));
                commands.retain(|c| factory_skills || c.agent_spec.as_ref().is_none_or(|s| s.factory_skills.is_empty()));
                commands.retain(|c| {
                    setup || c.workspace_spec.as_ref().is_none_or(|s| s.setup.is_none())
                });
                commands.retain(|c| lifecycle || !c.requires_session_lifecycle());
                commands.retain(|c| {
                    context_planning
                        || c.agent_spec
                            .as_ref()
                            .is_none_or(|s| s.profile.context_planning.is_none())
                });
                commands.retain(|c| checkpoints || !c.requires_checkpoint());
                commands.retain(|c| target_git || !c.requires_target_git());
                commands.retain(|c| {
                    reviews
                        || !matches!(
                            c.kind,
                            CommandKind::ReviewCheckpoint | CommandKind::IntegrateReview
                        )
                });
                commands
            })
        })
        .await;
        match result {
            Ok(Ok(commands)) => Ok(((commands,revision),None)),
            _ => Err(error(
                    StatusCode::UNAUTHORIZED,
                    ErrorCode::Unauthorized,
                    "Runner credential unavailable",
                )),
        }
    }}, |(commands,revision),woken|inbox_ready(commands,&known,*revision,baseline,
        woken && query.after_revision.is_none())).await
}
