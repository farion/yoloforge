//! Keep registry reads synchronous after authentication. Only owned values cross into workers.
use super::*;

impl Entry {
    pub(crate) fn supports(&self, capability: &str) -> bool {
        self.input
            .capabilities
            .iter()
            .any(|value| value == capability)
    }
}

pub(crate) async fn runner_access<'a>(
    app: &'a App,
    id: RunnerId,
    headers: &HeaderMap,
) -> Result<tokio::sync::RwLockReadGuard<'a, Registry>, Box<Response>> {
    // Liveness and work readiness do not change authentication. A closed
    // presence stream does not revoke the current registration: acknowledgements,
    // result delivery and background consumers must survive its reconnection.
    current_runner_registration(&app.registry, id, headers).await
}

/// Only replacement, explicit departure or a missing registration invalidates
/// this identity. The scheduler and runner lease gate admission independently.
pub(crate) async fn current_runner_registration<'a>(
    registry: &'a tokio::sync::RwLock<Registry>,
    id: RunnerId,
    headers: &HeaderMap,
) -> Result<tokio::sync::RwLockReadGuard<'a, Registry>, Box<Response>> {
    let registration = headers
        .get(RUNNER_HEADER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<RegistrationId>().ok());
    let guard = registry.read().await;
    let Some(entry) = guard.entries.get(&id) else {
        return Err(Box::new(error(
            StatusCode::CONFLICT,
            ErrorCode::RegistrationExpired,
            "Runner must register",
        )));
    };
    if registration != Some(entry.registration) || entry.departed {
        return Err(Box::new(error(
            StatusCode::CONFLICT,
            ErrorCode::RegistrationExpired,
            "Current runner registration required",
        )));
    }
    Ok(guard)
}

pub(crate) async fn runner_db_call<T, F>(
    registry: &RwLock<Registry>,
    runner: RunnerId,
    headers: &HeaderMap,
    request: RequestId,
    change: F,
) -> Response
where
    T: serde::Serialize + Send + 'static,
    F: FnOnce() -> Result<T, StoreError> + Send + 'static,
{
    if let Err(response) = current_runner_registration(registry, runner, headers).await {
        return *response;
    }
    db_call(request, change).await
}

pub(crate) async fn require_runner_capability<'a>(
    registry: &'a RwLock<Registry>,
    runner: RunnerId,
    headers: &HeaderMap,
    capability: &str,
    message: &str,
) -> Result<tokio::sync::RwLockReadGuard<'a, Registry>, Response> {
    let guard = current_runner_registration(registry, runner, headers)
        .await
        .map_err(|error| *error)?;
    if !guard.entries[&runner].supports(capability) {
        return Err(error(
            StatusCode::CONFLICT,
            ErrorCode::WorkConflict,
            message,
        ));
    }
    Ok(guard)
}

/// Capability snapshot shared by delivery and acknowledgment.
pub(super) struct CommandSupport {
    pub(super) location: RunnerLocation,
    pub(super) setup: bool,
    pub(super) checkpoints: bool,
    pub(super) lifecycle: bool,
    pub(super) context_planning: bool,
    pub(super) files: bool,
    pub(super) repo_skills: bool,
    pub(super) factory_skills: bool,
    pub(super) target_git: bool,
    pub(super) directs: bool,
    pub(super) merger: bool,
    pub(super) merger_recovery: bool,
    reviewed_merger_supported: bool,
    pub(super) intent_recovery: bool,
    pub(super) reviewed_publication: bool,
}
impl From<&Entry> for CommandSupport {
    fn from(entry: &Entry) -> Self {
        Self {
            location: entry.input.location,
            setup: entry.supports(PROJECT_SETUP_CAPABILITY),
            checkpoints: entry.supports(CHECKPOINT_CAPABILITY),
            lifecycle: entry.supports(SESSION_LIFECYCLE_CAPABILITY),
            context_planning: entry.supports(CONTEXT_PLANNING_CAPABILITY),
            files: entry.supports(TASK_FILES_CAPABILITY),
            repo_skills: entry.supports(REPO_SKILLS_CAPABILITY),
            factory_skills: entry.supports(skills::FACTORY_SKILLS_CAPABILITY),
            target_git: entry.supports(TARGET_GIT_CAPABILITY),
            directs: entry.supports(factory_protocol::directs::CAPABILITY),
            merger: entry.supports(MERGER_CAPABILITY),
            merger_recovery: entry.supports(MERGER_RECOVERY_CAPABILITY),
            reviewed_merger_supported: entry.supports(REVIEWED_MERGER_CAPABILITY),
            intent_recovery: entry.supports(INTENT_RECOVERY_CAPABILITY),
            reviewed_publication: entry.supports(REVIEWED_PUBLICATION_CAPABILITY),
        }
    }
}

impl CommandSupport {
    pub(super) fn allows_merger_source(&self, command: &RunnerCommand) -> bool {
        self.reviewed_merger_supported
            || (!reviewed_merger(command) && direct_merge_source(command).is_none())
    }
}
