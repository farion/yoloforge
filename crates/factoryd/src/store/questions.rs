use super::*;

// Only native content is revision-bound. Draft links and delivery images are
// separate relations and must always come from the current transaction.
#[derive(Clone)]
pub(super) struct Bodies(
    moka::sync::Cache<(QuestionId, u64), Arc<(serde_json::Value, Option<serde_json::Value>)>>,
);

impl Default for Bodies {
    fn default() -> Self {
        Self(
            moka::sync::Cache::builder()
                .max_capacity(128)
                .time_to_idle(std::time::Duration::from_secs(60))
                .build(),
        )
    }
}

impl Bodies {
    pub(super) fn restore(&self, question: &mut Question) -> bool {
        let Some(body) = self.0.get(&(question.id, question.update_seq.0)) else {
            return false;
        };
        question.external.payload = body.0.clone();
        question.answer = body.1.clone();
        true
    }

    pub(super) fn remember(&self, question: &Question) {
        self.0.insert(
            (question.id, question.update_seq.0),
            Arc::new((question.external.payload.clone(), question.answer.clone())),
        );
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
        || !matches!(
            question.state,
            QuestionState::Unknown | QuestionState::Rejected
        )
        || question.answer_request.is_none()
        || !question
            .answer
            .as_ref()
            .is_some_and(serde_json::Value::is_object)
        || !tool["id"].as_str().is_some_and(|id| !id.is_empty())
        || !tool["messageID"].as_str().is_some_and(|id| !id.is_empty())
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
fn terminal_handoff_replies(
    state: CommandState,
    questions: Vec<Question>,
) -> Option<Vec<RunnerQuestion>> {
    matches!(state, CommandState::Succeeded | CommandState::Failed).then(|| {
        questions
            .into_iter()
            .rev()
            .find(|q| {
                super::agent_handoff::is_request(&q.external)
                    && q.answer.as_ref().is_some_and(|a| a["decision"] == "once")
            })
            .filter(|q| {
                matches!(
                    q.state,
                    QuestionState::AnswerQueued | QuestionState::Unknown
                ) && q.answer_request.is_some()
            })
            .into_iter()
            .map(|question| RunnerQuestion {
                question,
                answer_images: Vec::new(),
            })
            .collect()
    })
}

#[cfg(test)]
#[path = "../../tests/unit/store/questions/encoding_tests.rs"]
mod encoding_tests;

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
        let command: String = tx
            .query_row(
                "SELECT command_id FROM questions WHERE id=$1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(StoreError::NotFound)?;
        super::command_storage::lock_tickets(tx, vec![command])?;
        tx.query_row(
            "SELECT id FROM questions WHERE id=$1 FOR NO KEY UPDATE",
            [id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .ok_or(StoreError::NotFound)?;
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
fn snapshot_covers_session(family: bool, main: &str, session: &str) -> bool {
    family || main == session
}

#[cfg(test)]
#[path = "../../tests/unit/store/question_family_scope.rs"]
mod family_scope_tests;
pub(super) fn close(tx: &Transaction<'_>, id: CommandId) -> Result<()> {
    let (root, _) = super::session_navigation::family_sources(tx, id)?;
    for mut value in list(tx, id)? {
        if value.session_id != agent_session_id(root) {
            continue;
        }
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
    let mut stmt = tx
        .prepare("DELETE FROM question_answer_images WHERE question_id=$1 RETURNING blob_digest")?;
    let digests = stmt
        .query_map([id.to_string()], |row| row.get(0))?
        .collect::<pg::Result<Vec<String>>>()?;
    super::relational::collect_input_blobs(tx, digests)
}

impl Store {
    pub fn sync_questions(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: QuestionSnapshot,
    ) -> Result<Vec<Question>> {
        Ok(self
            .sync_runner_questions(runner, id, body, false)?
            .into_iter()
            .map(|q| q.question)
            .collect())
    }

    pub fn sync_runner_questions(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: QuestionSnapshot,
        supports_images: bool,
    ) -> Result<Vec<RunnerQuestion>> {
        if body.family && body.questions.is_empty() {
            let db = self.0.read().map_err(|_| StoreError::Internal)?;
            let (command, present) = super::work::inventory_access(
                &db,
                id,
                runner,
                body.ownership_epoch,
                super::work::Inventory::Questions,
            )?;
            if empty_inventory(present, command.kind, command.state) {
                return Ok(Vec::new());
            }
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command_access(&tx, id, runner, body.ownership_epoch, true)?;
        if super::tasks::deletion_stop_requested(&tx, id)? {
            return Ok(Vec::new());
        }
        if command.kind != CommandKind::RunAgent {
            return Err(StoreError::WorkConflict);
        }
        let cache = self
            .4
            .lock()
            .map_err(|_| StoreError::Internal)?
            .question_bodies
            .clone();
        if matches!(
            command.state,
            CommandState::Succeeded | CommandState::Failed
        ) && !body.family
        {
            let items =
                super::structured_storage::runner_questions(&tx, vec![id.to_string()], &cache)?;
            return Ok(terminal_handoff_replies(command.state, items).unwrap());
        }
        if command.state == CommandState::Pending {
            return Err(StoreError::WorkConflict);
        }
        if body.questions.len() > 64 || serde_json::to_vec(&body.questions)?.len() > 131072 {
            return Err(StoreError::Invalid("Question snapshot too large"));
        }
        let mut seen = std::collections::HashSet::new();
        let sources = super::session_navigation::sources_for_root(&tx, command.session_root())?;
        let mut existing =
            super::structured_storage::runner_questions(&tx, sources.clone(), &cache)?;
        let mut can_check = None;
        let mut execution = None;
        for external in &body.questions {
            let session = external.payload["sessionID"]
                .as_str()
                .ok_or(StoreError::Invalid("Native question session missing"))?;
            let allowed = session == command.session_id()
                || body.family
                    && tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM archive_subagents
                WHERE command_id=ANY($1::text[]) AND session_id=$2)",
                        params![sources, session],
                        |r| r.get::<_, bool>(0),
                    )?;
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
                if factory_protocol::directs::DirectIntent::native_request(&value.external)
                    != *external
                    && !matches!(
                        value.state,
                        QuestionState::Answered | QuestionState::Unknown
                    )
                {
                    value.state = QuestionState::Unknown;
                    save(&tx, value)?;
                }
            } else {
                // A missing or unchanged question inventory only needs identity
                // and ownership. Load prompts and attachments once for new work.
                let command = match &execution {
                    Some(command) => command,
                    None => execution.insert(super::command_storage::load(&tx, id)?),
                };
                let handoff = super::agent_handoff::is_request(external);
                let direct_proposal = external.kind == QuestionKind::Permission
                    && external.payload["action"] == factory_protocol::directs::PROPOSE_FINISH;
                let try_automatic = if handoff || direct_proposal {
                    false
                } else {
                    match can_check {
                        Some(enabled) => enabled,
                        None => {
                            let enabled = super::question_orchestrator::can_check(&tx, command)?;
                            can_check = Some(enabled);
                            enabled
                        }
                    }
                };
                let mut value = Question {
                    observed_unix_ms: None,
                    orchestration_note: if try_automatic
                        && (external.kind == QuestionKind::Permission
                            || super::question_orchestrator::can_check_form(
                                &tx,
                                command,
                                &external.payload,
                            )?) {
                        QUESTION_AUTOMATION_PENDING.into()
                    } else {
                        String::new()
                    },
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
                    value.answer = Some(if decision == "reject" {
                        serde_json::json!({"decision":decision,"message":note})
                    } else {
                        serde_json::json!({"decision":decision})
                    });
                    value.answer_request = Some(RequestId::new());
                    value.state = QuestionState::AnswerQueued;
                    value.orchestration_note = note.into();
                    save(&tx, &mut value)?;
                    existing.push(value);
                    continue;
                }
                if direct_proposal {
                    let decision =
                        match super::directs::stage_follow_up_proposal(&tx, command, &value) {
                            Ok(()) => "once",
                            Err(
                                StoreError::Invalid(_)
                                | StoreError::WorkConflict
                                | StoreError::NotFound,
                            ) => "reject",
                            Err(error) => return Err(error),
                        };
                    value.answer = Some(serde_json::json!({"decision":decision}));
                    value.answer_request = Some(RequestId::new());
                    value.state = QuestionState::AnswerQueued;
                    value.orchestration_note = if decision == "once" {
                        "Folge-Intent vorgeschlagen; noch nicht eingereiht."
                    } else {
                        "Folge-Intent-Vorschlag abgelehnt."
                    }
                    .into();
                    save(&tx, &mut value)?;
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
            if !snapshot_covers_session(body.family, &command.session_id(), &value.session_id) {
                continue;
            }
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
                answer_images = stmt
                    .query_map([question.id.to_string()], |row| {
                        Ok(PromptImage {
                            name: row.get(0)?,
                            mime: row.get(1)?,
                            data: base64::engine::general_purpose::STANDARD
                                .encode(row.get::<_, Vec<u8>>(2)?),
                        })
                    })?
                    .collect::<pg::Result<_>>()?;
                // An older runner must never deliver the native answer alone.
                if !supports_images && !answer_images.is_empty() {
                    continue;
                }
            }
            result.push(RunnerQuestion {
                question,
                answer_images,
            });
        }
        tx.commit()?;
        if can_check == Some(true) {
            self.wake_scheduler();
        }
        Ok(result)
    }

    pub fn retry_form_answer(&self, id: QuestionId, body: RetryFormAnswer) -> Result<Question> {
        let result = self.mutate(
            body.request_id,
            &format!("question.retry/{id}"),
            &body,
            |tx| {
                let mut question = load(tx, id)?;
                if question.update_seq != body.expected_revision {
                    return Err(StoreError::WorkConflict);
                }
                let command = super::command_storage::load(tx, question.command_id)?;
                let owner = super::work::stream(tx, command.stream_id)?;
                if command.kind != CommandKind::RunAgent
                    || command.state != CommandState::Accepted
                    || command.runner_id != owner.runner_id
                    || command.ownership_epoch != owner.ownership_epoch
                    || super::tasks::deletion_stop_requested(tx, command.id)?
                    || super::controls::load(tx, owner.id)?
                        .is_some_and(|control| control.state != PauseState::Released)
                {
                    return Err(StoreError::WorkConflict);
                }
                retry_stored_form(&mut question, body.request_id)?;
                save(tx, &mut question)?;
                Ok(question)
            },
        );
        if result.is_ok() {
            self.wake_scheduler();
        }
        result
    }

    pub fn answer_question_with_images(
        &self,
        id: QuestionId,
        body: AnswerQuestionWithImages,
        capable_runners: &[RunnerId],
    ) -> Result<Question> {
        let native = AnswerQuestion {
            request_id: body.request_id,
            legacy_revision: body.legacy_revision,
            answer: body.answer.clone(),
        };
        if body.images.is_empty() {
            return self.answer_question(id, native);
        }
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
        if result.as_ref().is_ok_and(|q| {
            q.external.external_id.starts_with("routing-clarification-")
                || q.external.external_id.starts_with("intent-clarification-")
                || (factory_protocol::directs::DirectIntent::from_permission(&q.external)
                    .is_some_and(|intent| intent.enqueue)
                    && body.answer["decision"] == "once")
        }) {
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
        if value
            .external
            .external_id
            .starts_with("intent-clarification-")
        {
            answer_intent_clarification(tx, &mut value, body)?;
            return Ok(value);
        }
        if value
            .external
            .external_id
            .starts_with("routing-clarification-")
            && super::routing::answer_clarification(tx, &mut value, body)?
        {
            return Ok(value);
        }
        let command = super::command_storage::load(tx, value.command_id)?;
        if super::agent_handoff::is_request(&value.external) {
            return Err(StoreError::Invalid("Die Factory prüft diese Übergabe selbst. Blocker beheben und das Übergabe-Tool erneut ausführen."));
        }
        if super::tasks::deletion_stop_requested(tx, command.id)?
            || super::controls::load(tx, command.stream_id)?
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
                return Err(StoreError::Invalid(
                    "Each Intent proposed in a chat requires individual approval",
                ));
            }
            if body.answer["decision"] == "once" {
                super::directs::save_approved_intent(
                    tx,
                    &command,
                    &value,
                    &intent,
                    body.request_id,
                )?;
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
                super::work::command_access(
                    tx,
                    value.command_id,
                    runner,
                    body.ownership_epoch,
                    true,
                )?;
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
                if matches!(
                    value.state,
                    QuestionState::Answered | QuestionState::Rejected
                ) {
                    clear_answer_images(tx, id)?;
                }
                Ok(value)
            },
        )
    }
}

mod clarifications;
use clarifications::*;
pub(super) use clarifications::{
    clarification_answer, clarification_text, close_intent_clarifications,
    pending_intent_clarifications, request_clarification, valid_clarification,
};

fn empty_inventory(present: bool, kind: CommandKind, state: CommandState) -> bool {
    !present && kind == CommandKind::RunAgent && state != CommandState::Pending
}
