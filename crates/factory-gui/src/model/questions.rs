use super::*;

pub fn needs_answer(q: &Question) -> bool {
    !q.is_factory_handoff() && matches!(q.state, QuestionState::Pending | QuestionState::Rejected)
}

pub(crate) fn question_metadata_only(q: &Question) -> bool {
    q.external.payload["_factory_metadata_only"]==true
        // Older indexed servers did not tag their abbreviated Form payload.
        || (q.external.kind==QuestionKind::Form && q.external.payload.get("fields").is_none()
            && q.external.payload["questions"].as_array().is_some_and(|questions|
                questions.iter().all(|q|q.get("options").is_none())))
}

pub fn question_under_automation(q: &Question) -> bool {
    q.state == QuestionState::Pending && q.orchestration_note == QUESTION_AUTOMATION_PENDING
}

pub(crate) fn automatic_answer_details(q: &Question) -> Option<(&'static str, &str)> {
    if !has_saved_answer(q) || q.is_factory_handoff() {
        return None;
    }
    let reason = q.orchestration_note.strip_prefix("answer queued: ")?.trim();
    if reason.is_empty() {
        return None;
    }
    let agent = if reason.starts_with("approved project FAQ ") {
        "Factory"
    } else {
        "Orchestrator"
    };
    Some((agent, reason))
}

pub fn visible_question(q: &Question) -> bool {
    !q.is_factory_handoff()
        && (needs_answer(q) || q.state == QuestionState::AnswerQueued)
        && !question_under_automation(q)
}

pub fn question_blocks_prompt(q: &Question) -> bool {
    !q.is_factory_handoff() && (needs_answer(q) || q.state == QuestionState::AnswerQueued)
}

pub(crate) fn factory_handoff_status(q: &Question) -> &'static str {
    if q.answer.as_ref().is_some_and(|a| a["decision"] == "reject") {
        crate::tr!("Factory hat die Übergabe zum Review durch den Reviewer zurückgestellt")
    } else {
        match q.state {
            QuestionState::AnswerQueued => crate::tr!(
                "Factory-Bestätigung der Review-Übergabe wartet auf Zustellung an OpenCode"
            ),
            QuestionState::Answered => {
                crate::tr!("Factory-Bestätigung der Review-Übergabe an OpenCode zugestellt")
            }
            QuestionState::Rejected => crate::tr!(
                "OpenCode hat die Factory-Bestätigung der Review-Übergabe zurückgewiesen"
            ),
            QuestionState::Unknown => {
                crate::tr!("Zustellabgleich der Factory-Bestätigung mit OpenCode erforderlich")
            }
            QuestionState::Pending => {
                crate::tr!("Übergabe an Factory zum Review durch den Reviewer angefordert")
            }
        }
    }
}

pub(crate) fn factory_handoff_receipt(
    q: &Question,
    command: Option<&RunnerCommand>,
    transferred: bool,
) -> String {
    if q.answer.as_ref().is_some_and(|a| a["decision"] == "reject") {
        return factory_handoff_status(q).into();
    }
    let target = command
        .and_then(|c| c.agent_spec.as_ref())
        .and_then(|spec| match spec.role.as_str() {
            "" | "implementer" => Some(crate::tr!("Reviewer über Factory")),
            _ => None,
        });
    let Some(target) = target else {
        return factory_handoff_status(q).into();
    };
    match command.map(|c| c.state) {
        Some(CommandState::Succeeded) if transferred => {
            format!("{} {target}", crate::tr!("Übergeben an"))
        }
        Some(CommandState::Failed) => format!(
            "{} {target} · {}",
            crate::tr!("Übergabe an"),
            crate::tr!("Agent-Ausführung fehlgeschlagen")
        ),
        _ if q.state != QuestionState::Answered => factory_handoff_status(q).into(),
        _ => format!(
            "{} {target} · {}",
            crate::tr!("Übergabe an"),
            crate::tr!("wird vorbereitet")
        ),
    }
}

pub(crate) fn has_saved_answer(q: &Question) -> bool {
    q.answer.as_ref().is_some_and(|answer| !answer.is_null())
}

pub(crate) fn intent_clarification(question: &Question, ticket: &Ticket) -> bool {
    question.state == QuestionState::Pending
        && question
            .external
            .external_id
            .starts_with("intent-clarification-")
        && question.external.payload["ticket_id"] == ticket.id.to_string()
        && ticket
            .execution_command
            .is_some_and(|id| question.external.payload["source_command_id"] == id.to_string())
}

pub fn active_intent_problems(
    s: &Snapshot,
    project: ProjectId,
) -> impl Iterator<Item = (&IntentProblem, &Ticket)> {
    intent_problems_for_status(s, project, false)
}

pub fn intent_problems_for_status(
    s: &Snapshot,
    project: ProjectId,
    archived: bool,
) -> impl Iterator<Item = (&IntentProblem, &Ticket)> {
    s.intent_problems.iter().filter_map(move |problem| {
        let ticket = s
            .tickets
            .iter()
            .find(|t| t.id == problem.ticket_id && t.project_id == project)?;
        let active = (ticket.status.requires_attention()
            || ticket.status == TicketState::RecoveryQueued)
            && !s
                .draft_resets
                .iter()
                .any(|r| r.ticket_id == ticket.id && r.command_id == problem.command_id)
            && (matches!(
                ticket.status.lifecycle(),
                TicketState::RecoveryQueued | TicketState::InProgress
            ) && ticket.execution_command == Some(problem.command_id)
                || problem.solution == Some(IntentSolution::ReassignSession)
                    && matches!(
                        ticket.status.lifecycle(),
                        TicketState::Backlog | TicketState::Ready
                    )
                    && ticket.execution_command.is_none()
                    && ticket.requested_session == Some(problem.command_id));
        (active != archived).then_some((problem, ticket))
    })
}

pub fn retryable_task(snapshot: &Snapshot, ticket: &Ticket) -> bool {
    ticket.status.permits("retry")
        && task_command(snapshot, ticket).is_some_and(|c| {
            !is_merger(c)
                && ((c.state == CommandState::Failed
                    && matches!(
                        c.kind,
                        CommandKind::PrepareWorkspace
                            | CommandKind::RunAgent
                            | CommandKind::TargetGit
                    ))
                    || (c.kind == CommandKind::RunAgent
                        && c.state == CommandState::Succeeded
                        && validation_blocked(ticket)))
        })
}

pub fn validation_blocked(ticket: &Ticket) -> bool {
    matches!(
        ticket.status,
        TicketState::ValidationBlocked | TicketState::ValidationExhausted
    )
}

pub fn generic_question_title(title: &str) -> bool {
    matches!(
        title.trim().to_ascii_lowercase().as_str(),
        "questions" | "question" | "fragen" | "frage"
    )
}

pub fn question_description(payload: &serde_json::Value) -> Option<&str> {
    payload["description"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .or_else(|| {
            (payload["metadata"]["kind"] == "mcp-elicitation")
                .then(|| payload["metadata"]["message"].as_str())
                .flatten()
                .filter(|text| !text.trim().is_empty())
        })
}

pub fn question_status(state: QuestionState) -> &'static str {
    match state {
        QuestionState::Pending => crate::tr!("Antwort erforderlich"),
        QuestionState::AnswerQueued => crate::tr!("Antwort gespeichert – wartet auf OpenCode"),
        QuestionState::Answered => crate::tr!("Beantwortet"),
        QuestionState::Rejected => crate::tr!("Antwort abgelehnt · erneut prüfen"),
        QuestionState::Unknown => crate::tr!("Wartet auf OpenCode-Rückmeldung zur Antwort"),
    }
}

pub(super) fn waits_for_answer(s: &Snapshot, c: &RunnerCommand, use_phase_hint: bool) -> bool {
    if s.tickets.iter().any(|t| {
        t.execution_command == Some(c.id)
            && (t.status.is_execution_recovery()
                || matches!(
                    t.status,
                    TicketState::DiscussionWaitingRunner | TicketState::ImplementationWaitingRunner
                ))
    }) {
        return false;
    }
    if c.agent_progress
        .as_ref()
        .is_some_and(|p| p.phase == AgentPhase::Finalizing)
    {
        return false;
    }
    let questions = || s.questions.iter().filter(|q| q.command_id == c.id);
    questions().any(|q| needs_answer(q) && visible_question(q))
        || (use_phase_hint
            && c.state == CommandState::Accepted
            && (questions().next().is_none()
                || c.agent_spec.as_ref().is_some_and(|spec| {
                    factory_protocol::directs::is_manual_role(&spec.role) || spec.manual_turn
                }))
            && c.agent_progress
                .as_ref()
                .is_some_and(|p| p.phase == AgentPhase::WaitingInput))
}

pub fn session_status(s: &Snapshot, c: &RunnerCommand) -> &'static str {
    session_status_with_answer_hint(
        s,
        c,
        !c.agent_spec.as_ref().is_some_and(|spec| spec.discussion),
    )
}

pub(super) fn session_status_with_answer_hint(
    s: &Snapshot,
    c: &RunnerCommand,
    use_phase_hint: bool,
) -> &'static str {
    if s.session_closures
        .iter()
        .any(|v| v.root_command_id == c.session_root())
    {
        return crate::tr!("Session geschlossen");
    }
    if let Some(v) = s.runtime_terminations.iter().find(|v| v.command_id == c.id) {
        return match v.state {
            TerminationState::Stopped => crate::tr!("Runtime beendet"),
            TerminationState::Requested => crate::tr!("Beendigung angefordert"),
            TerminationState::Unknown => crate::tr!("Wartet auf Runner-Stopp"),
        };
    }
    if let Some(v) = s.controls.iter().find(|v| v.stream_id == c.stream_id) {
        match v.state {
            PauseState::HeldBeforeExecution | PauseState::Frozen => return crate::tr!("Pausiert"),
            PauseState::Requested => return crate::tr!("Pause angefordert – wartet auf Runner"),
            PauseState::InterruptUnverified => return crate::tr!("Wartet auf Runner-Stopp"),
            PauseState::SessionInterrupted => return crate::tr!("OpenCode-Turn pausiert"),
            PauseState::ResumeRequested => return crate::tr!("Fortsetzung angefordert"),
            PauseState::Released => {}
        }
    }
    if let Some(ticket) = s.tickets.iter().find(|t| {
        t.execution_command == Some(c.id)
            && (review_snapshot_retry_pending(c)
                || t.status.is_execution_recovery()
                || matches!(
                    t.status,
                    TicketState::DiscussionWaitingRunner | TicketState::ImplementationWaitingRunner
                ))
    }) {
        return task_display_status(s, ticket);
    }
    if waits_for_answer(s, c, use_phase_hint) {
        return crate::tr!("Braucht Antwort");
    }
    if c.state == CommandState::Accepted
        && c.agent_progress
            .as_ref()
            .is_some_and(|p| p.phase == AgentPhase::WaitingInput)
    {
        let questions = || s.questions.iter().filter(|q| q.command_id == c.id);
        if questions().all(|q| q.is_factory_handoff()) {
            if let Some(q) = questions().next() {
                return factory_handoff_status(q);
            }
        }
        if questions().any(question_under_automation) {
            return crate::tr!("In Bearbeitung");
        }
        if questions().any(|q| q.state == QuestionState::AnswerQueued) {
            return question_status(QuestionState::AnswerQueued);
        }
        if questions().any(|q| q.state == QuestionState::Unknown && has_saved_answer(q)) {
            return question_status(QuestionState::Unknown);
        }
        if questions().any(|q| q.state == QuestionState::Answered) {
            return crate::tr!("Wird fortgesetzt");
        }
        if !use_phase_hint {
            return crate::tr!("In Bearbeitung");
        }
    }
    command_status(c)
}
