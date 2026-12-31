use super::*;
use base64::Engine as _;
use factory_protocol::intent_history::{
    self, ComposerMode, Input, InputPage, InputReceipt, SubmitInput,
};

/// All mutations share the Store's writer transaction with command admission,
/// completion and scheduler transitions. A stale UI never chooses the owner.
impl Store {
    pub fn submit_intent_input(
        &self,
        id: TicketId,
        body: SubmitInput,
        supported: &[RunnerId],
    ) -> Result<InputReceipt> {
        let result = self.mutate::<bool>(
            body.request_id,
            &format!("intent.input/{id}"),
            &body,
            |tx| Self::submit_intent_input_in(tx, id, &body, supported, None),
        );
        result?;
        // The immutable request journal owns idempotency, while the normalized
        // inbox owns receipt data. Do not duplicate the requirement or timestamps
        // into another request document.
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let (sequence,accepted_unix_ms)=db.query_row("SELECT i.sequence,i.accepted_ms FROM intent_inputs i
            JOIN session_prompt_queue q ON q.sequence=i.sequence WHERE i.ticket_id=$1 AND q.request_id=$2",
            params![id.to_string(),body.request_id.to_string()],|r|Ok((r.get(0)?,r.get(1)?)))?;
        Ok(InputReceipt {
            sequence,
            request_id: body.request_id,
            ticket_id: id,
            accepted_unix_ms,
        })
    }

    pub(super) fn submit_intent_input_in(
        tx: &Transaction<'_>,
        id: TicketId,
        body: &SubmitInput,
        supported: &[RunnerId],
        target: Option<CommandId>,
    ) -> Result<bool> {
        let ticket = super::relational::load_ticket(tx, id)?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM deleted_intents WHERE ticket_id=$1)",
            [id.to_string()],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(StoreError::WorkConflict);
        }
        let input = PromptSession {
            request_id: body.request_id,
            prompt: body.prompt.clone(),
            images: body.images.clone(),
            files: body.files.clone(),
        };
        super::manual_sessions::validate_prompt(&input)?;
        if !matches!(
            body.delivery,
            PromptDelivery::Steer | PromptDelivery::Interrupt
        ) {
            return Err(StoreError::Invalid(
                "Intent input requires next-step or explicit interrupt delivery",
            ));
        }
        let command = ticket
            .execution_command
            .map(|c| super::command_storage::load(tx, c))
            .transpose()?
            .filter(|c| c.kind == CommandKind::RunAgent && is_implementer(c));
        // Even a Pending command may already be in the Runner's hands.
        // Never mutate its input snapshot after queueing: use its inbox.
        let sealed = if let Some(c) = &command {
            tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM session_prompt_queue_seals WHERE command_id=$1)",
                [c.id.to_string()],
                |r| r.get::<_, bool>(0),
            )?
        } else {
            false
        };
        let active = input_inbox(
            ticket.status,
            command.as_ref(),
            sealed,
            body.delivery,
            target,
            supported,
        )?;
        if let Some(command) = active {
            let owner = super::work::stream(tx, command.stream_id)?;
            if owner.project_id != ticket.project_id
                || owner.runner_id != command.runner_id
                || owner.ownership_epoch != command.ownership_epoch
            {
                return Err(StoreError::WorkConflict);
            }
            if command.agent_spec.as_ref().is_none_or(|s| !s.discussion) {
                super::agent_handoff::supersede_for_native_input(tx, command.session_root())?;
            }
        }
        let sequence =
            super::workflow_storage::insert_prompt(tx, active.map(|c| c.id), &input, None)?;
        super::statistics::user_prompt(tx, body.request_id, "intent", &id.to_string())?;
        let accepted_unix_ms = super::super::unix_ms();
        tx.execute(
            "INSERT INTO intent_inputs(sequence,ticket_id,accepted_ms) VALUES($1,$2,$3)",
            params![sequence, id.to_string(), accepted_unix_ms],
        )?;
        if let Some(command) = active {
            tx.execute(RECORD_RUN, params![sequence, command.id.to_string(), false])?;
            tx.execute("INSERT INTO session_prompt_deliveries(sequence,operation_id,requested) VALUES($1,$2,$3)",
                    params![sequence,body.request_id.to_string(),if body.delivery==PromptDelivery::Interrupt {"interrupt"} else {"steer"}])?;
            tx.wake_command_on_commit(command.runner_id, command.id);
        }
        event(
            tx,
            "intent.input_accepted",
            id.to_string(),
            &sequence.to_string(),
        )?;
        Ok(true)
    }

    pub fn intent_inputs(&self, id: TicketId, before: Option<u64>) -> Result<InputPage> {
        if before.is_some_and(|v| v > i64::MAX as u64) {
            return Err(StoreError::Invalid("Invalid input cursor"));
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db.read_transaction()?;
        Self::intent_inputs_read(&db, id, before, false)
    }

    pub(super) fn intent_inputs_read(
        db: &Transaction<'_>,
        id: TicketId,
        before: Option<u64>,
        complete: bool,
    ) -> Result<InputPage> {
        let mut query=db.prepare("SELECT i.sequence,q.request_id,q.command_id,i.accepted_ms,i.delivered_ms,i.processed_ms,q.prompt_utf8
            FROM intent_inputs i JOIN session_prompt_queue q ON q.sequence=i.sequence
            WHERE i.ticket_id=$1 AND i.sequence<$2 ORDER BY i.sequence DESC LIMIT $3")?;
        let mut entries = query
            .query_map(
                params![
                    id.to_string(),
                    before.unwrap_or(i64::MAX as u64),
                    if complete { i64::MAX } else { 26 }
                ],
                |r| {
                    let request: String = r.get(1)?;
                    let command: Option<String> = r.get(2)?;
                    Ok(Input {
                        sequence: r.get(0)?,
                        request_id: request.parse().map_err(|_| pg::Error::Conversion)?,
                        command_id: command
                            .map(|s| s.parse().map_err(|_| pg::Error::Conversion))
                            .transpose()?,
                        accepted_unix_ms: r.get(3)?,
                        delivered_unix_ms: r.get(4)?,
                        processed_unix_ms: r.get(5)?,
                        prompt: String::from_utf8(r.get(6)?).map_err(|_| pg::Error::Conversion)?,
                        attachments: vec![],
                        images: vec![],
                    })
                },
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        let next_before = if !complete && entries.len() > 25 {
            entries.pop();
            entries.last().map(|e| e.sequence)
        } else {
            None
        };
        if !entries.is_empty() {
            let sequences = entries
                .iter()
                .map(|i| i.sequence.to_string())
                .collect::<Vec<_>>();
            let mut query=db.prepare("SELECT a.sequence,a.kind,a.name,a.mime,b.content FROM session_prompt_queue_attachments a
                LEFT JOIN input_blobs b ON b.digest=a.blob_digest AND a.kind='image'
                WHERE a.sequence=ANY($1::text[]::bigint[]) ORDER BY a.sequence,a.kind,a.position")?;
            for row in query.query_map([sequences], |r| {
                Ok((
                    r.get::<_, u64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<Vec<u8>>>(4)?,
                ))
            })? {
                let (sequence, kind, name, mime, bytes) = row?;
                if let Some(input) = entries.iter_mut().find(|i| i.sequence == sequence) {
                    history_attachment(input, &kind, name, mime, bytes)?;
                }
            }
        }
        drop(query);
        Ok(InputPage {
            entries,
            next_before,
        })
    }
}

fn input_inbox<'a>(
    status: TicketState,
    command: Option<&'a RunnerCommand>,
    sealed: bool,
    delivery: PromptDelivery,
    target: Option<CommandId>,
    supported: &[RunnerId],
) -> Result<Option<&'a RunnerCommand>> {
    let active = match intent_history::admission(status, command.map(|c| c.state), sealed) {
        intent_history::Admission::Reject => return Err(StoreError::WorkConflict),
        intent_history::Admission::Initial => None,
        intent_history::Admission::Inbox => command,
    };
    if delivery == PromptDelivery::Interrupt
        && (intent_history::composer_mode(status) != ComposerMode::Interject
            || active.is_none_or(|c| c.state != CommandState::Accepted))
    {
        return Err(StoreError::WorkConflict);
    }
    if target.is_some() && target != active.map(|c| c.id) {
        return Err(StoreError::WorkConflict);
    }
    if active.is_some_and(|c| !supported.contains(&c.runner_id)) {
        return Err(StoreError::Invalid(
            "Runner does not support next-model-step prompt delivery",
        ));
    }
    Ok(active)
}

fn history_attachment(
    input: &mut Input,
    kind: &str,
    name: String,
    mime: String,
    bytes: Option<Vec<u8>>,
) -> Result<()> {
    if kind == "image" {
        input.images.push(PromptImage {
            name,
            mime,
            data: base64::engine::general_purpose::STANDARD
                .encode(bytes.ok_or(StoreError::Internal)?),
        });
    } else {
        input.attachments.push(name);
    }
    Ok(())
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/intent_inputs/support/stateless_history_attachment_keeps_images_instead_of_reducing_them_to_names.rs"));

const INITIAL_INPUTS: &str = "SELECT q.sequence,q.request_id,q.prompt_utf8,i.accepted_ms FROM intent_inputs i
        JOIN session_prompt_queue q ON q.sequence=i.sequence LEFT JOIN commands c ON c.id=q.command_id
        WHERE i.ticket_id=$1 AND i.processed_ms IS NULL AND (q.command_id IS NULL OR c.state IN ('succeeded','failed'))
          AND NOT EXISTS(SELECT 1 FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$2)
          AND NOT EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=i.sequence AND d.actual='cancelled')
         ORDER BY q.sequence";
const CLAIM_UNASSIGNED: &str =
    "UPDATE session_prompt_queue SET command_id=$1 WHERE sequence=$2 AND command_id IS NULL";
const RECORD_RUN: &str =
    "INSERT INTO intent_input_runs(sequence,command_id,initial_input) VALUES($1,$2,$3)";

fn append_requirement(spec: &mut AgentSpec, at: u64, input: PromptSession) {
    spec.user_prompt.get_or_insert_with(|| spec.prompt.clone());
    spec.prompt.push_str(&format!(
        "\n\nAdditional Intent requirement ({at}):\n{}",
        input.prompt
    ));
    spec.images.extend(input.images);
    spec.files.extend(input.files);
}

pub(super) fn bind_initial(
    tx: &Transaction<'_>,
    ticket: TicketId,
    command: &mut RunnerCommand,
) -> Result<bool> {
    let rows = tx
        .prepare(INITIAL_INPUTS)?
        .query_map(params![ticket.to_string(), command.id.to_string()], |r| {
            Ok((
                r.get::<_, u64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, u64>(3)?,
            ))
        })?
        .collect::<pg::Result<Vec<_>>>()?;
    let changed = !rows.is_empty();
    for (sequence, request, text, at) in rows {
        let input =
            super::workflow_storage::load_queued_prompt(tx, Some((sequence, request, text)))?
                .ok_or(StoreError::Internal)?;
        let spec = command.agent_spec.as_mut().ok_or(StoreError::Internal)?;
        append_requirement(spec, at, input.input);
        tx.execute(CLAIM_UNASSIGNED, params![command.id.to_string(), sequence])?;
        tx.execute(RECORD_RUN, params![sequence, command.id.to_string(), true])?;
    }
    Ok(changed)
}

const DELIVER_INITIAL: &str = "UPDATE intent_inputs i SET delivered_ms=COALESCE(delivered_ms,$2)
    FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$1 AND r.initial_input AND i.delivered_ms IS NULL";
const PROCESS_DELIVERED: &str = "UPDATE intent_inputs i SET processed_ms=COALESCE(processed_ms,$2)
    FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$1 AND i.delivered_ms IS NOT NULL AND i.processed_ms IS NULL";

fn receipt_updates(command: &RunnerCommand) -> &'static [&'static str] {
    if implementation_complete(command) {
        return &[DELIVER_INITIAL, PROCESS_DELIVERED];
    }
    let started = command.state != CommandState::Pending
        && command.agent_progress.as_ref().is_some_and(|p| {
            matches!(
                p.phase,
                AgentPhase::Running | AgentPhase::WaitingInput | AgentPhase::Succeeded
            )
        });
    if started {
        &[DELIVER_INITIAL]
    } else {
        &[]
    }
}

pub(super) fn observe(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    for &update in receipt_updates(command) {
        tx.execute(
            update,
            params![command.id.to_string(), super::super::unix_ms()],
        )?;
    }
    Ok(())
}

const REVIEW_READY: &str = "SELECT NOT EXISTS(SELECT 1 FROM intent_inputs i
        WHERE (EXISTS(SELECT 1 FROM intent_input_commands own WHERE own.command_id=$1 AND own.ticket_id=i.ticket_id)
            OR EXISTS(SELECT 1 FROM intent_input_runs r WHERE r.sequence=i.sequence AND r.command_id=$1))
          AND i.processed_ms IS NULL
          AND NOT EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=i.sequence AND d.actual='cancelled'))";

pub(super) fn review_ready(tx: &Connection, command: CommandId) -> Result<bool> {
    Ok(tx.query_row(REVIEW_READY, [command.to_string()], |r| r.get::<_, bool>(0))?)
}

pub(super) fn requirements(tx: &Connection, command: CommandId) -> Result<serde_json::Value> {
    let rows=tx.prepare("SELECT i.accepted_ms,q.prompt_utf8 FROM intent_inputs i
        JOIN session_prompt_queue q ON q.sequence=i.sequence
        WHERE EXISTS(SELECT 1 FROM intent_input_commands own WHERE own.command_id=$1 AND own.ticket_id=i.ticket_id)
          AND NOT EXISTS(SELECT 1 FROM session_prompt_deliveries d WHERE d.sequence=i.sequence AND d.actual='cancelled')
        ORDER BY i.sequence")?
        .query_map([command.to_string()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,Vec<u8>>(1)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let requirements = rows
        .into_iter()
        .map(|(at, bytes)| {
            let prompt = String::from_utf8(bytes).map_err(|_| StoreError::Internal)?;
            Ok(serde_json::json!({"accepted_unix_ms":at,"user":prompt}))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(serde_json::Value::Array(requirements))
}

#[cfg(test)]
#[path = "../../tests/unit/store/intent_inputs/tests.rs"]
mod tests;
