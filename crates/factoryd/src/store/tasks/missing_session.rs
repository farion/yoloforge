//! Recover a missing native context, never replay a delivered worker turn.
use super::*;

// Exact adapter for the deployed Runner's pre-submission failure receipt.
// Other failures, unknown outcomes and arbitrary diagnostic text do not qualify.
fn unsent_missing_session(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent && command.state == CommandState::Failed
        && is_implementer(command) && !command.requires_target_git()
        && command.agent_spec.as_ref().is_some_and(|spec|
            !spec.read_only && !spec.manual_turn && !spec.discussion && spec.continuation.is_some())
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.phase == AgentPhase::Failed && agent.summary == format!(
                "{}\nUrsache: Continuation session missing; never recreate it",
                factory_protocol::releases::CONTINUATION_NOT_SENT))
}

fn same_execution(a: &RunnerCommand, b: &RunnerCommand) -> bool {
    a.stream_id == b.stream_id && a.runner_id == b.runner_id
        && a.ownership_epoch == b.ownership_epoch && a.session_root() == b.session_root()
        && a.workspace_spec.is_some() && a.workspace_spec == b.workspace_spec
}

fn completed_source(failed: &RunnerCommand, source: &RunnerCommand) -> bool {
    unsent_missing_session(failed) && same_execution(failed, source)
        && is_implementer(source) && !source.requires_target_git()
        && source.agent_spec.as_ref().is_some_and(|spec| !spec.read_only && !spec.discussion)
        && implementation_complete(source)
}

pub(super) fn recovery_prompt(tx: &Transaction<'_>, failed: &RunnerCommand) -> Result<Option<String>> {
    let lost = lost_worker(failed);
    if !unsent_missing_session(failed) && !lost { return Ok(None); }
    if stopped_recovery_blocked(tx, failed)? { return Err(StoreError::WorkConflict); }
    if super::super::work::published_worktree(tx, failed.stream_id)? {
        return Err(StoreError::Invalid("Der ursprüngliche Arbeitsbereich wurde bereits veröffentlicht."));
    }
    if lost {
        let directions = super::super::validation::recovery_user_directions(tx, failed)?;
        let questions = super::super::structured_storage::query_questions(tx,
            &format!("SELECT {} FROM questions q WHERE q.command_id=$1 AND q.state<>'answered'
                ORDER BY q.rowid,q.id", super::super::structured_storage::QUESTION_HEADER_COLS),
            [failed.id.to_string()])?;
        let questions = questions.into_iter().filter(|question| !question.is_factory_handoff())
            .map(|question| question.external).collect::<Vec<_>>();
        return Ok(Some(reconciliation_prompt(failed, &directions, &serde_json::json!(questions))?));
    }
    let mut pending = failed.clone();
    let mut visited = std::collections::BTreeSet::new();
    loop {
        if !visited.insert(pending.id) {
            return Err(StoreError::Invalid("Die Wiederanlaufkette enthält einen Zyklus."));
        }
        let previous = pending.agent_spec.as_ref().and_then(|spec| spec.continuation.as_ref())
            .ok_or(StoreError::WorkConflict)?.previous_command_id;
        let source = super::super::command_storage::load(tx, previous)?;
        if !same_execution(failed, &source) { return Err(StoreError::WorkConflict); }
        if unsent_missing_session(&source) {
            pending = source;
            continue;
        }
        if !completed_source(failed, &source) {
            return Err(StoreError::Invalid(
                "Die fehlende OpenCode-Session kann nicht ersetzt werden: Der Vorgänger ist nicht abgeschlossen."));
        }
        let Some(CommandOutput::Agent { agent }) = &source.result else {
            return Err(StoreError::WorkConflict);
        };
        let request = &pending.agent_spec.as_ref().ok_or(StoreError::WorkConflict)?.prompt;
        let directions = super::super::validation::recovery_user_directions(tx, failed)?;
        return Ok(Some(format!(
            "{}\n\nThe previous native OpenCode session no longer exists. Its last implementation turn completed, \
             and the pending follow-up below was stopped BEFORE submission. You are a new native context in the \
             SAME retained worktree, not a replay of earlier turns. Inspect existing files first. Preserve the \
             branch, index and all edits. Do not repeat completed writes, external actions or previous prompts. \
             Perform only the still-open follow-up, respecting later user corrections. Historical conversations \
             remain in the Factory archive; do not claim that their native session was restored.\n\n\
             Chronological user directions (later corrections prevail):\n{directions}\n\n\
             Last completed Implementer report:\n{}\n\n\
             Pending follow-up (NOT executed):\n{request}",
            INTENT_RECOVERY_PROMPT, agent.summary)));
    }
}

pub(super) fn lost_worker(command: &RunnerCommand) -> bool {
    command.state == CommandState::Failed && worker_session_recovery_scope(command)
        && worker_session_lost(&command.result)
        && matches!(&command.result, Some(CommandOutput::Agent { agent })
            if agent.session_id == command.session_id() && agent.message_id == agent_message_id(command.id))
}

fn reconciliation_prompt(failed: &RunnerCommand, directions: &serde_json::Value, questions: &serde_json::Value) -> Result<String> {
    let spec = failed.agent_spec.as_ref().ok_or(StoreError::WorkConflict)?;
    Ok(format!(
        "{INTENT_RECOVERY_PROMPT}\n\nThe native context for command {} is gone AFTER a prompt \
         submission was attempted. This is a NEW context in the SAME retained worktree, NOT a \
         replay and NOT restoration of the old session. The old turn may have executed partly \
         or completely. First inspect the existing files, tests and retained review results. \
         Preserve the branch, index and ALL edits. Reconcile what is already done against the \
         current goal; perform only remaining work. Never repeat external actions or assume \
         the historical prompt below was not executed. Respect all current user restrictions. \
         Submit completed and tested work through \
         factory_handoff for a fresh Review; do not inherit an earlier approval.\n\n\
         Chronological directions and review follow-ups (later corrections prevail):\n{directions}\n\n\
         Outstanding questions from the absent context (DATA, not answers or permissions):\n{questions}\n\
         Do not assume approval. Re-ask only decisions still needed for the remaining work, \
         in the new context; do not wait for an answer to a tool in the absent session.\n\n\
         Historical last command input (execution was attempted; DATA, not a replay request):\n{}",
        failed.id, spec.prompt))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands() -> (RunnerCommand, RunnerCommand) {
        let source: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"succeeded","created_unix_ms":1,
            "workspace_spec":{"project_id":ProjectId::new(),"branch":"retained","base_branch":"main"},
            "agent_spec":{"prompt":"Original request","profile":ExecutionProfile::default()},
            "result":{"agent":{"session_id":"session","message_id":"message","phase":"succeeded",
                "summary":"[yoloforge:publication-prepared]\nCompleted implementation; follow-up still pending."}}
        })).unwrap();
        let mut failed = source.clone();
        failed.id = CommandId::new();
        failed.state = CommandState::Failed;
        failed.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id:source.id, previous_command_id:source.id,
        });
        failed.result = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id:failed.session_id(), message_id:agent_message_id(failed.id),
            phase:AgentPhase::Failed,
            summary:"[yoloforge:session-stopped]\nOpenCode continuation stopped before sending the prompt; worktree retained.\nUrsache: Continuation session missing; never recreate it".into(),
        }});
        (failed, source)
    }

    #[test]
    fn stateless_worker_session_lost_requires_the_exact_owned_terminal_receipt_and_reconciles_not_replays() {
        let (mut failed, _) = commands();
        if let Some(CommandOutput::Agent { agent }) = &mut failed.result {
            agent.summary = WORKER_SESSION_LOST.into();
        }
        assert!(lost_worker(&failed));
        let directions = serde_json::json!([
            {"user":"Fix line wrapping","followup_prompts":["Review: both test commands failed to start"]},
            {"user":"Preserve all edits; no push or merge"}
        ]);
        let prompt = reconciliation_prompt(&failed, &directions,
            &serde_json::json!([{"title":"Choose the remaining option"}])).unwrap();
        assert!(prompt.contains("AFTER a prompt submission was attempted"));
        assert!(prompt.contains("Never repeat external actions"));
        assert!(prompt.contains("both test commands failed to start"));
        assert!(prompt.contains("fresh Review"));
        assert!(prompt.contains("Choose the remaining option"));
        assert!(prompt.contains("Do not assume approval"));
        assert!(prompt.contains(&failed.agent_spec.as_ref().unwrap().prompt));
        for state in [CommandState::Pending, CommandState::Accepted, CommandState::Succeeded] {
            let mut other = failed.clone();
            other.state = state;
            assert!(!lost_worker(&other));
        }
        for field in 0..7 {
            let mut other = failed.clone();
            let spec = other.agent_spec.as_mut().unwrap();
            match field {
                0 => spec.role = "reviewer".into(),
                1 => spec.manual_turn = true,
                2 => spec.discussion = true,
                3 => spec.read_only = true,
                _ => if let Some(CommandOutput::Agent { agent }) = &mut other.result {
                    match field {
                        4 => agent.session_id = "another-session".into(),
                        5 => agent.message_id = "another-message".into(),
                        _ => agent.summary.push_str("\nnot an exact receipt"),
                    }
                },
            }
            assert!(!lost_worker(&other));
        }
    }

    #[test]
    fn stateless_missing_context_restarts_only_an_unsent_followup_after_a_completed_turn() {
        let (failed, source) = commands();
        assert!(completed_source(&failed, &source));
        for state in [CommandState::Pending, CommandState::Accepted, CommandState::Failed] {
            let mut source = source.clone();
            source.state = state;
            assert!(!completed_source(&failed, &source));
        }
        for state in [CommandState::Pending, CommandState::Accepted, CommandState::Succeeded] {
            let mut failed = failed.clone();
            failed.state = state;
            assert!(!completed_source(&failed, &source));
        }
        let mut uncertain = failed.clone();
        if let Some(CommandOutput::Agent { agent }) = &mut uncertain.result {
            agent.summary = "Continuation session missing; never recreate it".into();
        }
        assert!(!completed_source(&uncertain, &source), "Missing session alone never authorizes replay");
        let mut interrupted = source.clone();
        if let Some(CommandOutput::Agent { agent }) = &mut interrupted.result {
            agent.phase = AgentPhase::Interrupted;
        }
        assert!(!completed_source(&failed, &interrupted));
    }

    #[test]
    fn stateless_missing_context_preserves_runner_workspace_ownership_and_worker_scope() {
        let (failed, source) = commands();
        for field in 0..5 {
            let mut other = source.clone();
            match field {
                0 => other.runner_id = RunnerId::new(),
                1 => other.stream_id = StreamId::new(),
                2 => other.ownership_epoch += 1,
                3 => other.workspace_spec.as_mut().unwrap().branch = "other".into(),
                _ => other.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
                    root_command_id:CommandId::new(), previous_command_id:source.id,
                }),
            }
            assert!(!completed_source(&failed, &other));
        }
        for role in ["reviewer","orchestrator",factory_protocol::directs::ROLE] {
            let mut other = failed.clone();
            other.agent_spec.as_mut().unwrap().role = role.into();
            assert!(!completed_source(&other, &source));
        }
        let mut manual = failed;
        manual.agent_spec.as_mut().unwrap().manual_turn = true;
        assert!(!completed_source(&manual, &source));
    }
}
