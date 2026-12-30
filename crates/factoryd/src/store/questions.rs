use super::*;

// Only native content is revision-bound. Draft links and delivery images are
// separate relations and must always come from the current transaction.
#[derive(Clone)]
pub(super) struct Bodies(moka::sync::Cache<(QuestionId,u64),Arc<(serde_json::Value,Option<serde_json::Value>)>>);

impl Default for Bodies {
    fn default() -> Self {
        Self(moka::sync::Cache::builder().max_capacity(128)
            .time_to_idle(std::time::Duration::from_secs(60)).build())
    }
}

impl Bodies {
    pub(super) fn restore(&self, question:&mut Question) -> bool {
        let Some(body)=self.0.get(&(question.id,question.update_seq.0)) else {return false};
        question.external.payload=body.0.clone();
        question.answer=body.1.clone();
        true
    }

    pub(super) fn remember(&self, question:&Question) {
        self.0.insert((question.id,question.update_seq.0),
            Arc::new((question.external.payload.clone(),question.answer.clone())));
    }
}

/// Keep submitted strings unchanged; form answers may contain custom text.
fn record_queued_answer(question: &mut Question, body: &AnswerQuestion) {
    // A replacement answer must not inherit the previous automatic decision.
    // Automatic evaluation attaches its outcome after queuing this request.
    if question.orchestration_note.starts_with("answer queued: ") {
        question.orchestration_note.clear();
    }
    question.answer = Some(body.answer.clone());
    question.answer_request = Some(body.request_id);
    question.state = QuestionState::AnswerQueued;
}

fn retry_stored_form(question: &mut Question, request: RequestId) -> Result<()> {
    let tool = &question.external.payload["metadata"]["tool"];
    if question.external.kind != QuestionKind::Form
        || !matches!(question.state, QuestionState::Unknown | QuestionState::Rejected)
        || question.answer_request.is_none()
        || !question.answer.as_ref().is_some_and(serde_json::Value::is_object)
        || !tool["id"].as_str().is_some_and(|id|!id.is_empty())
        || !tool["messageID"].as_str().is_some_and(|id|!id.is_empty())
    {
        return Err(StoreError::WorkConflict);
    }
    // Keep the original payload, answer and attachments. A new durable delivery
    // identity lets an older runner resume its missing native form waiter; it
    // cannot replay a permission or manufacture an answered receipt.
    question.answer_request = Some(request);
    question.state = QuestionState::AnswerQueued;
    question.orchestration_note = "Gespeicherte Formularantwort wird erneut zugestellt.".into();
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/questions/support/stateless_form_answer_retry_preserves_data_and_never_replays_permissions_or_delivered_answers.rs"));
#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/questions/support/stateless_replacing_an_automatic_answer_removes_its_old_attribution.rs"));

// Terminal maintenance only reconciles already persisted handoff decisions.
// It must neither re-import an old snapshot nor create or grant new requests.
fn terminal_handoff_replies(state: CommandState, questions: Vec<Question>) -> Option<Vec<RunnerQuestion>> {
    matches!(state, CommandState::Succeeded | CommandState::Failed).then(|| questions.into_iter().rev()
        .find(|q| super::agent_handoff::is_request(&q.external)
            && q.answer.as_ref().is_some_and(|a|a["decision"]=="once"))
        .filter(|q| matches!(q.state, QuestionState::AnswerQueued | QuestionState::Unknown)
            && q.answer_request.is_some()).into_iter()
        .map(|question| RunnerQuestion { question, answer_images: Vec::new() }).collect())
}

#[cfg(test)]
#[path = "../../tests/unit/store/questions/encoding_tests.rs"]
mod encoding_tests;

pub(super) fn request_clarification(
    tx: &Transaction<'_>, ticket: &Ticket, controller: &RunnerCommand, stage: &str, text: &str,
) -> Result<()> {
    let source = ticket.execution_command.ok_or(StoreError::Internal)?;
    let id = QuestionId::new();
    let value = Question {
        observed_unix_ms: None,
        id, command_id: controller.id, session_id: controller.session_id(), update_seq: Revision(1),
        external: ExternalQuestion {
            external_id: format!("intent-clarification-{id}"),
            kind: QuestionKind::Form,
            payload: serde_json::json!({
                "title": format!("{} · Rückfrage ({stage})", ticket.key),
                "ticket_id": ticket.id, "source_command_id": source, "stage": stage,
                "fields": [{"key":"response","title":text,"type":"string","required":true}]
            }),
        },
        state: QuestionState::Pending, answer: None, answer_request: None,
        orchestration_note: String::new(),
    };
    super::structured_storage::save_question(tx, &value)?;
    event(tx, "question.created", id.to_string(), &value)
}

pub(super) fn clarification_answer(
    tx: &Transaction<'_>, ticket: &Ticket, stage: &str,
) -> Result<Option<serde_json::Value>> {
    let q = super::structured_storage::query_questions(
        tx,
        &format!(
            "SELECT {} FROM questions q JOIN question_native n ON n.question_id=q.id
             WHERE q.external_id COLLATE \"C\" ILIKE 'intent-clarification-%'
             AND n.clarification_ticket_id=convert_to($1,'UTF8')
             AND n.clarification_source_command=convert_to($2,'UTF8')
             AND n.clarification_stage=convert_to($3,'UTF8')
             AND q.state='answered' ORDER BY q.rowid DESC NULLS LAST LIMIT 1",
            super::structured_storage::QUESTION_HEADER_COLS,
        ),
        params![ticket.id.to_string(), ticket.execution_command.map(|id| id.to_string()), stage],
    )?.pop();
    Ok(q.map(|q| serde_json::json!({"question":q.external.payload["fields"][0]["title"],"answer":q.answer})))
}

/// A recovery controller can live outside the Intent's command history.
pub(super) fn pending_intent_clarifications(
    tx: &Transaction<'_>, ticket: TicketId, source: Option<CommandId>,
) -> Result<Vec<Question>> {
    let Some(source) = source else { return Ok(Vec::new()); };
    super::structured_storage::query_questions(tx, &format!(
        "SELECT {} FROM questions q JOIN question_native n ON n.question_id=q.id
         WHERE n.clarification_ticket_id=convert_to($1,'UTF8')
         AND n.clarification_source_command=convert_to($2,'UTF8')
         AND q.external_id COLLATE \"C\" ILIKE 'intent-clarification-%' AND q.state='pending'
         ORDER BY q.rowid DESC LIMIT 2", super::structured_storage::QUESTION_HEADER_COLS),
        params![ticket.to_string(), source.to_string()])
}

pub(super) fn close_intent_clarifications(tx: &Transaction<'_>, ticket: TicketId) -> Result<()> {
    let ids = tx.prepare(
        "SELECT q.id FROM questions q JOIN question_native n ON n.question_id=q.id
         WHERE q.external_id COLLATE \"C\" ILIKE 'intent-clarification-%'
         AND n.clarification_ticket_id=convert_to($1,'UTF8')
         AND state='pending'",
    )?.query_map([ticket.to_string()], |row| row.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for id in ids {
        let mut question = load(tx, id.parse().map_err(|_| StoreError::Internal)?)?;
        question.state = QuestionState::Unknown;
        save(tx, &mut question)?;
    }
    Ok(())
}

pub(super) fn valid_clarification(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 1024 && !text.chars().any(char::is_control)
}

pub(super) fn clarification_text(body: &AnswerQuestion) -> Result<&str> {
    body.answer["response"].as_str().map(str::trim).filter(|text|
        body.answer.as_object().is_some_and(|fields| fields.len() == 1)
        && !text.is_empty() && text.len() <= 4000
        && !text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    ).ok_or(StoreError::Invalid("Eine Antwort mit maximal 4000 UTF-8-Bytes ist erforderlich"))
}

fn answer_intent_clarification(tx: &Transaction<'_>, value: &mut Question, body: &AnswerQuestion) -> Result<()> {
    let payload = &value.external.payload;
    let mut ticket=super::relational::select_tickets(tx,
        "SELECT t.id FROM tickets t JOIN active_projects p ON t.project_id=p.id
         WHERE t.id=$1 AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)",
        [payload["ticket_id"].as_str()])?.pop().ok_or(StoreError::WorkConflict)?;
    let source = ticket.execution_command.ok_or(StoreError::WorkConflict)?;
    if value.state != QuestionState::Pending || ticket.draft || ticket.status.lifecycle() != TicketState::RecoveryQueued
        || payload["source_command_id"] != source.to_string()
    {
        return Err(StoreError::WorkConflict);
    }
    let text = clarification_text(body)?;
    match payload["stage"].as_str() {
        Some("Review") => super::validation::resume_after_clarification(tx, &mut ticket, source, value.command_id)?,
        Some("Recovery") => super::workspace_recovery::resume_after_clarification(tx, &mut ticket, source, value.command_id)?,
        _ => return Err(StoreError::WorkConflict),
    }
    value.answer = Some(serde_json::json!({"response":text}));
    value.answer_request = Some(body.request_id);
    value.state = QuestionState::Answered;
    save(tx, value)
}

pub(super) fn save(tx: &Transaction<'_>, question: &mut Question) -> Result<()> {
    question.update_seq.0 = question
        .update_seq
        .0
        .checked_add(1)
        .ok_or(StoreError::Internal)?;
    super::structured_storage::update_question(tx, question)?;
    event(tx, "question.updated", question.id.to_string(), question)
}
pub(super) fn load(tx: &Transaction<'_>, id: QuestionId) -> Result<Question> {
    if tx.workflow {
        tx.query_row("SELECT id FROM questions WHERE id=$1 FOR NO KEY UPDATE",
            [id.to_string()],|_|Ok(())).optional()?.ok_or(StoreError::NotFound)?;
    }
    super::structured_storage::load_question(tx, id)
}
fn list(tx: &Transaction<'_>, id: CommandId) -> Result<Vec<Question>> {
    super::structured_storage::query_questions(
        tx,
        &format!(
            "SELECT {} FROM questions q WHERE q.command_id=$1 ORDER BY q.rowid NULLS FIRST",
            super::structured_storage::QUESTION_HEADER_COLS,
        ),
        [id.to_string()],
    )
}
fn snapshot_covers_session(family:bool,main:&str,session:&str)->bool {
    family || main==session
}

#[cfg(test)]
#[path = "../../tests/unit/store/question_family_scope.rs"]
mod family_scope_tests;
pub(super) fn close(tx: &Transaction<'_>, id: CommandId) -> Result<()> {
    let (root,_)=super::session_navigation::family_sources(tx,id)?;
    for mut value in list(tx, id)? {
        if value.session_id!=agent_session_id(root) {continue;}
        clear_answer_images(tx, value.id)?;
        if !matches!(
            value.state,
            QuestionState::Answered | QuestionState::Unknown
        ) {
            value.state = QuestionState::Unknown;
            save(tx, &mut value)?;
        }
    }
    Ok(())
}

fn clear_answer_images(tx: &Transaction<'_>, id: QuestionId) -> Result<()> {
    let mut stmt = tx.prepare("DELETE FROM question_answer_images WHERE question_id=$1 RETURNING blob_digest")?;
    let digests = stmt.query_map([id.to_string()], |row| row.get(0))?.collect::<pg::Result<Vec<String>>>()?;
    super::relational::collect_input_blobs(tx, digests)
}

impl Store {
    pub fn sync_questions(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: QuestionSnapshot,
    ) -> Result<Vec<Question>> {
        Ok(self.sync_runner_questions(runner, id, body, false)?.into_iter().map(|q| q.question).collect())
    }

    pub fn sync_runner_questions(&self, runner: RunnerId, id: CommandId, body: QuestionSnapshot,
        supports_images: bool) -> Result<Vec<RunnerQuestion>> {
        if body.family && body.questions.is_empty() {
            let db=self.0.read().map_err(|_|StoreError::Internal)?;
            let (command,present)=super::work::inventory_access(&db,id,runner,body.ownership_epoch,super::work::Inventory::Questions)?;
            if !present && command.kind==CommandKind::RunAgent && command.state!=CommandState::Pending {
                return Ok(Vec::new());
            }
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command_access(&tx, id, runner, body.ownership_epoch,true)?;
        if super::tasks::deletion_stop_requested(&tx, id)? {
            return Ok(Vec::new());
        }
        if command.kind != CommandKind::RunAgent {
            return Err(StoreError::WorkConflict);
        }
        let cache=self.4.lock().map_err(|_|StoreError::Internal)?.question_bodies.clone();
        if matches!(command.state,CommandState::Succeeded|CommandState::Failed)
            && !body.family {
            let items=super::structured_storage::runner_questions(&tx,vec![id.to_string()],&cache)?;
            return Ok(terminal_handoff_replies(command.state,items).unwrap());
        }
        if command.state == CommandState::Pending {
            return Err(StoreError::WorkConflict);
        }
        if body.questions.len() > 64 || serde_json::to_vec(&body.questions)?.len() > 131072 {
            return Err(StoreError::Invalid("Question snapshot too large"));
        }
        let mut seen = std::collections::HashSet::new();
        let sources=super::session_navigation::sources_for_root(&tx,command.session_root())?;
        let mut existing = super::structured_storage::runner_questions(&tx,sources.clone(),&cache)?;
        let mut can_check = None;
        let mut execution=None;
        for external in &body.questions {
            let session=external.payload["sessionID"].as_str().ok_or(StoreError::Invalid("Native question session missing"))?;
            let allowed=session==command.session_id() || body.family && tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_subagents
                WHERE command_id=ANY($1::text[]) AND session_id=$2)",params![sources,session],|r|r.get::<_,bool>(0))?;
            let kind = match external.kind {
                QuestionKind::Form => "form",
                QuestionKind::Permission => "permission",
            };
            if external.external_id.is_empty()
                || external.external_id.len() > 200
                || !external
                    .external_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || external.payload["id"] != external.external_id
                || !allowed
                || !seen.insert((kind, external.external_id.clone()))
            {
                return Err(StoreError::Invalid(
                    "Invalid or duplicate external question",
                ));
            }
            match external.kind {
                QuestionKind::Form if !external.payload["fields"].is_array() => {
                    return Err(StoreError::Invalid("Form fields missing"))
                }
                QuestionKind::Permission
                    if !external.payload["action"].is_string()
                        || !external.payload["resources"].is_array() =>
                {
                    return Err(StoreError::Invalid("Permission details missing"))
                }
                _ => {}
            }
            if let Some(value) = existing.iter_mut().find(|q| {
                q.external.kind == external.kind && q.external.external_id == external.external_id
            }) {
                if factory_protocol::directs::DirectIntent::native_request(&value.external) != *external
                    && !matches!(value.state, QuestionState::Answered | QuestionState::Unknown)
                {
                    value.state = QuestionState::Unknown;
                    save(&tx, value)?;
                }
            } else {
                // A missing or unchanged question inventory only needs identity
                // and ownership. Load prompts and attachments once for new work.
                let command=match &execution {
                    Some(command)=>command,
                    None=>execution.insert(super::command_storage::load(&tx,id)?),
                };
                let handoff = super::agent_handoff::is_request(external);
                let direct_proposal = external.kind == QuestionKind::Permission
                    && external.payload["action"] == factory_protocol::directs::PROPOSE_FINISH;
                let try_automatic = if handoff || direct_proposal { false } else { match can_check {
                    Some(enabled) => enabled,
                    None => {
                        let enabled = super::question_orchestrator::can_check(&tx, command)?;
                        can_check = Some(enabled);
                        enabled
                    }
                }};
                let mut value = Question {
                    observed_unix_ms: None,
                    orchestration_note: if try_automatic && (external.kind == QuestionKind::Permission
                        || super::question_orchestrator::can_check_form(&tx, command, &external.payload)?) {
                        QUESTION_AUTOMATION_PENDING.into()
                    } else { String::new() },
                    id: QuestionId::new(),
                    command_id: id,
                    session_id: external.payload["sessionID"].as_str().unwrap().to_owned(),
                    update_seq: Revision(1),
                    external: external.clone(),
                    state: QuestionState::Pending,
                    answer: None,
                    answer_request: None,
                };
                super::structured_storage::save_question(&tx, &value)?;
                append_event(&tx, "question.created", &value.id.to_string(), &value)?;
                if handoff {
                    let (decision, note) = match super::agent_handoff::request(&tx, command, external) {
                        Ok(()) => ("once", "Übergabewunsch gespeichert; Runner sichert nach Turn-Ende den Review-Snapshot."),
                        Err(StoreError::Invalid(note)) => ("reject", note),
                        Err(StoreError::WorkConflict | StoreError::NotFound) =>
                            ("reject", "Session ist nicht mehr aktuell. Aktuelle Implementierung öffnen und dort erneut übergeben."),
                        Err(error) => return Err(error),
                    };
                    value.answer = Some(if decision=="reject" {
                        serde_json::json!({"decision":decision,"message":note})
                    } else { serde_json::json!({"decision":decision}) });
                    value.answer_request = Some(RequestId::new());
                    value.state = QuestionState::AnswerQueued;
                    value.orchestration_note = note.into();
                    save(&tx, &mut value)?;
                    existing.push(value);
                    continue;
                }
                if direct_proposal {
                    let decision = match super::directs::stage_follow_up_proposal(&tx,command,&value) {
                        Ok(()) => "once",
                        Err(StoreError::Invalid(_) | StoreError::WorkConflict | StoreError::NotFound) => "reject",
                        Err(error) => return Err(error),
                    };
                    value.answer=Some(serde_json::json!({"decision":decision}));
                    value.answer_request=Some(RequestId::new());
                    value.state=QuestionState::AnswerQueued;
                    value.orchestration_note=if decision=="once" {"Folge-Intent vorgeschlagen; noch nicht eingereiht."}
                        else {"Folge-Intent-Vorschlag abgelehnt."}.into();
                    save(&tx,&mut value)?;
                    existing.push(value);
                    continue;
                }
                if try_automatic && external.kind == QuestionKind::Form {
                    super::question_orchestrator::try_documented_form(&tx, &value)?;
                    value = load(&tx, value.id)?;
                }
                // A tool call proposes an action; neither saving a draft nor
                // enqueueing it is implicit. Only an explicit answer may proceed.
                super::directs::intent_request(&tx, command, &value)?;
                existing.push(value);
            }
        }
        for value in &mut existing {
            if !snapshot_covers_session(body.family,&command.session_id(),&value.session_id){continue;}
            if !body.questions.iter().any(|q| {
                q.kind == value.external.kind && q.external_id == value.external.external_id
            }) && matches!(
                value.state,
                QuestionState::Pending | QuestionState::AnswerQueued | QuestionState::Rejected
            ) {
                value.state = QuestionState::Unknown;
                save(&tx, value)?;
            }
        }
        let mut result = Vec::with_capacity(existing.len());
        for question in existing {
            let mut answer_images = Vec::new();
            if question.state == QuestionState::AnswerQueued {
                let mut stmt = tx.prepare("SELECT a.name,a.mime,b.content FROM question_answer_images a
                    JOIN input_blobs b ON b.digest=a.blob_digest WHERE a.question_id=$1 ORDER BY a.position")?;
                use base64::Engine;
                answer_images = stmt.query_map([question.id.to_string()], |row| Ok(PromptImage {
                    name: row.get(0)?, mime: row.get(1)?,
                    data: base64::engine::general_purpose::STANDARD.encode(row.get::<_, Vec<u8>>(2)?),
                }))?.collect::<pg::Result<_>>()?;
                // An older runner must never deliver the native answer alone.
                if !supports_images && !answer_images.is_empty() { continue; }
            }
            result.push(RunnerQuestion { question, answer_images });
        }
        tx.commit()?;
        if can_check == Some(true) {
            self.wake_scheduler();
        }
        Ok(result)
    }

    pub fn retry_form_answer(&self, id: QuestionId, body: RetryFormAnswer) -> Result<Question> {
        let result = self.mutate(body.request_id,&format!("question.retry/{id}"),&body,|tx| {
            let mut question=load(tx,id)?;
            if question.update_seq!=body.expected_revision {return Err(StoreError::WorkConflict);}
            let command=super::command_storage::load(tx,question.command_id)?;
            let owner=super::work::stream(tx,command.stream_id)?;
            if command.kind!=CommandKind::RunAgent || command.state!=CommandState::Accepted
                || command.runner_id!=owner.runner_id || command.ownership_epoch!=owner.ownership_epoch
                || super::tasks::deletion_stop_requested(tx,command.id)?
                || super::controls::load(tx,owner.id)?.is_some_and(|control|control.state!=PauseState::Released)
            {
                return Err(StoreError::WorkConflict);
            }
            retry_stored_form(&mut question,body.request_id)?;
            save(tx,&mut question)?;
            Ok(question)
        });
        if result.is_ok() {self.wake_scheduler();}
        result
    }

    pub fn answer_question_with_images(&self, id: QuestionId, body: AnswerQuestionWithImages,
        capable_runners: &[RunnerId]) -> Result<Question> {
        let native = AnswerQuestion { request_id: body.request_id, legacy_revision: body.legacy_revision,
            answer: body.answer.clone() };
        if body.images.is_empty() { return self.answer_question(id, native); }
        validate_images(&body.images).map_err(StoreError::Invalid)?;
        self.mutate(body.request_id, &format!("question.answer/{id}"), &body, |tx| {
            let question = load(tx, id)?;
            let command = super::command_storage::load(tx, question.command_id)?;
            if question.external.kind != QuestionKind::Form
                || question.external.external_id.starts_with("intent-clarification-")
                || question.external.external_id.starts_with("routing-clarification-")
                || command.agent_spec.as_ref().is_none_or(|spec| spec.role == MERGER_ROLE)
            {
                return Err(StoreError::Invalid("Images require a native OpenCode form on a runner"));
            }
            if !capable_runners.contains(&command.runner_id) {
                return Err(StoreError::Invalid("Der zugewiesene Runner unterstützt keine Bilder in Antworten. Runner aktualisieren oder die Bilder entfernen."));
            }
            let result = Self::queue_answer(tx, id, &native)?;
            for (position, image) in body.images.iter().enumerate() {
                let digest = super::workflow_storage::store_blob(tx, &image.data)?;
                tx.execute("INSERT INTO question_answer_images(question_id,position,name,mime,blob_digest)
                    VALUES($1,$2,$3,$4,$5)", params![id.to_string(), position as i32, image.name, image.mime, digest])?;
            }
            Ok(result)
        })
    }

    pub fn answer_question(&self, id: QuestionId, body: AnswerQuestion) -> Result<Question> {
        let result = self.mutate(
            body.request_id,
            &format!("question.answer/{id}"),
            &body,
            |tx| Self::queue_answer(tx, id, &body),
        );
        if result.as_ref().is_ok_and(|q| q.external.external_id.starts_with("routing-clarification-")
            || q.external.external_id.starts_with("intent-clarification-")
            || (factory_protocol::directs::DirectIntent::from_permission(&q.external)
            .is_some_and(|intent| intent.enqueue) && body.answer["decision"] == "once"))
        {
            self.wake_scheduler();
        }
        result
    }

    pub(super) fn queue_answer(
        tx: &Transaction<'_>,
        id: QuestionId,
        body: &AnswerQuestion,
    ) -> Result<Question> {
        let mut value = load(tx, id)?;
        if value.external.external_id.starts_with("intent-clarification-") {
            answer_intent_clarification(tx, &mut value, body)?;
            return Ok(value);
        }
        if value.external.external_id.starts_with("routing-clarification-")
            && super::routing::answer_clarification(tx, &mut value, body)?
        {
            return Ok(value);
        }
        let command=super::command_storage::load(tx,value.command_id)?;
        if super::agent_handoff::is_request(&value.external) {
            return Err(StoreError::Invalid("Die Factory prüft diese Übergabe selbst. Blocker beheben und das Übergabe-Tool erneut ausführen."));
        }
        if super::tasks::deletion_stop_requested(tx, command.id)? || super::controls::load(tx, command.stream_id)?
            .is_some_and(|c| c.state != PauseState::Released)
        {
            return Err(StoreError::WorkConflict);
        }
        if command.state != CommandState::Accepted
            || command
                .agent_progress
                .as_ref()
                .is_some_and(|p| matches!(p.phase, AgentPhase::Unknown | AgentPhase::Finalizing))
            || !matches!(
                value.state,
                QuestionState::Pending | QuestionState::Rejected
            )
        {
            return Err(StoreError::WorkConflict);
        }
        if !body.answer.is_object() || serde_json::to_vec(&body.answer)?.len() > 32768 {
            return Err(StoreError::Invalid("Invalid answer object"));
        }
        if value.external.kind == QuestionKind::Permission
            && (body.answer.as_object().unwrap().len() != 1
                || !matches!(
                    body.answer["decision"].as_str(),
                    Some("once" | "always" | "reject")
                ))
        {
            return Err(StoreError::Invalid(
                "Permission decision must be once, always or reject",
            ));
        }
        if let Some(intent) = super::directs::intent_request(tx, &command, &value)? {
            if body.answer["decision"] == "always" {
                return Err(StoreError::Invalid("Each Intent proposed in a chat requires individual approval"));
            }
            if body.answer["decision"] == "once" {
                super::directs::save_approved_intent(tx, &command, &value, &intent, body.request_id)?;
            }
        }
        record_queued_answer(&mut value, body);
        save(tx, &mut value)?;
        Ok(value)
    }

    pub fn answer_delivery(
        &self,
        runner: RunnerId,
        id: QuestionId,
        body: AnswerDelivery,
    ) -> Result<Question> {
        self.mutate(
            body.request_id,
            &format!("question.delivery/{runner}/{id}"),
            &body,
            |tx| {
                let mut value = load(tx, id)?;
                super::work::command_access(tx, value.command_id, runner, body.ownership_epoch,true)?;
                if super::tasks::deletion_stop_requested(tx, value.command_id)? {
                    return Ok(value);
                }
                if value.answer_request != Some(body.answer_request)
                    || !matches!(
                        body.state,
                        QuestionState::Answered | QuestionState::Unknown | QuestionState::Rejected
                    )
                {
                    return Err(StoreError::WorkConflict);
                }
                if value.state == body.state {
                    return Ok(value);
                }
                if !matches!(
                    value.state,
                    QuestionState::AnswerQueued | QuestionState::Unknown
                ) {
                    return Err(StoreError::WorkConflict);
                }
                value.state = body.state;
                save(tx, &mut value)?;
                if matches!(value.state, QuestionState::Answered | QuestionState::Rejected) {
                    clear_answer_images(tx, id)?;
                }
                Ok(value)
            },
        )
    }
}
