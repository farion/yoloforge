//! Typed Runner question snapshot and reply receipts.
//!
//! Native question payloads are decomposed into fixed columns and ordered
//! relations. Transport objects exist only at this boundary: nothing here is a
//! generic object/array node tree, and no payload is copied into command_nodes.
use super::Record;
use anyhow::{bail, ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(super) const DDL: &str = include_str!("question_receipts.sql");

// Value equality treats -0.0 and +0.0 as equal. Compare canonical transport
// bytes in memory at immutable and lossless boundaries; never persist them.
fn exact(value: &impl Serialize) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&serde_json::to_value(value)?)?)
}

/// Exact mirror of the closed receipt contract in `crate::questions`.
///
/// Those fields are private to their module. `deny_unknown_fields` and the
/// round-trip proof in [`save`] turn any future receipt attribute into an
/// explicit error instead of silent data loss.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiptFields {
    question: Question,
    delivery_request: RequestId,
    state: Option<QuestionState>,
    reported: bool,
    #[serde(default)]
    answered_at_ms: Option<u64>,
    #[serde(default)]
    reply_started_at_ms: Option<u64>,
    #[serde(default)]
    continuation_prompt: Option<String>,
}

impl ReceiptFields {
    fn of(receipt: &crate::questions::Receipt) -> Result<Self> {
        serde_json::from_value(serde_json::to_value(receipt)?).context(
            "Runner reply receipt has an unsupported attribute; extend the typed receipt storage first",
        )
    }
    fn receipt(self) -> Result<crate::questions::Receipt> {
        Ok(serde_json::from_value(serde_json::to_value(self)?)?)
    }
}

fn kind_name(kind: QuestionKind) -> &'static str {
    match kind {
        QuestionKind::Form => "form",
        QuestionKind::Permission => "permission",
    }
}

fn parse_kind(raw: &str) -> Result<QuestionKind> {
    Ok(match raw {
        "form" => QuestionKind::Form,
        "permission" => QuestionKind::Permission,
        other => bail!("Unsupported question kind {other:?}; restore the original journal"),
    })
}

fn state_name(state: QuestionState) -> &'static str {
    match state {
        QuestionState::Pending => "pending",
        QuestionState::AnswerQueued => "answer_queued",
        QuestionState::Answered => "answered",
        QuestionState::Unknown => "unknown",
        QuestionState::Rejected => "rejected",
    }
}

fn parse_state(raw: &str) -> Result<QuestionState> {
    Ok(match raw {
        "pending" => QuestionState::Pending,
        "answer_queued" => QuestionState::AnswerQueued,
        "answered" => QuestionState::Answered,
        "unknown" => QuestionState::Unknown,
        "rejected" => QuestionState::Rejected,
        other => bail!("Unsupported question state {other:?}; restore the original journal"),
    })
}

fn parse_u64(raw: Option<String>) -> Result<Option<u64>> {
    raw.map(|value| {
        value
            .parse::<u64>()
            .with_context(|| format!("Unsupported unsigned journal number {value:?}"))
    })
    .transpose()
}

fn required_u64(raw: String) -> Result<u64> {
    raw.parse::<u64>()
        .with_context(|| format!("Unsupported unsigned journal number {raw:?}"))
}

fn marker(row: &Row<'_>, name: &str) -> Result<bool> {
    Ok(row.get::<_, Option<i64>>(name)?.is_some())
}

/// One closed native value in its exact scalar shape. `kind` selects which
/// column is authoritative; string selections live in an ordered relation.
#[derive(Default)]
struct Scalar {
    kind: &'static str,
    text: Option<String>,
    boolean: Option<i64>,
    signed: Option<i64>,
    unsigned: Option<String>,
    real: Option<f64>,
    negative_zero: bool,
}

impl Scalar {
    fn text(value: String) -> Self {
        Self { kind: "text", text: Some(value), ..Self::default() }
    }
    fn boolean(value: bool) -> Self {
        Self { kind: "boolean", boolean: Some(i64::from(value)), ..Self::default() }
    }
    fn selections() -> Self {
        Self { kind: "selections", ..Self::default() }
    }
    fn number(value: &serde_json::Number) -> Result<Self> {
        if let Some(signed) = value.as_i64() {
            return Ok(Self { kind: "signed", signed: Some(signed), ..Self::default() });
        }
        if let Some(unsigned) = value.as_u64() {
            return Ok(Self { kind: "unsigned", unsigned: Some(unsigned.to_string()), ..Self::default() });
        }
        Ok(Self {
            kind: "real",
            real: Some(value.as_f64().context("Unsupported journal number")?),
            negative_zero: value.as_f64().is_some_and(|v| v == 0.0 && v.is_sign_negative()),
            ..Self::default()
        })
    }
    fn kind(&self) -> Option<&'static str> {
        (!self.kind.is_empty()).then_some(self.kind)
    }
}

fn restored_real(row: &Row<'_>, prefix: &str) -> Result<Option<f64>> {
    let real: Option<f64> = row.get(format!("{prefix}_real").as_str())?;
    let negative: bool = row.get(format!("{prefix}_negative_zero").as_str())?;
    if negative {
        ensure!(real == Some(0.0), "Negative-zero marker requires a zero real value");
        Ok(Some(-0.0))
    } else {
        Ok(real)
    }
}

fn native_value(value: &NativeFormValue) -> Result<(Scalar, Vec<String>)> {
    Ok(match value {
        NativeFormValue::Text(text) => (Scalar::text(text.clone()), Vec::new()),
        NativeFormValue::Boolean(flag) => (Scalar::boolean(*flag), Vec::new()),
        NativeFormValue::Number(number) => (Scalar::number(number)?, Vec::new()),
        NativeFormValue::Selections(items) => (Scalar::selections(), items.clone()),
    })
}

fn native_number(value: &NativeFormNumber) -> Result<Scalar> {
    match value {
        NativeFormNumber::Number(number) => Scalar::number(number),
        NativeFormNumber::Special(number) => Ok(Scalar::text(
            match number {
                NativeSpecialNumber::Infinity => "Infinity",
                NativeSpecialNumber::NegativeInfinity => "-Infinity",
                NativeSpecialNumber::NaN => "NaN",
            }
            .into(),
        )),
    }
}

fn scalar_value(
    kind: &str,
    text: Option<String>,
    boolean: Option<i64>,
    signed: Option<i64>,
    unsigned: Option<String>,
    real: Option<f64>,
) -> Result<serde_json::Value> {
    Ok(match kind {
        "text" => serde_json::Value::String(text.context("Text value is missing")?),
        "boolean" => serde_json::Value::Bool(boolean.context("Boolean value is missing")? != 0),
        "signed" => serde_json::Value::Number(signed.context("Signed value is missing")?.into()),
        "unsigned" => serde_json::Value::Number(
            required_u64(unsigned.context("Unsigned value is missing")?)?.into(),
        ),
        "real" => serde_json::Value::Number(
            serde_json::Number::from_f64(real.context("Real value is missing")?)
                .context("Non-finite real value in journal")?,
        ),
        other => bail!("Unsupported journal value kind {other:?}; restore the original journal"),
    })
}

fn decode_native_value(
    kind: &str,
    text: Option<String>,
    boolean: Option<i64>,
    signed: Option<i64>,
    unsigned: Option<String>,
    real: Option<f64>,
    selections: Vec<String>,
) -> Result<NativeFormValue> {
    if kind == "selections" {
        return Ok(NativeFormValue::Selections(selections));
    }
    ensure!(
        selections.is_empty(),
        "Scalar question value carries selection rows; restore the original journal"
    );
    Ok(serde_json::from_value(scalar_value(kind, text, boolean, signed, unsigned, real)?)?)
}

fn decode_native_number(
    kind: &str,
    text: Option<String>,
    boolean: Option<i64>,
    signed: Option<i64>,
    unsigned: Option<String>,
    real: Option<f64>,
) -> Result<NativeFormNumber> {
    Ok(serde_json::from_value(scalar_value(kind, text, boolean, signed, unsigned, real)?)?)
}

fn field_kind(kind: &NativeFormFieldKind) -> &'static str {
    match kind {
        NativeFormFieldKind::String => "string",
        NativeFormFieldKind::Number => "number",
        NativeFormFieldKind::Integer => "integer",
        NativeFormFieldKind::Boolean => "boolean",
        NativeFormFieldKind::Multiselect => "multiselect",
        NativeFormFieldKind::External => "external",
    }
}

fn parse_field_kind(raw: &str) -> Result<NativeFormFieldKind> {
    Ok(match raw {
        "string" => NativeFormFieldKind::String,
        "number" => NativeFormFieldKind::Number,
        "integer" => NativeFormFieldKind::Integer,
        "boolean" => NativeFormFieldKind::Boolean,
        "multiselect" => NativeFormFieldKind::Multiselect,
        "external" => NativeFormFieldKind::External,
        other => bail!("Unsupported native form field type {other:?}; restore the original journal"),
    })
}

fn comparison_name(comparison: &NativeFormComparison) -> &'static str {
    match comparison {
        NativeFormComparison::Eq => "eq",
        NativeFormComparison::Neq => "neq",
    }
}

fn parse_comparison(raw: &str) -> Result<NativeFormComparison> {
    Ok(match raw {
        "eq" => NativeFormComparison::Eq,
        "neq" => NativeFormComparison::Neq,
        other => bail!("Unsupported form comparison {other:?}; restore the original journal"),
    })
}

// ============================================================================
// Save
// ============================================================================

/// Replace this command's typed question details inside the caller's
/// transaction. Any unsupported attribute aborts the save, so the command and
/// its original questions remain unchanged.
pub(super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let command = record.command.id.to_string();
    let session = record.command.session_id();
    let old_payloads = load_payloads(tx, &command)?;
    let old_snapshot = load_snapshot(tx, &command, &old_payloads)?;
    let old_replies = load_replies(tx, &command, &old_payloads)?;
    if let Some(old) = &old_snapshot {
        let Some(new) = &record.question_snapshot else {
            bail!("Command {command}: a stale command save cannot remove its question snapshot; reload the committed command before retrying");
        };
        ensure!(
            old.session == session,
            "Command {command}: question session identity changed from {:?} to {session:?}; restore the original command before retrying",
            old.session
        );
        for previous in &old.questions {
            if let Some(current) = new.iter().find(|q| q.external_id == previous.external_id) {
                ensure!(
                    current.kind == previous.kind,
                    "Command {command}, question {}: kind changed from {} to {}; restore the original question before retrying",
                    previous.external_id,
                    kind_name(previous.kind),
                    kind_name(current.kind)
                );
            }
        }
    }
    for (request, old) in &old_replies {
        let new = record.replies.get(request).with_context(|| {
            format!("Command {command}, reply {request}: a stale command save cannot remove a committed reply; reload the committed command before retrying")
        })?;
        ensure!(
            exact(&ReceiptFields::of(old)?.question)? == exact(&ReceiptFields::of(new)?.question)?,
            "Command {command}, reply {request}: question kind, external identity, session or payload changed; restore the original receipt before retrying"
        );
    }

    tx.execute("DELETE FROM question_payloads WHERE command_id=?1", [&command])?;
    tx.execute("DELETE FROM question_snapshot_items WHERE command_id=?1", [&command])?;
    tx.execute("DELETE FROM question_replies WHERE command_id=?1", [&command])?;
    tx.execute("DELETE FROM question_snapshots WHERE command_id=?1", [&command])?;

    if let Some(snapshot) = &record.question_snapshot {
        tx.execute(
            "INSERT INTO question_snapshots(command_id,session_id) VALUES(?1,?2)",
            params![command, session],
        )?;
        for (position, question) in snapshot.iter().enumerate() {
            let position = position as i64;
            let payload = save_payload(
                tx,
                &command,
                "snapshot",
                position,
                &question.external_id,
                question.kind,
                &session,
                &question.payload,
            )?;
            tx.execute(
                "INSERT INTO question_snapshot_items(command_id,position,external_id,kind,payload_id)
                 VALUES(?1,?2,?3,?4,?5)",
                params![command, position, question.external_id, kind_name(question.kind), payload],
            )?;
        }
    }

    for (position, (request, receipt)) in record.replies.iter().enumerate() {
        let fields = ReceiptFields::of(receipt)
            .with_context(|| format!("Command {command}, reply {request}"))?;
        let question = &fields.question;
        let payload = save_payload(
            tx,
            &command,
            "reply",
            position as i64,
            &question.external.external_id,
            question.external.kind,
            &question.session_id,
            &question.external.payload,
        )?;
        let answer = match &question.answer {
            None => None,
            Some(value) => Some(parse_answer(value).with_context(|| {
                format!("Command {command}, reply {request}, question {}", question.id)
            })?),
        };
        tx.execute(
            "INSERT INTO question_replies(command_id,request_id,payload_id,delivery_request,state,
                reported,answered_at_ms,reply_started_at_ms,continuation_prompt,question_id,
                question_command_id,session_id,orchestration_note,revision,question_state,
                answer_present,answer_request,external_id,kind)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",
            params![
                command,
                request.to_string(),
                payload,
                fields.delivery_request.to_string(),
                fields.state.map(state_name),
                i64::from(fields.reported),
                fields.answered_at_ms.map(|value| value.to_string()),
                fields.reply_started_at_ms.map(|value| value.to_string()),
                fields.continuation_prompt,
                question.id.to_string(),
                question.command_id.to_string(),
                question.session_id,
                question.orchestration_note,
                question.update_seq.0.to_string(),
                state_name(question.state),
                i64::from(answer.is_some()),
                question.answer_request.map(|value| value.to_string()),
                question.external.external_id,
                kind_name(question.external.kind),
            ],
        )?;
        if let Some(answer) = answer {
            save_reply_answer(tx, &command, &request.to_string(), &answer)?;
        }
    }

    // Prove the typed codec before the caller commits. A future contract
    // attribute must fail here, never disappear from the journal.
    let (snapshot, replies) = load(tx, record.command.id)?;
    ensure!(
        exact(&snapshot)? == exact(&record.question_snapshot)?,
        "Command {command}: question snapshot is not losslessly representable; extend the typed adapter before saving"
    );
    ensure!(
        replies.len() == record.replies.len(),
        "Command {command}: reply receipt count changed during storage"
    );
    for (request, receipt) in &record.replies {
        let restored = replies
            .get(request)
            .with_context(|| format!("Command {command}, reply {request}: receipt missing after storage"))?;
        ensure!(
            exact(restored)? == exact(receipt)?,
            "Command {command}, reply {request}: receipt is not losslessly representable; extend the typed adapter before saving"
        );
    }
    Ok(())
}

fn parse_answer(value: &serde_json::Value) -> Result<NativeFormAnswer> {
    let answer: NativeFormAnswer = serde_json::from_value(value.clone()).map_err(|_| {
        anyhow::anyhow!(
            "Unsupported answer shape; only scalar or string-selection field values have a typed adapter"
        )
    })?;
    ensure!(
        exact(&answer)? == exact(value)?,
        "Answer cannot be represented losslessly; add a typed adapter before saving"
    );
    Ok(answer)
}

fn save_payload(
    tx: &Transaction<'_>,
    command: &str,
    origin: &str,
    position: i64,
    external_id: &str,
    kind: QuestionKind,
    session: &str,
    raw: &serde_json::Value,
) -> Result<i64> {
    let what = || format!("Command {command}, question {external_id} ({})", kind_name(kind));
    let payload = NativeQuestionPayload::from_wire(raw)
        .map_err(|error| anyhow::anyhow!("{}: {error}", what()))?;
    if let Some(id) = &payload.id {
        ensure!(
            id == external_id,
            "{}: native question id {id:?} conflicts with its recorded external identity; reconcile the original question before retrying",
            what()
        );
    }
    if let Some(owner) = &payload.session_id {
        ensure!(
            owner == session,
            "{}: native session {owner:?} conflicts with its recorded session {session:?}; reconcile the original question before retrying",
            what()
        );
    }
    let state = payload.state.as_ref();
    let status = state.map(|state| match state {
        NativeFormState::Pending => "pending",
        NativeFormState::Answered { .. } => "answered",
        NativeFormState::Cancelled { .. } => "cancelled",
    });
    let state_message = match state {
        Some(NativeFormState::Cancelled { message }) => message.as_deref(),
        _ => None,
    };
    let metadata = payload.metadata.as_ref();
    let handoff = metadata.and_then(|metadata| metadata.factory_handoff.as_ref());
    let direct = metadata.and_then(|metadata| metadata.direct_intent.as_ref());
    let tool = metadata.and_then(|metadata| metadata.tool.as_ref());
    let source = payload.source.as_ref();
    tx.execute(
        "INSERT INTO question_payloads(command_id,origin,origin_position,
            native_id_present,native_session_present,title,description,fields_present,
            legacy_questions_present,state_present,state_status,state_message,state_answer_present,
            metadata_present,factory_handoff_present,handoff_requested_intent_id,direct_intent_present,
            direct_intent_title,direct_intent_prompt,direct_intent_enqueue,permission_action,
            resources_present,save_present,source_present,source_type,source_id,source_message_id,
            message,clarification_ticket_id,clarification_source_command,clarification_stage,
            metadata_kind,metadata_tool_present,metadata_tool_id,metadata_tool_message_id)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,
            ?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35)",
        params![
            command,
            origin,
            position,
            payload.id.as_ref().map(|_| 1i64),
            payload.session_id.as_ref().map(|_| 1i64),
            payload.title,
            payload.description,
            payload.fields.as_ref().map(|_| 1i64),
            payload.questions.as_ref().map(|_| 1i64),
            payload.state.as_ref().map(|_| 1i64),
            status,
            state_message,
            matches!(state, Some(NativeFormState::Answered { .. })).then_some(1i64),
            metadata.map(|_| 1i64),
            handoff.map(|_| 1i64),
            handoff.and_then(|handoff| handoff.intent_id.as_deref()),
            direct.map(|_| 1i64),
            direct.map(|intent| intent.title.as_str()),
            direct.map(|intent| intent.prompt.as_str()),
            direct.map(|intent| i64::from(intent.enqueue)),
            payload.action.as_deref(),
            payload.resources.as_ref().map(|_| 1i64),
            payload.save.as_ref().map(|_| 1i64),
            source.map(|_| 1i64),
            source.map(|_| "tool"),
            source.map(|source| source.id.as_str()),
            source.map(|source| source.message_id.as_str()),
            payload.message.as_deref(),
            payload.ticket_id.as_deref(),
            payload.source_command_id.as_deref(),
            payload.stage.as_deref(),
            metadata.and_then(|metadata| metadata.kind.as_deref()),
            tool.map(|_| 1i64),
            tool.map(|tool| tool.id.as_str()),
            tool.map(|tool| tool.message_id.as_str()),
        ],
    )?;
    let payload_id = tx.last_insert_rowid();
    if let Some(fields) = &payload.fields {
        save_fields(tx, payload_id, fields).with_context(what)?;
    }
    if let Some(questions) = &payload.questions {
        save_legacy_questions(tx, payload_id, questions).with_context(what)?;
    }
    if let Some(NativeFormState::Answered { answer }) = state {
        save_native_answer(tx, payload_id, answer).with_context(what)?;
    }
    if let Some(resources) = &payload.resources {
        for (resource_position, resource) in resources.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_permission_resources(payload_id,resource_position,resource)
                 VALUES(?1,?2,?3)",
                params![payload_id, resource_position as i64, resource],
            )?;
        }
    }
    if let Some(patterns) = &payload.save {
        for (pattern_position, pattern) in patterns.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_permission_save_patterns(payload_id,pattern_position,pattern)
                 VALUES(?1,?2,?3)",
                params![payload_id, pattern_position as i64, pattern],
            )?;
        }
    }
    Ok(payload_id)
}

fn save_fields(tx: &Transaction<'_>, payload_id: i64, fields: &[NativeFormField]) -> Result<()> {
    for (field_position, field) in fields.iter().enumerate() {
        let field_position = field_position as i64;
        let (default, default_selections) = match &field.default {
            None => (Scalar::default(), Vec::new()),
            Some(value) => {
                let (scalar, selections) = native_value(value)?;
                (scalar, selections)
            }
        };
        let minimum = field.minimum.as_ref().map(native_number).transpose()?.unwrap_or_default();
        let maximum = field.maximum.as_ref().map(native_number).transpose()?.unwrap_or_default();
        tx.execute(
            "INSERT INTO question_form_fields(payload_id,field_position,field_key,field_type,title,
                description,required,hidden,conditions_present,string_format,min_length,max_length,
                pattern,placeholder,default_value_kind,default_value_text,default_value_boolean,
                default_value_signed,default_value_unsigned,default_value_real,options_present,
                custom,minimum_kind,minimum_text,minimum_boolean,minimum_signed,minimum_unsigned,
                minimum_real,maximum_kind,maximum_text,maximum_boolean,maximum_signed,
                maximum_unsigned,maximum_real,min_items,max_items,url,
                default_value_negative_zero,minimum_negative_zero,maximum_negative_zero)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,
                ?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36,?37,?38,?39,?40)",
            params![
                payload_id,
                field_position,
                field.key,
                field_kind(&field.kind),
                field.title,
                field.description,
                field.required.map(i64::from),
                field.hidden.map(i64::from),
                field.when.as_ref().map(|_| 1i64),
                field.format,
                field.min_length.map(|value| value.to_string()),
                field.max_length.map(|value| value.to_string()),
                field.pattern,
                field.placeholder,
                default.kind(),
                default.text,
                default.boolean,
                default.signed,
                default.unsigned,
                default.real,
                field.options.as_ref().map(|_| 1i64),
                field.custom.map(i64::from),
                minimum.kind(),
                minimum.text,
                minimum.boolean,
                minimum.signed,
                minimum.unsigned,
                minimum.real,
                maximum.kind(),
                maximum.text,
                maximum.boolean,
                maximum.signed,
                maximum.unsigned,
                maximum.real,
                field.min_items.map(|value| value.to_string()),
                field.max_items.map(|value| value.to_string()),
                field.url,
                default.negative_zero,
                minimum.negative_zero,
                maximum.negative_zero,
            ],
        )?;
        if let Some(options) = &field.options {
            for (option_position, option) in options.iter().enumerate() {
                tx.execute(
                    "INSERT INTO question_form_options(payload_id,field_position,option_position,
                        option_value,label,description) VALUES(?1,?2,?3,?4,?5,?6)",
                    params![
                        payload_id,
                        field_position,
                        option_position as i64,
                        option.value,
                        option.label,
                        option.description
                    ],
                )?;
            }
        }
        if let Some(conditions) = &field.when {
            for (condition_position, condition) in conditions.iter().enumerate() {
                let (scalar, selections) = native_value(&condition.value)?;
                ensure!(
                    selections.is_empty() && scalar.kind != "selections",
                    "Native form conditions require scalar values"
                );
                tx.execute(
                    "INSERT INTO question_form_conditions(payload_id,field_position,
                        condition_position,dependency_key,comparison,expected_value_kind,
                        expected_value_text,expected_value_boolean,expected_value_signed,
                        expected_value_unsigned,expected_value_real,expected_value_negative_zero)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                    params![
                        payload_id,
                        field_position,
                        condition_position as i64,
                        condition.key,
                        comparison_name(&condition.op),
                        scalar.kind,
                        scalar.text,
                        scalar.boolean,
                        scalar.signed,
                        scalar.unsigned,
                        scalar.real,
                        scalar.negative_zero
                    ],
                )?;
            }
        }
        for (selection_position, selection) in default_selections.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_form_default_selections(payload_id,field_position,
                    selection_position,selection) VALUES(?1,?2,?3,?4)",
                params![payload_id, field_position, selection_position as i64, selection],
            )?;
        }
    }
    Ok(())
}

fn save_legacy_questions(
    tx: &Transaction<'_>,
    payload_id: i64,
    questions: &[NativeLegacyQuestion],
) -> Result<()> {
    for (question_position, question) in questions.iter().enumerate() {
        let question_position = question_position as i64;
        tx.execute(
            "INSERT INTO question_legacy_items(payload_id,question_position,header,question_text,
                multiple,custom,options_present) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                payload_id,
                question_position,
                question.header,
                question.question,
                question.multiple.map(i64::from),
                question.custom.map(i64::from),
                question.options.as_ref().map(|_| 1i64)
            ],
        )?;
        if let Some(options) = &question.options {
            for (option_position, option) in options.iter().enumerate() {
                tx.execute(
                    "INSERT INTO question_legacy_options(payload_id,question_position,
                        option_position,label,description) VALUES(?1,?2,?3,?4,?5)",
                    params![
                        payload_id,
                        question_position,
                        option_position as i64,
                        option.label,
                        option.description
                    ],
                )?;
            }
        }
    }
    Ok(())
}

fn save_native_answer(
    tx: &Transaction<'_>,
    payload_id: i64,
    answer: &NativeFormAnswer,
) -> Result<()> {
    for (field_key, value) in answer {
        let (scalar, selections) = native_value(value)?;
        tx.execute(
            "INSERT INTO question_native_answers(payload_id,field_key,answer_value_kind,
                answer_value_text,answer_value_boolean,answer_value_signed,
                answer_value_unsigned,answer_value_real,answer_value_negative_zero) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                payload_id,
                field_key,
                scalar.kind,
                scalar.text,
                scalar.boolean,
                scalar.signed,
                scalar.unsigned,
                scalar.real,
                scalar.negative_zero
            ],
        )?;
        for (selection_position, selection) in selections.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_native_answer_selections(payload_id,field_key,
                    selection_position,selection) VALUES(?1,?2,?3,?4)",
                params![payload_id, field_key, selection_position as i64, selection],
            )?;
        }
    }
    Ok(())
}

fn save_reply_answer(
    tx: &Transaction<'_>,
    command: &str,
    request: &str,
    answer: &NativeFormAnswer,
) -> Result<()> {
    for (field_key, value) in answer {
        let (scalar, selections) = native_value(value)?;
        tx.execute(
            "INSERT INTO question_reply_answer_values(command_id,request_id,field_key,
                answer_value_kind,answer_value_text,answer_value_boolean,answer_value_signed,
                answer_value_unsigned,answer_value_real,answer_value_negative_zero) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                command,
                request,
                field_key,
                scalar.kind,
                scalar.text,
                scalar.boolean,
                scalar.signed,
                scalar.unsigned,
                scalar.real,
                scalar.negative_zero
            ],
        )?;
        for (selection_position, selection) in selections.iter().enumerate() {
            tx.execute(
                "INSERT INTO question_reply_answer_selections(command_id,request_id,field_key,
                    selection_position,selection) VALUES(?1,?2,?3,?4,?5)",
                params![command, request, field_key, selection_position as i64, selection],
            )?;
        }
    }
    Ok(())
}

// ============================================================================
// Load
// ============================================================================

/// One payload fully decoded from its fixed relations. Rendering into the
/// transport object is deferred until the owning item supplies id/session.
struct HydratedPayload {
    id_present: bool,
    session_present: bool,
    title: Option<String>,
    description: Option<String>,
    fields: Option<Vec<NativeFormField>>,
    questions: Option<Vec<NativeLegacyQuestion>>,
    state: Option<NativeFormState>,
    metadata: Option<NativeQuestionMetadata>,
    action: Option<String>,
    resources: Option<Vec<String>>,
    save: Option<Vec<String>>,
    source: Option<NativePermissionSource>,
    message: Option<String>,
    ticket_id: Option<String>,
    source_command_id: Option<String>,
    stage: Option<String>,
}

impl HydratedPayload {
    fn render(&self, external_id: &str, session_id: &str) -> Result<serde_json::Value> {
        let payload = NativeQuestionPayload {
            id: self.id_present.then(|| external_id.to_owned()),
            session_id: self.session_present.then(|| session_id.to_owned()),
            title: self.title.clone(),
            description: self.description.clone(),
            fields: self.fields.clone(),
            questions: self.questions.clone(),
            state: self.state.clone(),
            metadata: self.metadata.clone(),
            action: self.action.clone(),
            resources: self.resources.clone(),
            save: self.save.clone(),
            source: self.source.clone(),
            message: self.message.clone(),
            ticket_id: self.ticket_id.clone(),
            source_command_id: self.source_command_id.clone(),
            stage: self.stage.clone(),
        };
        let value = serde_json::to_value(&payload)?;
        NativeQuestionPayload::from_wire(&value).map_err(|error| {
            anyhow::anyhow!(
                "Stored native question is unsupported: {error}; restore the original journal"
            )
        })?;
        Ok(value)
    }
}

struct StoredSnapshot {
    session: String,
    questions: Vec<ExternalQuestion>,
}

pub(super) fn load(
    db: &Connection,
    id: CommandId,
) -> Result<(Option<Vec<ExternalQuestion>>, BTreeMap<RequestId, crate::questions::Receipt>)> {
    let command = id.to_string();
    let payloads = load_payloads(db, &command)?;
    let snapshot = load_snapshot(db, &command, &payloads)?;
    let replies = load_replies(db, &command, &payloads)?;
    Ok((snapshot.map(|snapshot| snapshot.questions), replies))
}

/// Hydrate every payload of one command with exactly one query per relation.
/// The number of statements is independent of the number of questions.
fn load_payloads(db: &Connection, command: &str) -> Result<BTreeMap<i64, HydratedPayload>> {
    let mut payloads = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT payload_id,native_id_present,native_session_present,title,description,
                fields_present,legacy_questions_present,state_present,state_status,state_message,
                metadata_present,factory_handoff_present,handoff_requested_intent_id,
                direct_intent_present,direct_intent_title,direct_intent_prompt,direct_intent_enqueue,
                permission_action,resources_present,save_present,source_present,source_type,
                source_id,source_message_id,message,clarification_ticket_id,
                clarification_source_command,clarification_stage,
                metadata_kind,metadata_tool_present,metadata_tool_id,metadata_tool_message_id
             FROM question_payloads WHERE command_id=?1 ORDER BY payload_id",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get("payload_id")?;
            let state = if marker(row, "state_present")? {
                Some(match row.get::<_, Option<String>>("state_status")?.as_deref() {
                    Some("pending") => NativeFormState::Pending,
                    Some("answered") => NativeFormState::Answered { answer: NativeFormAnswer::new() },
                    Some("cancelled") => NativeFormState::Cancelled { message: row.get("state_message")? },
                    Some(other) => bail!("Unsupported native question state {other:?}"),
                    None => bail!("Native question state marker without a status"),
                })
            } else {
                None
            };
            let metadata = if marker(row, "metadata_present")? {
                Some(NativeQuestionMetadata {
                    kind: row.get("metadata_kind")?,
                    tool: if marker(row, "metadata_tool_present")? {
                        Some(NativeQuestionTool {
                            id: row.get("metadata_tool_id")?,
                            message_id: row.get("metadata_tool_message_id")?,
                        })
                    } else { None },
                    factory_handoff: marker(row, "factory_handoff_present")?
                        .then(|| {
                            Ok::<_, anyhow::Error>(NativeHandoffMetadata {
                                intent_id: row.get("handoff_requested_intent_id")?,
                            })
                        })
                        .transpose()?,
                    direct_intent: marker(row, "direct_intent_present")?
                        .then(|| {
                            Ok::<_, anyhow::Error>(NativeDirectIntent {
                                title: row
                                    .get::<_, Option<String>>("direct_intent_title")?
                                    .context("Direct intent title is missing")?,
                                prompt: row
                                    .get::<_, Option<String>>("direct_intent_prompt")?
                                    .context("Direct intent prompt is missing")?,
                                enqueue: row
                                    .get::<_, Option<i64>>("direct_intent_enqueue")?
                                    .context("Direct intent enqueue is missing")?
                                    != 0,
                            })
                        })
                        .transpose()?,
                })
            } else {
                None
            };
            let source = if marker(row, "source_present")? {
                Some(NativePermissionSource {
                    kind: match row.get::<_, Option<String>>("source_type")?.as_deref() {
                        Some("tool") => NativePermissionSourceKind::Tool,
                        other => bail!("Unsupported permission source {other:?}"),
                    },
                    id: row
                        .get::<_, Option<String>>("source_id")?
                        .context("Permission source id is missing")?,
                    message_id: row
                        .get::<_, Option<String>>("source_message_id")?
                        .context("Permission source message is missing")?,
                })
            } else {
                None
            };
            ensure!(
                payloads
                    .insert(
                        payload_id,
                        HydratedPayload {
                            id_present: marker(row, "native_id_present")?,
                            session_present: marker(row, "native_session_present")?,
                            title: row.get("title")?,
                            description: row.get("description")?,
                            fields: marker(row, "fields_present")?.then(Vec::new),
                            questions: marker(row, "legacy_questions_present")?.then(Vec::new),
                            state,
                            metadata,
                            action: row.get("permission_action")?,
                            resources: marker(row, "resources_present")?.then(Vec::new),
                            save: marker(row, "save_present")?.then(Vec::new),
                            source,
                            message: row.get("message")?,
                            ticket_id: row.get("clarification_ticket_id")?,
                            source_command_id: row.get("clarification_source_command")?,
                            stage: row.get("clarification_stage")?,
                        },
                    )
                    .is_none(),
                "Duplicate native question payload; restore the original journal"
            );
        }
    }
    if payloads.is_empty() {
        return Ok(payloads);
    }

    let mut options: BTreeMap<(i64, i64), Vec<NativeFormOption>> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT payload_id,field_position,option_position,option_value,label,description
             FROM question_form_options
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_position,option_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            let position: i64 = row.get(2)?;
            let values = options.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Form option positions have a gap; restore the original journal"
            );
            values.push(NativeFormOption {
                value: row.get(3)?,
                label: row.get(4)?,
                description: row.get(5)?,
            });
        }
    }

    let mut conditions: BTreeMap<(i64, i64), Vec<NativeFormCondition>> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT payload_id,field_position,condition_position,dependency_key,comparison,
                expected_value_kind,expected_value_text,expected_value_boolean,
                expected_value_signed,expected_value_unsigned,expected_value_real,expected_value_negative_zero
             FROM question_form_conditions
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_position,condition_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            let position: i64 = row.get(2)?;
            let values = conditions.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Form condition positions have a gap; restore the original journal"
            );
            values.push(NativeFormCondition {
                key: row.get(3)?,
                op: parse_comparison(&row.get::<_, String>(4)?)?,
                value: decode_native_value(
                    &row.get::<_, String>(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    restored_real(row, "expected_value")?,
                    Vec::new(),
                )?,
            });
        }
    }

    let mut defaults: BTreeMap<(i64, i64), Vec<String>> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT payload_id,field_position,selection_position,selection
             FROM question_form_default_selections
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_position,selection_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            let position: i64 = row.get(2)?;
            let values = defaults.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Default selection positions have a gap; restore the original journal"
            );
            values.push(row.get(3)?);
        }
    }

    let mut legacy_options: BTreeMap<(i64, i64), Vec<NativeLegacyOption>> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT payload_id,question_position,option_position,label,description
             FROM question_legacy_options
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,question_position,option_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, i64>(1)?);
            let position: i64 = row.get(2)?;
            let values = legacy_options.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Legacy option positions have a gap; restore the original journal"
            );
            values.push(NativeLegacyOption { label: row.get(3)?, description: row.get(4)? });
        }
    }

    let mut answer_selections: BTreeMap<(i64, String), Vec<String>> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT payload_id,field_key,selection_position,selection
             FROM question_native_answer_selections
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_key,selection_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, i64>(0)?, row.get::<_, String>(1)?);
            let position: i64 = row.get(2)?;
            let values = answer_selections.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Native answer selection positions have a gap; restore the original journal"
            );
            values.push(row.get(3)?);
        }
    }

    {
        let mut stmt = db.prepare("SELECT payload_id,resource FROM question_permission_resources
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,resource_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get(0)?;
            payloads
                .get_mut(&payload_id)
                .context("Permission resource references a missing payload")?
                .resources
                .as_mut()
                .context("Permission resources exist without their presence marker")?
                .push(row.get(1)?);
        }
    }
    {
        let mut stmt = db.prepare("SELECT payload_id,pattern FROM question_permission_save_patterns
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,pattern_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get(0)?;
            payloads
                .get_mut(&payload_id)
                .context("Permission save pattern references a missing payload")?
                .save
                .as_mut()
                .context("Permission save patterns exist without their presence marker")?
                .push(row.get(1)?);
        }
    }

    {
        let mut stmt = db.prepare("SELECT payload_id,field_position,field_key,field_type,title,description,required,
                hidden,conditions_present,string_format,min_length,max_length,pattern,
                placeholder,default_value_kind,default_value_text,default_value_boolean,
                default_value_signed,default_value_unsigned,default_value_real,options_present,
                custom,minimum_kind,minimum_text,minimum_boolean,minimum_signed,
                minimum_unsigned,minimum_real,maximum_kind,maximum_text,maximum_boolean,
                maximum_signed,maximum_unsigned,maximum_real,min_items,max_items,url,
                default_value_negative_zero,minimum_negative_zero,maximum_negative_zero
             FROM question_form_fields
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get("payload_id")?;
            let field_position: i64 = row.get("field_position")?;
            let payload = payloads
                .get_mut(&payload_id)
                .context("Form field references a missing payload")?;
            let fields = payload
                .fields
                .as_mut()
                .context("Form fields exist without their presence marker")?;
            ensure!(
                field_position == fields.len() as i64,
                "Form field positions have a gap; restore the original journal"
            );
            let default = match row.get::<_, Option<String>>("default_value_kind")? {
                None => None,
                Some(kind) => {
                    let selections = if kind == "selections" {
                        defaults.remove(&(payload_id, field_position)).unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    Some(decode_native_value(
                        &kind,
                        row.get("default_value_text")?,
                        row.get("default_value_boolean")?,
                        row.get("default_value_signed")?,
                        row.get("default_value_unsigned")?,
                        restored_real(row, "default_value")?,
                        selections,
                    )?)
                }
            };
            let minimum = match row.get::<_, Option<String>>("minimum_kind")? {
                None => None,
                Some(kind) => Some(decode_native_number(
                    &kind,
                    row.get("minimum_text")?,
                    row.get("minimum_boolean")?,
                    row.get("minimum_signed")?,
                    row.get("minimum_unsigned")?,
                    restored_real(row, "minimum")?,
                )?),
            };
            let maximum = match row.get::<_, Option<String>>("maximum_kind")? {
                None => None,
                Some(kind) => Some(decode_native_number(
                    &kind,
                    row.get("maximum_text")?,
                    row.get("maximum_boolean")?,
                    row.get("maximum_signed")?,
                    row.get("maximum_unsigned")?,
                    restored_real(row, "maximum")?,
                )?),
            };
            let conditions_present = row.get::<_, Option<i64>>("conditions_present")?.is_some();
            let options_present = row.get::<_, Option<i64>>("options_present")?.is_some();
            fields.push(NativeFormField {
                key: row.get("field_key")?,
                kind: parse_field_kind(&row.get::<_, String>("field_type")?)?,
                title: row.get("title")?,
                description: row.get("description")?,
                required: row.get::<_, Option<i64>>("required")?.map(|value| value != 0),
                hidden: row.get::<_, Option<i64>>("hidden")?.map(|value| value != 0),
                when: if conditions_present {
                    Some(conditions.remove(&(payload_id, field_position)).unwrap_or_default())
                } else {
                    None
                },
                format: row.get("string_format")?,
                min_length: parse_u64(row.get("min_length")?)?,
                max_length: parse_u64(row.get("max_length")?)?,
                pattern: row.get("pattern")?,
                placeholder: row.get("placeholder")?,
                default,
                options: if options_present {
                    Some(options.remove(&(payload_id, field_position)).unwrap_or_default())
                } else {
                    None
                },
                custom: row.get::<_, Option<i64>>("custom")?.map(|value| value != 0),
                minimum,
                maximum,
                min_items: parse_u64(row.get("min_items")?)?,
                max_items: parse_u64(row.get("max_items")?)?,
                url: row.get("url")?,
            });
        }
    }

    {
        let mut stmt = db.prepare("SELECT payload_id,question_position,header,question_text,multiple,custom,
                options_present
             FROM question_legacy_items
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,question_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get(0)?;
            let question_position: i64 = row.get(1)?;
            let payload = payloads
                .get_mut(&payload_id)
                .context("Legacy question references a missing payload")?;
            let questions = payload
                .questions
                .as_mut()
                .context("Legacy questions exist without their presence marker")?;
            ensure!(
                question_position == questions.len() as i64,
                "Legacy question positions have a gap; restore the original journal"
            );
            let options = if row.get::<_, Option<i64>>(6)?.is_some() {
                Some(legacy_options.remove(&(payload_id, question_position)).unwrap_or_default())
            } else {
                None
            };
            questions.push(NativeLegacyQuestion {
                header: row.get(2)?,
                question: row.get(3)?,
                multiple: row.get::<_, Option<i64>>(4)?.map(|value| value != 0),
                custom: row.get::<_, Option<i64>>(5)?.map(|value| value != 0),
                options,
            });
        }
    }

    {
        let mut answers: BTreeMap<i64, NativeFormAnswer> = BTreeMap::new();
        let mut stmt = db.prepare("SELECT payload_id,field_key,answer_value_kind,answer_value_text,
                answer_value_boolean,answer_value_signed,answer_value_unsigned,answer_value_real,answer_value_negative_zero
             FROM question_native_answers
             WHERE payload_id IN (SELECT payload_id FROM question_payloads WHERE command_id=?1)
             ORDER BY payload_id,field_key",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let payload_id: i64 = row.get(0)?;
            let key: String = row.get(1)?;
            let chosen = answer_selections
                .remove(&(payload_id, key.clone()))
                .unwrap_or_default();
            let value = decode_native_value(
                &row.get::<_, String>(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                restored_real(row, "answer_value")?,
                chosen,
            )?;
            ensure!(
                answers.entry(payload_id).or_default().insert(key, value).is_none(),
                "Duplicate native answer field; restore the original journal"
            );
        }
        for (payload_id, answer) in answers {
            match payloads
                .get_mut(&payload_id)
                .context("Native answer references a missing payload")?
                .state
                .as_mut()
            {
                Some(NativeFormState::Answered { answer: slot }) => *slot = answer,
                _ => bail!(
                    "Native answer exists without an answered question state; restore the original journal"
                ),
            }
        }
    }

    ensure!(options.is_empty(), "Form options reference a missing field; restore the original journal");
    ensure!(conditions.is_empty(), "Form conditions reference a missing field; restore the original journal");
    ensure!(defaults.is_empty(), "Default selections reference a missing form field; restore the original journal");
    ensure!(legacy_options.is_empty(), "Legacy options reference a missing question; restore the original journal");
    ensure!(answer_selections.is_empty(), "Native answer selections reference a missing field; restore the original journal");
    Ok(payloads)
}

fn load_snapshot(
    db: &Connection,
    command: &str,
    payloads: &BTreeMap<i64, HydratedPayload>,
) -> Result<Option<StoredSnapshot>> {
    let session: Option<String> = db.query_row("SELECT session_id FROM question_snapshots WHERE command_id=?1",
        [command],
        |row| row.get(0),
    )
    .optional()?;
    let Some(session) = session else {
        return Ok(None);
    };
    let mut stmt = db.prepare("SELECT position,external_id,kind,payload_id FROM question_snapshot_items
         WHERE command_id=?1 ORDER BY position",
    )?;
    let mut rows = stmt.query([command])?;
    let mut questions = Vec::new();
    while let Some(row) = rows.next()? {
        let position: i64 = row.get(0)?;
        ensure!(
            position == questions.len() as i64,
            "Command {command}: question snapshot positions have a gap; restore the original journal"
        );
        let external_id: String = row.get(1)?;
        let kind = parse_kind(&row.get::<_, String>(2)?)
            .with_context(|| format!("Command {command}, question {external_id}"))?;
        let payload = payloads
            .get(&row.get::<_, i64>(3)?)
            .with_context(|| {
                format!("Command {command}, question {external_id}: hydrated payload is missing")
            })?
            .render(&external_id, &session)
            .with_context(|| format!("Command {command}, question {external_id}"))?;
        questions.push(ExternalQuestion { external_id, kind, payload });
    }
    Ok(Some(StoredSnapshot { session, questions }))
}

struct StoredReply {
    request_id: String,
    payload_id: i64,
    delivery_request: String,
    state: Option<String>,
    reported: i64,
    answered_at_ms: Option<String>,
    reply_started_at_ms: Option<String>,
    continuation_prompt: Option<String>,
    question_id: String,
    question_command_id: String,
    session_id: String,
    orchestration_note: String,
    revision: String,
    question_state: String,
    answer_present: i64,
    answer_request: Option<String>,
    external_id: String,
    kind: String,
}

fn load_replies(
    db: &Connection,
    command: &str,
    payloads: &BTreeMap<i64, HydratedPayload>,
) -> Result<BTreeMap<RequestId, crate::questions::Receipt>> {
    let mut stored = Vec::new();
    {
        let mut stmt = db.prepare("SELECT request_id,payload_id,delivery_request,state,reported,answered_at_ms,
                reply_started_at_ms,continuation_prompt,question_id,question_command_id,session_id,
                orchestration_note,revision,question_state,answer_present,answer_request,
                external_id,kind
             FROM question_replies WHERE command_id=?1 ORDER BY request_id",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            stored.push(StoredReply {
                request_id: row.get(0)?,
                payload_id: row.get(1)?,
                delivery_request: row.get(2)?,
                state: row.get(3)?,
                reported: row.get(4)?,
                answered_at_ms: row.get(5)?,
                reply_started_at_ms: row.get(6)?,
                continuation_prompt: row.get(7)?,
                question_id: row.get(8)?,
                question_command_id: row.get(9)?,
                session_id: row.get(10)?,
                orchestration_note: row.get(11)?,
                revision: row.get(12)?,
                question_state: row.get(13)?,
                answer_present: row.get(14)?,
                answer_request: row.get(15)?,
                external_id: row.get(16)?,
                kind: row.get(17)?,
            });
        }
    }
    if stored.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut answers = load_reply_answers(db, command)?;
    let mut replies = BTreeMap::new();
    for stored in stored {
        let request: RequestId = stored.request_id.parse().with_context(|| {
            format!("Command {command}: unsupported reply identity {:?}", stored.request_id)
        })?;
        let receipt = decode_reply(payloads, &mut answers, stored)
            .with_context(|| format!("Command {command}, reply {request}"))?;
        ensure!(
            replies.insert(request, receipt).is_none(),
            "Command {command}: duplicate reply {request}; restore the original journal"
        );
    }
    ensure!(
        answers.is_empty(),
        "Command {command}: reply answer rows reference a missing receipt; restore the original journal"
    );
    Ok(replies)
}

fn load_reply_answers(
    db: &Connection,
    command: &str,
) -> Result<BTreeMap<String, NativeFormAnswer>> {
    let mut selections: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT request_id,field_key,selection_position,selection
             FROM question_reply_answer_selections WHERE command_id=?1
             ORDER BY request_id,field_key,selection_position",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let key = (row.get::<_, String>(0)?, row.get::<_, String>(1)?);
            let position: i64 = row.get(2)?;
            let values = selections.entry(key).or_default();
            ensure!(
                position == values.len() as i64,
                "Reply answer selection positions have a gap; restore the original journal"
            );
            values.push(row.get(3)?);
        }
    }
    let mut answers: BTreeMap<String, NativeFormAnswer> = BTreeMap::new();
    {
        let mut stmt = db.prepare("SELECT request_id,field_key,answer_value_kind,answer_value_text,
                answer_value_boolean,answer_value_signed,answer_value_unsigned,answer_value_real,answer_value_negative_zero
             FROM question_reply_answer_values WHERE command_id=?1
             ORDER BY request_id,field_key",
        )?;
        let mut rows = stmt.query([command])?;
        while let Some(row) = rows.next()? {
            let request: String = row.get(0)?;
            let key: String = row.get(1)?;
            let chosen = selections
                .remove(&(request.clone(), key.clone()))
                .unwrap_or_default();
            let value = decode_native_value(
                &row.get::<_, String>(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                restored_real(row, "answer_value")?,
                chosen,
            )?;
            ensure!(
                answers.entry(request).or_default().insert(key, value).is_none(),
                "Duplicate reply answer field; restore the original journal"
            );
        }
    }
    ensure!(
        selections.is_empty(),
        "Reply answer selections reference a missing field; restore the original journal"
    );
    Ok(answers)
}

fn decode_reply(
    payloads: &BTreeMap<i64, HydratedPayload>,
    answers: &mut BTreeMap<String, NativeFormAnswer>,
    stored: StoredReply,
) -> Result<crate::questions::Receipt> {
    let kind = parse_kind(&stored.kind)?;
    let payload = payloads
        .get(&stored.payload_id)
        .context("hydrated payload is missing")?
        .render(&stored.external_id, &stored.session_id)?;
    let answer = if stored.answer_present == 1 {
        Some(serde_json::to_value(
            answers.remove(&stored.request_id).unwrap_or_default(),
        )?)
    } else {
        None
    };
    let fields = ReceiptFields {
        question: Question {
            observed_unix_ms: None,
            orchestration_note: stored.orchestration_note,
            id: stored.question_id.parse()?,
            command_id: stored.question_command_id.parse()?,
            session_id: stored.session_id,
            update_seq: Revision(required_u64(stored.revision)?),
            external: ExternalQuestion { external_id: stored.external_id, kind, payload },
            state: parse_state(&stored.question_state)?,
            answer,
            answer_request: stored.answer_request.map(|raw| raw.parse()).transpose()?,
        },
        delivery_request: stored.delivery_request.parse()?,
        state: stored.state.as_deref().map(parse_state).transpose()?,
        reported: stored.reported != 0,
        answered_at_ms: parse_u64(stored.answered_at_ms)?,
        reply_started_at_ms: parse_u64(stored.reply_started_at_ms)?,
        continuation_prompt: stored.continuation_prompt,
    };
    fields.receipt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;

    const SERVER: &str = "http://question-receipts.invalid";

    fn prepared() -> (Journal, RunnerId, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let runner = RunnerId::new();
        let journal = Journal::open(&dir.path().join("journal"), SERVER, runner).unwrap();
        let exists: bool = journal
            .db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='question_payloads')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        if !exists {
            journal.db.execute_batch(DDL).unwrap();
        }
        (journal, runner, dir)
    }

    fn record(journal: &Journal, runner: RunnerId) -> Record {
        journal
            .receive(RunnerCommand {
                intent_key: None,
                id: CommandId::new(),
                stream_id: StreamId::new(),
                runner_id: runner,
                ownership_epoch: 1,
                kind: CommandKind::RunAgent,
                state: CommandState::Pending,
                result: None,
                workspace_spec: None,
                agent_spec: None,
                agent_progress: None,
                created_unix_ms: 1,
            })
            .unwrap()
    }

    fn store(journal: &Journal, record: &Record) -> Result<()> {
        let tx = journal.db.unchecked_transaction()?;
        save(&tx, record)?;
        tx.commit()?;
        Ok(())
    }

    fn restore(
        journal: &Journal,
        record: &Record,
    ) -> Result<(Option<Vec<ExternalQuestion>>, BTreeMap<RequestId, crate::questions::Receipt>)> {
        load(&journal.db, record.command.id)
    }

    fn native_payload(external: &str, session: &str) -> serde_json::Value {
        serde_json::json!({
            "id":external,"sessionID":session,"title":"原始\u{0}","description":"",
            "fields":[
                {"key":"t\u{0}","type":"string","title":"","description":"desc","required":false,
                 "hidden":false,"when":[{"key":"b","op":"eq","value":false},
                    {"key":"b","op":"neq","value":"x\u{0}"}],
                 "format":"email","minLength":0,"maxLength":u64::MAX,"pattern":"a.*",
                 "placeholder":"enter","default":"x\u{0}",
                 "options":[{"value":"a\u{0}","label":"","description":""},{"value":"a\u{0}"}],
                 "custom":true},
                {"key":"n","type":"integer","minimum":i64::MIN,"maximum":u64::MAX,
                 "default":u64::MAX},
                {"key":"f","type":"number","minimum":"-Infinity","maximum":"Infinity",
                 "default":-0.125},
                {"key":"b","type":"boolean","default":false},
                {"key":"m","type":"multiselect","default":["b","a","b","\u{0}"],
                 "options":[],"when":[],"minItems":0,"maxItems":u64::MAX},
                {"key":"e","type":"external","url":"https://example.invalid"},
                {"key":"nan","type":"number","minimum":"NaN","maximum":0.1}
            ],
            "questions":[{"header":"旧\u{0}","question":"","multiple":false,"custom":true,
                "options":[{"label":"A","description":""},{"label":"A"}]},{"options":[]}],
            "state":{"status":"answered","answer":{"text":"\u{0}","max":u64::MAX,
                "negative":i64::MIN,"boolean":false,"choices":["b","a","b"],"empty":[],
                "key\u{0}":"value"}},
            "metadata":{"factory_handoff":{},
                "direct_intent":{"title":"a","prompt":"b","enqueue":false}},
            "action":"execute","resources":["b","\u{0}","b"],"save":[],
            "source":{"type":"tool","id":"call","messageID":"msg"},"message":"\u{0}",
            "ticket_id":"ticket","source_command_id":"command","stage":"review"
        })
    }

    fn permission_payload(external: &str, session: &str) -> serde_json::Value {
        serde_json::json!({"id":external,"sessionID":session,"action":"read",
            "resources":["b","\u{0}","b"],"save":["src/*"],"message":"\u{0}",
            "metadata":{},"state":{"status":"pending"}})
    }

    fn receipt(
        record: &Record,
        request: RequestId,
        external: &str,
        session: &str,
    ) -> crate::questions::Receipt {
        serde_json::from_value(serde_json::json!({
            "question": {
                "orchestration_note":"note\u{0}",
                "id": QuestionId::new(),
                "command_id": record.command.id,
                "session_id": session,
                "revision": u64::MAX,
                "external": {"external_id":external,"kind":"form",
                    "payload": native_payload(external, session)},
                "state":"answer_queued",
                "answer":{"text":"\u{0}","max":u64::MAX,"min":i64::MIN,"real":-0.125,
                    "flag":false,"choices":["b","a","b"],"empty":[],"key\u{0}":true},
                "answer_request": request
            },
            "delivery_request": RequestId::new(),
            "state":"unknown",
            "reported":true,
            "answered_at_ms": u64::MAX,
            "reply_started_at_ms": 0,
            "continuation_prompt":"prompt\u{0}"
        }))
        .unwrap()
    }

    #[test]
    fn snapshot_roundtrip_preserves_order_nul_u64_and_empty_versus_missing() {
        let (journal, runner, _dir) = prepared();
        let mut record = record(&journal, runner);
        let (snapshot, replies) = restore(&journal, &record).unwrap();
        assert!(snapshot.is_none());
        assert!(replies.is_empty());
        let session = record.command.session_id();
        let form = ExternalQuestion {
            external_id: "form_ext".into(),
            kind: QuestionKind::Form,
            payload: native_payload("form_ext", &session),
        };
        let permission = ExternalQuestion {
            external_id: "perm_ext".into(),
            kind: QuestionKind::Permission,
            payload: permission_payload("perm_ext", &session),
        };
        // Every optional attribute is absent; an empty present collection is
        // stored by its own marker, never inferred from zero rows.
        let minimal = ExternalQuestion {
            external_id: "minimal".into(),
            kind: QuestionKind::Form,
            payload: serde_json::json!({"title":""}),
        };
        record.question_snapshot = Some(vec![form.clone(), permission.clone(), minimal.clone()]);
        store(&journal, &record).unwrap();
        assert_eq!(
            restore(&journal, &record).unwrap().0,
            Some(vec![form, permission, minimal])
        );
        let columns = journal
            .db
            .prepare("SELECT name FROM pragma_table_info('question_payloads')")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(columns.iter().any(|name| name == "native_id_present"));
        assert!(columns.iter().any(|name| name == "native_session_present"));
        assert!(!columns.iter().any(|name| name == "native_id" || name == "native_session"));
        let empty = ExternalQuestion {
            external_id: "empty".into(),
            kind: QuestionKind::Form,
            payload: serde_json::json!({"fields":[],"questions":[],"resources":[],
                "save":[],"metadata":{}}),
        };
        record.question_snapshot = Some(vec![empty.clone()]);
        store(&journal, &record).unwrap();
        assert_eq!(restore(&journal, &record).unwrap().0, Some(vec![empty]));
        record.question_snapshot = Some(Vec::new());
        store(&journal, &record).unwrap();
        assert_eq!(restore(&journal, &record).unwrap().0, Some(Vec::new()));
        record.question_snapshot = None;
        assert!(store(&journal, &record).is_err(), "A committed snapshot cannot disappear");
    }

    #[test]
    fn reply_roundtrip_preserves_question_answer_and_receipt_boundaries() {
        let (journal, runner, _dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        let request = RequestId::new();
        let first = receipt(&record, request, "form_ext", &session);
        let second: crate::questions::Receipt = serde_json::from_value(serde_json::json!({
            "question": {
                "id": QuestionId::new(),
                "command_id": record.command.id,
                "session_id": session,
                "external": {"external_id":"perm_ext","kind":"permission",
                    "payload": permission_payload("perm_ext", &session)},
                "state":"pending","answer":{},"answer_request":null
            },
            "delivery_request": RequestId::new(),
            "state": null,
            "reported": false
        }))
        .unwrap();
        let other = RequestId::new();
        record.replies.insert(request, first.clone());
        record.replies.insert(other, second.clone());
        store(&journal, &record).unwrap();
        let (snapshot, replies) = restore(&journal, &record).unwrap();
        assert!(snapshot.is_none());
        assert_eq!(replies.len(), 2);
        assert_eq!(
            serde_json::to_value(&replies[&request]).unwrap(),
            serde_json::to_value(&first).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&replies[&other]).unwrap(),
            serde_json::to_value(&second).unwrap()
        );
    }

    #[test]
    fn unsupported_payload_attribute_names_command_and_question_and_rolls_back() {
        let (journal, runner, _dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        let mut payload = native_payload("form_ext", &session);
        payload["future_native"] = serde_json::json!({"retain": true});
        record.question_snapshot = Some(vec![ExternalQuestion {
            external_id: "form_ext".into(),
            kind: QuestionKind::Form,
            payload,
        }]);
        let error = store(&journal, &record).unwrap_err().to_string();
        assert!(error.contains(&record.command.id.to_string()), "{error}");
        assert!(error.contains("form_ext") && error.contains("future_native"), "{error}");
        assert_eq!(restore(&journal, &record).unwrap().0, None);
    }

    #[test]
    fn native_id_and_session_conflicts_are_rejected_instead_of_copied() {
        let (journal, runner, _dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        for (field, value) in [("id", "foreign-id"), ("sessionID", "ses_foreign")] {
            let mut payload = native_payload("form_ext", &session);
            payload[field] = serde_json::json!(value);
            record.question_snapshot = Some(vec![ExternalQuestion {
                external_id: "form_ext".into(),
                kind: QuestionKind::Form,
                payload,
            }]);
            let error = store(&journal, &record).unwrap_err().to_string();
            assert!(error.contains("conflicts"), "{error}");
            assert!(error.contains(value), "{error}");
            assert_eq!(restore(&journal, &record).unwrap().0, None);
        }
    }

    #[test]
    fn stale_saves_cannot_remove_or_rewrite_committed_snapshot_and_replies() {
        let (journal, runner, _dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        let request = RequestId::new();
        record.question_snapshot = Some(vec![ExternalQuestion {
            external_id: "form_ext".into(),
            kind: QuestionKind::Form,
            payload: native_payload("form_ext", &session),
        }]);
        record.replies.insert(request, receipt(&record, request, "form_ext", &session));
        store(&journal, &record).unwrap();

        let mut removed_snapshot = record.clone();
        removed_snapshot.question_snapshot = None;
        assert!(store(&journal, &removed_snapshot).is_err());

        let mut removed_reply = record.clone();
        removed_reply.replies.clear();
        assert!(store(&journal, &removed_reply).is_err());

        let mut changed = record.clone();
        let mut value = serde_json::to_value(&changed.replies[&request]).unwrap();
        value["question"]["external"]["kind"] = serde_json::json!("permission");
        changed
            .replies
            .insert(request, serde_json::from_value(value).unwrap());
        assert!(store(&journal, &changed).is_err());

        assert_eq!(
            restore(&journal, &record).unwrap().0,
            record.question_snapshot
        );
    }

    #[test]
    fn child_write_failure_rolls_back_the_whole_command() {
        let (journal, runner, _dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        record.question_snapshot = Some(vec![ExternalQuestion {
            external_id: "perm_ext".into(),
            kind: QuestionKind::Permission,
            payload: permission_payload("perm_ext", &session),
        }]);
        store(&journal, &record).unwrap();
        let original = restore(&journal, &record).unwrap().0;
        journal
            .db
            .execute_batch(
                "CREATE TEMP TRIGGER fail_option BEFORE INSERT ON question_form_options
                 BEGIN SELECT RAISE(ABORT,'injected option failure'); END",
            )
            .unwrap();
        let mut changed = record.clone();
        changed.question_snapshot = Some(vec![ExternalQuestion {
            external_id: "form_ext".into(),
            kind: QuestionKind::Form,
            payload: native_payload("form_ext", &session),
        }]);
        assert!(store(&journal, &changed).is_err());
        journal.db.execute_batch("DROP TRIGGER fail_option").unwrap();
        assert_eq!(restore(&journal, &record).unwrap().0, original);
    }

    #[test]
    fn unsupported_answer_shape_names_command_and_question_and_rolls_back() {
        let (journal, runner, _dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        let request = RequestId::new();
        let mut value = serde_json::to_value(receipt(&record, request, "form_ext", &session)).unwrap();
        value["question"]["answer"] = serde_json::json!({"nested":{"not":"a field value"}});
        record
            .replies
            .insert(request, serde_json::from_value(value).unwrap());
        let error = format!("{:#}", store(&journal, &record).unwrap_err());
        assert!(error.contains(&record.command.id.to_string()), "{error}");
        assert!(error.contains(&request.to_string()), "{error}");
        assert!(error.contains("Unsupported answer shape"), "{error}");
        assert!(restore(&journal, &record).unwrap().1.is_empty());
    }

    thread_local! {
        static TRACED_STATEMENTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[test]
    fn metadata_disk_reopen_preserves_presence_nul_and_immutable_receipts() {
        let (journal, runner, dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        record.question_snapshot = Some(Vec::new());
        for payload in [
            serde_json::json!({}),
            serde_json::json!({"metadata":{}}),
            serde_json::json!({"metadata":{"kind":""}}),
            serde_json::json!({"metadata":{"tool":{"id":"","messageID":""}}}),
            serde_json::json!({"metadata":{"kind":"native\0kind","tool":{"id":"call\0id","messageID":"msg\0id"}}}),
        ] {
            let request = RequestId::new();
            let external = request.to_string();
            record.question_snapshot.as_mut().unwrap().push(ExternalQuestion {
                external_id: external.clone(), kind: QuestionKind::Form, payload: payload.clone(),
            });
            let mut reply = serde_json::to_value(receipt(&record, request, &external, &session)).unwrap();
            reply["question"]["external"]["payload"] = payload;
            record.replies.insert(request, serde_json::from_value(reply).unwrap());
        }
        store(&journal, &record).unwrap();
        for (request, original) in &record.replies {
            for metadata in [
                serde_json::json!({"kind":"changed"}),
                serde_json::json!({"tool":{"id":"changed","messageID":"changed"}}),
            ] {
                let mut changed = record.clone();
                let mut reply = serde_json::to_value(original).unwrap();
                reply["question"]["external"]["payload"]["metadata"] = metadata;
                changed.replies.insert(*request, serde_json::from_value(reply).unwrap());
                assert!(store(&journal, &changed).unwrap_err().to_string().contains("restore the original receipt"));
            }
        }
        drop(journal);
        let db = Connection::open(dir.path().join("journal")).unwrap();
        let (snapshot, replies) = load(&db, record.command.id).unwrap();
        assert_eq!(exact(&snapshot).unwrap(), exact(&record.question_snapshot).unwrap());
        assert_eq!(exact(&replies).unwrap(), exact(&record.replies).unwrap());
        for assignment in [
            "metadata_tool_present=0",
            "metadata_tool_present=1,metadata_tool_id=NULL",
            "metadata_tool_present=1,metadata_tool_message_id=NULL",
            "metadata_tool_present=NULL,metadata_tool_id='orphan'",
            "metadata_present=NULL,metadata_kind='orphan'",
            "metadata_present=NULL,metadata_tool_present=1,metadata_tool_id='',metadata_tool_message_id=''",
        ] {
            assert!(db.execute(&format!("UPDATE question_payloads SET {assignment}"), []).is_err(), "{assignment}");
        }
    }

    #[test]
    fn signed_zero_survives_disk_reopen_in_every_numeric_slot() {
        let (journal, runner, dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        let request = RequestId::new();
        let payload = serde_json::json!({
            "fields": [
                {"key":"negative","type":"number","default":-0.0,"minimum":-0.0,"maximum":-0.0,
                 "when":[{"key":"x","op":"eq","value":-0.0}]},
                {"key":"positive","type":"number","default":0.0,"minimum":0.0,"maximum":0.0,
                 "when":[{"key":"x","op":"eq","value":0.0}]}
            ],
            "state":{"status":"answered","answer":{"negative":-0.0,"positive":0.0}}
        });
        record.question_snapshot = Some(vec![ExternalQuestion {
            external_id: "zeros".into(), kind: QuestionKind::Form, payload: payload.clone(),
        }]);
        let mut reply = serde_json::to_value(receipt(&record, request, "zeros", &session)).unwrap();
        reply["question"]["external"]["payload"] = payload;
        reply["question"]["answer"] = serde_json::json!({"negative":-0.0,"positive":0.0});
        record.replies.insert(request, serde_json::from_value(reply).unwrap());
        store(&journal, &record).unwrap();
        for path in [
            "/question/external/payload/fields/0/default",
            "/question/external/payload/fields/0/minimum",
            "/question/external/payload/fields/0/maximum",
            "/question/external/payload/fields/0/when/0/value",
            "/question/external/payload/state/answer/negative",
            "/question/answer/negative",
        ] {
            let mut changed = record.clone();
            let mut reply = serde_json::to_value(&changed.replies[&request]).unwrap();
            *reply.pointer_mut(path).unwrap() = serde_json::json!(0.0);
            changed.replies.insert(request, serde_json::from_value(reply).unwrap());
            let error = store(&journal, &changed).unwrap_err();
            assert!(error.to_string().contains("restore the original receipt"), "{path}: {error:#}");
        }
        drop(journal);
        let db = Connection::open(dir.path().join("journal")).unwrap();
        let (snapshot, replies) = load(&db, record.command.id).unwrap();
        let actual = serde_json::json!({"snapshot":snapshot,"replies":replies});
        let expected = serde_json::json!({"snapshot":record.question_snapshot,"replies":record.replies});
        assert_eq!(actual.to_string(), expected.to_string());
        fn check(actual: &serde_json::Value, expected: &serde_json::Value, counts: &mut [usize;2]) {
            match expected {
                serde_json::Value::Number(n) => {
                    let expected = n.as_f64().unwrap();
                    if expected == 0.0 {
                        let actual = actual.as_f64().unwrap();
                        assert_eq!(actual.to_bits(), expected.to_bits());
                        assert_eq!(actual.is_sign_negative(), expected.is_sign_negative());
                        counts[usize::from(expected.is_sign_negative())] += 1;
                    }
                }
                serde_json::Value::Object(fields) => {
                    for (key, value) in fields { check(&actual[key], value, counts); }
                }
                serde_json::Value::Array(items) => {
                    for (index, value) in items.iter().enumerate() { check(&actual[index], value, counts); }
                }
                _ => {}
            }
        }
        let mut counts = [0;2];
        check(&actual, &expected, &mut counts);
        assert!(counts[0] >= 11 && counts[1] >= 11, "{counts:?}");
        for (table, prefix) in [
            ("question_form_fields", "default_value"),
            ("question_form_fields", "minimum"),
            ("question_form_fields", "maximum"),
            ("question_form_conditions", "expected_value"),
            ("question_native_answers", "answer_value"),
            ("question_reply_answer_values", "answer_value"),
        ] {
            for assignment in [
                format!("{prefix}_negative_zero=2"),
                format!("{prefix}_negative_zero=1,{prefix}_real=1.0"),
                format!("{prefix}_negative_zero=1,{prefix}_real=NULL"),
                format!("{prefix}_negative_zero=1,{prefix}_kind='signed',{prefix}_real=NULL,{prefix}_signed=0"),
            ] {
                assert!(db.execute(&format!("UPDATE {table} SET {assignment}"), []).is_err(),
                    "{table}: {assignment}");
            }
        }
    }

    fn traced(_event: rusqlite::trace::TraceEvent<'_>) {
        TRACED_STATEMENTS.with(|count| count.set(count.get() + 1));
    }

    fn measured(journal: &mut Journal, record: &Record) -> usize {
        TRACED_STATEMENTS.with(|count| count.set(0));
        journal.db.trace_v2(rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT, Some(traced));
        let (snapshot, replies) = load(&journal.db, record.command.id).unwrap();
        journal.db.trace_v2(rusqlite::trace::TraceEventCodes::empty(), None);
        assert_eq!(snapshot, record.question_snapshot);
        assert_eq!(serde_json::to_value(replies).unwrap(), serde_json::to_value(&record.replies).unwrap());
        TRACED_STATEMENTS.with(|count| count.get())
    }

    #[test]
    fn sqlite_trace_proves_query_count_is_fixed_per_command_not_per_question_or_receipt() {
        let (mut journal, runner, _dir) = prepared();
        let mut record = record(&journal, runner);
        let session = record.command.session_id();
        let request = RequestId::new();
        record.question_snapshot = Some(vec![ExternalQuestion {
            external_id: "form_ext".into(),
            kind: QuestionKind::Form,
            payload: native_payload("form_ext", &session),
        }]);
        record
            .replies
            .insert(request, receipt(&record, request, "form_ext", &session));
        store(&journal, &record).unwrap();
        let one = measured(&mut journal, &record);
        for position in 0..9 {
            let external = format!("form_{position}");
            record.question_snapshot.as_mut().unwrap().push(ExternalQuestion {
                external_id: external.clone(),
                kind: QuestionKind::Form,
                payload: native_payload(&external, &session),
            });
            let request = RequestId::new();
            record
                .replies
                .insert(request, receipt(&record, request, &external, &session));
        }
        store(&journal, &record).unwrap();
        let many = measured(&mut journal, &record);
        assert_eq!(one, many, "query count must not grow with questions or receipts");
        assert_eq!(many, 16, "one SQLite statement per typed relation");
    }
}
