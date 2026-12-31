use factory_core::{
    direct_recovery::{next_prompt, NextPrompt},
    CommandKind, CommandState, RunnerCommand,
};
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/store/directs/logic/support/imports_2.rs"
));
use factory_protocol::directs::DirectQueueWait;

/// Reserve at most eight short candidates, then the full chat ID. Both forms
/// use the stored project key; existing references are never regenerated.
pub(in crate::store) fn chat_reference<E>(
    key: &str,
    id: factory_core::CommandId,
    retries: impl Iterator<Item = factory_core::CommandId>,
    mut reserve: impl FnMut(&str) -> Result<bool, E>,
) -> Result<Option<String>, E> {
    let candidates = std::iter::once(id)
        .chain(retries.take(7))
        .map(|candidate| format!("{key}-{}", &candidate.to_string()[..6]))
        .chain(std::iter::once(format!(
            "{key}-{}",
            id.to_string().replace('-', "")
        )));
    for reference in candidates {
        if reserve(&reference)? {
            return Ok(Some(reference));
        }
    }
    Ok(None)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_chat_reference_uses_each_stored_project_key.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_chat_reference_retries_collisions_without_replacing_existing_references.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_chat_reference_full_id_fallback_is_bounded_project_scoped_and_unique.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_chat_reference_never_accepts_a_failed_reservation.rs"));

pub(in crate::store) fn validate_follow_up(with_changes: bool) -> Result<(), &'static str> {
    if with_changes {
        Err("Ein Folge-Intent übernimmt nur den Auftragstext, keinen Git-Snapshot aus dem Chat.")
    } else {
        Ok(())
    }
}

pub(in crate::store) fn chat_workspace(
    project: &factory_core::Project,
) -> factory_core::WorkspaceSpec {
    // Only project identity crosses the wire. Storage layout belongs to the Runner.
    factory_core::WorkspaceSpec {
        project_id: project.id,
        branch: factory_protocol::directs::CHECKOUT_WORKSPACE.into(),
        base_branch: project.base_branch.clone(),
        checkpoint: None,
        target_git: None,
        setup: None,
    }
}

pub(in crate::store) fn chat_can_continue(
    previous: &RunnerCommand,
    current: &factory_core::WorkspaceSpec,
) -> bool {
    factory_protocol::directs::is_chat(previous)
        && factory_protocol::directs::uses_checkout(previous)
        && previous.workspace_spec.as_ref().is_some_and(|prior| {
            prior.project_id == current.project_id
                // Personal-checkout sessions cannot be moved into Runner storage.
                // Keep their files and native history; start a new session instead.
                && prior.setup.as_ref().is_none_or(|setup| setup.repository_path.is_empty())
        })
}

pub(in crate::store) fn predecessor_after_unsent_turn(
    command: &RunnerCommand,
    cancelled_without_session: bool,
) -> Option<factory_core::CommandId> {
    if cancelled_without_session || factory_protocol::directs::unsent_chat_turn(command) {
        command
            .agent_spec
            .as_ref()
            .and_then(|spec| spec.continuation.as_ref())
            .map(|c| c.previous_command_id)
    } else {
        Some(command.id)
    }
}

pub(in crate::store) fn next_turn(
    kind: CommandKind,
    state: CommandState,
    retry: bool,
    publication: bool,
    engineer_main_without_session: bool,
) -> NextPrompt {
    // Historical first prompts may still wait behind a failed/finished Factory
    // preparation. Consume their saved input directly; another preparation
    // would retain the obsolete worktree dependency after upgrading.
    if engineer_main_without_session
        && kind == CommandKind::PrepareWorkspace
        && matches!(state, CommandState::Succeeded | CommandState::Failed)
    {
        NextPrompt::StartFirst
    } else {
        next_prompt(kind, state, retry, publication)
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_engineer_pending_first_prompt_recovers_from_retired_workspace_preparation.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_queued_chat_prompts_skip_only_cancelled_predecessors_without_a_session.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_chat_retries_after_directory_failure_without_continuing_a_missing_session.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_chat_continues_only_in_the_current_project_checkout.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_chat_uses_existing_checkout_without_git_artifacts_or_harness_writes.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_chat_ignores_all_personal_paths_on_windows_and_linux.rs"));

pub(in crate::store) fn turn_prompt(user_prompt: String) -> (String, Option<String>) {
    if user_prompt.is_empty() {
        (
            factory_core::embedded_prompt!("shared/direct-attachments.md").into(),
            Some(user_prompt),
        )
    } else {
        (user_prompt, None)
    }
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_engineer_turn_prompt_has_no_factory_wrapper.rs"));

pub(in crate::store) fn queue_wait(
    paused: bool,
    queued: bool,
    publication: bool,
    terminal: bool,
    error: Option<String>,
) -> Option<DirectQueueWait> {
    if paused && queued {
        return Some(DirectQueueWait::Paused);
    }
    if !terminal || publication || queued {
        if let Some(error) = error {
            return Some(DirectQueueWait::Retry(error));
        }
    }
    if publication || queued && terminal {
        return Some(if publication {
            DirectQueueWait::Publication
        } else {
            DirectQueueWait::Admission
        });
    }
    if queued {
        return Some(DirectQueueWait::CurrentTurn);
    }
    None
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_direct_queue_wait_reports_the_actual_gate_not_idle.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_direct_queue_only_admits_after_the_current_turn.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_engineer_fifo_retries_capture_without_replaying_prompts.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/directs/logic/support/stateless_direct_terminal_stream_reconciliation_preserves_active_turns_and_ownership.rs"));
