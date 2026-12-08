//! A chosen runner's agent backend must serve every model of the intent (docs/agent-backends.md §9.8).
//! Without this check a mismatch keeps the intent waiting while its title request fails over and over.
use super::*;
use factory_protocol::models::{KeyModelProvider, ModelSelection, CLAUDE_CODE_ACCESS};

fn anthropic(access: &str) -> bool {
    access == CLAUDE_CODE_ACCESS || KeyModelProvider::from_access_id(access) == Some(KeyModelProvider::Anthropic)
}

fn mismatch(claude_runner: bool, models: &[ModelSelection]) -> Option<&'static str> {
    if claude_runner && models.iter().any(|m| !anthropic(&m.access_id)) {
        return Some("Der gewählte Runner nutzt Claude Code und kann nur Claude-Modelle ausführen. Für alle Rollen Claude-Modelle wählen oder einen anderen Runner zuweisen.");
    }
    (!claude_runner && models.iter().any(|m| m.access_id == CLAUDE_CODE_ACCESS)).then_some(
        "Modelle aus „Claude Code (Abo)“ brauchen einen Runner mit Claude-Code-Backend. Einen solchen Runner zuweisen oder andere Modelle wählen.")
}

/// Only a chosen (or kept), currently registered runner is checked; Auto, offline runners and drafts are left alone.
/// `implementer` follows `for_task`: None keeps the saved override, Some(None) is the project default.
pub(crate) async fn reject_mismatch(app: &App, submission: &SubmitTask, implementer: Option<Option<ModelSelection>>) -> Option<Response> {
    if submission.draft {
        return None;
    }
    let store = app.store.clone();
    let runner = match (submission.runner_selection, submission.task.id) {
        (Some(selection), _) => selection.runner_id?,
        (None, Some(id)) => match tokio::task::spawn_blocking(move || store.requested_runner(id)).await {
            Ok(Ok(runner)) => runner?,
            failed => { eprintln!("Runner/model check skipped, saved runner unavailable: {failed:?}"); return None; }
        },
        (None, None) => return None,
    };
    let claude_runner = app.registry.read().await.entries.get(&runner)?.input.capabilities.iter()
        .any(|c| c == AGENT_BACKEND_CLAUDE_CODE_CAPABILITY);
    let (store, project, task) = (app.store.clone(), submission.task.project_id, submission.task.id);
    let models = match tokio::task::spawn_blocking(move || store.intent_models(project, task, implementer)).await {
        Ok(Ok(models)) => models,
        failed => { eprintln!("Runner/model check skipped, models unavailable: {failed:?}"); return None; }
    };
    mismatch(claude_runner, &models).map(|message| error(StatusCode::BAD_REQUEST, ErrorCode::InvalidRequest, message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runner_backend_and_models_must_match() {
        let model = |access: &str| ModelSelection { access_id: access.into(), model_id: "m".into() };
        let anthropic_key = KeyModelProvider::Anthropic.new_access_id();
        assert!(mismatch(true, &[model(CLAUDE_CODE_ACCESS), model(&anthropic_key)]).is_none());
        assert!(mismatch(true, &[model(CLAUDE_CODE_ACCESS), model("opencode")]).is_some());
        assert!(mismatch(false, &[model("opencode"), model(&anthropic_key)]).is_none());
        assert!(mismatch(false, &[model("opencode"), model(CLAUDE_CODE_ACCESS)]).is_some());
    }
}
