use super::*;

pub(in crate::store) fn request_clarification(
    tx: &Transaction<'_>,
    ticket: &Ticket,
    controller: &RunnerCommand,
    stage: &str,
    text: &str,
) -> Result<()> {
    let source = ticket.execution_command.ok_or(StoreError::Internal)?;
    let id = QuestionId::new();
    let value = Question {
        observed_unix_ms: None,
        id,
        command_id: controller.id,
        session_id: controller.session_id(),
        update_seq: Revision(1),
        external: ExternalQuestion {
            external_id: format!("intent-clarification-{id}"),
            kind: QuestionKind::Form,
            payload: serde_json::json!({
                "title": format!("{} · Rückfrage ({stage})", ticket.key),
                "ticket_id": ticket.id, "source_command_id": source, "stage": stage,
                "fields": [{"key":"response","title":text,"type":"string","required":true}]
            }),
        },
        state: QuestionState::Pending,
        answer: None,
        answer_request: None,
        orchestration_note: String::new(),
    };
    super::super::structured_storage::save_question(tx, &value)?;
    event(tx, "question.created", id.to_string(), &value)
}

pub(in crate::store) fn clarification_answer(
    tx: &Transaction<'_>,
    ticket: &Ticket,
    stage: &str,
) -> Result<Option<serde_json::Value>> {
    let q = super::super::structured_storage::query_questions(
        tx,
        &format!(
            "SELECT {} FROM questions q JOIN question_native n ON n.question_id=q.id
             WHERE q.external_id COLLATE \"C\" ILIKE 'intent-clarification-%'
             AND n.clarification_ticket_id=convert_to($1,'UTF8')
             AND n.clarification_source_command=convert_to($2,'UTF8')
             AND n.clarification_stage=convert_to($3,'UTF8')
             AND q.state='answered' ORDER BY q.rowid DESC NULLS LAST LIMIT 1",
            super::super::structured_storage::QUESTION_HEADER_COLS,
        ),
        params![
            ticket.id.to_string(),
            ticket.execution_command.map(|id| id.to_string()),
            stage
        ],
    )?
    .pop();
    Ok(q.map(|q| serde_json::json!({"question":q.external.payload["fields"][0]["title"],"answer":q.answer})))
}

/// A recovery controller can live outside the Intent's command history.
pub(in crate::store) fn pending_intent_clarifications(
    tx: &Transaction<'_>,
    ticket: TicketId,
    source: Option<CommandId>,
) -> Result<Vec<Question>> {
    let Some(source) = source else {
        return Ok(Vec::new());
    };
    super::super::structured_storage::query_questions(
        tx,
        &format!(
            "SELECT {} FROM questions q JOIN question_native n ON n.question_id=q.id
         WHERE n.clarification_ticket_id=convert_to($1,'UTF8')
         AND n.clarification_source_command=convert_to($2,'UTF8')
         AND q.external_id COLLATE \"C\" ILIKE 'intent-clarification-%' AND q.state='pending'
         ORDER BY q.rowid DESC LIMIT 2",
            super::super::structured_storage::QUESTION_HEADER_COLS
        ),
        params![ticket.to_string(), source.to_string()],
    )
}

pub(in crate::store) fn close_intent_clarifications(
    tx: &Transaction<'_>,
    ticket: TicketId,
) -> Result<()> {
    let ids = tx
        .prepare(
            "SELECT q.id FROM questions q JOIN question_native n ON n.question_id=q.id
         WHERE q.external_id COLLATE \"C\" ILIKE 'intent-clarification-%'
         AND n.clarification_ticket_id=convert_to($1,'UTF8')
         AND state='pending'",
        )?
        .query_map([ticket.to_string()], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for id in ids {
        let mut question = load(tx, id.parse().map_err(|_| StoreError::Internal)?)?;
        question.state = QuestionState::Unknown;
        save(tx, &mut question)?;
    }
    Ok(())
}

pub(in crate::store) fn valid_clarification(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 1024 && !text.chars().any(char::is_control)
}

pub(in crate::store) fn clarification_text(body: &AnswerQuestion) -> Result<&str> {
    body.answer["response"]
        .as_str()
        .map(str::trim)
        .filter(|text| {
            body.answer
                .as_object()
                .is_some_and(|fields| fields.len() == 1)
                && !text.is_empty()
                && text.len() <= 4000
                && !text
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        })
        .ok_or(StoreError::Invalid(
            "Eine Antwort mit maximal 4000 UTF-8-Bytes ist erforderlich",
        ))
}

pub(super) fn answer_intent_clarification(
    tx: &Transaction<'_>,
    value: &mut Question,
    body: &AnswerQuestion,
) -> Result<()> {
    let payload = &value.external.payload;
    let mut ticket = super::super::relational::select_tickets(
        tx,
        "SELECT t.id FROM tickets t JOIN active_projects p ON t.project_id=p.id
         WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        [payload["ticket_id"].as_str()],
    )?
    .pop()
    .ok_or(StoreError::WorkConflict)?;
    let source = ticket.execution_command.ok_or(StoreError::WorkConflict)?;
    if value.state != QuestionState::Pending
        || ticket.draft
        || ticket.status.lifecycle() != TicketState::RecoveryQueued
        || payload["source_command_id"] != source.to_string()
    {
        return Err(StoreError::WorkConflict);
    }
    let text = clarification_text(body)?;
    match payload["stage"].as_str() {
        Some("Review") => super::super::validation::resume_after_clarification(
            tx,
            &mut ticket,
            source,
            value.command_id,
        )?,
        Some("Recovery") => super::super::workspace_recovery::resume_after_clarification(
            tx,
            &mut ticket,
            source,
            value.command_id,
        )?,
        _ => return Err(StoreError::WorkConflict),
    }
    value.answer = Some(serde_json::json!({"response":text}));
    value.answer_request = Some(body.request_id);
    value.state = QuestionState::Answered;
    save(tx, value)
}
