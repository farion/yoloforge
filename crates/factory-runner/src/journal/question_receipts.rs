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
        Self {
            kind: "text",
            text: Some(value),
            ..Self::default()
        }
    }
    fn boolean(value: bool) -> Self {
        Self {
            kind: "boolean",
            boolean: Some(i64::from(value)),
            ..Self::default()
        }
    }
    fn selections() -> Self {
        Self {
            kind: "selections",
            ..Self::default()
        }
    }
    fn number(value: &serde_json::Number) -> Result<Self> {
        if let Some(signed) = value.as_i64() {
            return Ok(Self {
                kind: "signed",
                signed: Some(signed),
                ..Self::default()
            });
        }
        if let Some(unsigned) = value.as_u64() {
            return Ok(Self {
                kind: "unsigned",
                unsigned: Some(unsigned.to_string()),
                ..Self::default()
            });
        }
        Ok(Self {
            kind: "real",
            real: Some(value.as_f64().context("Unsupported journal number")?),
            negative_zero: value
                .as_f64()
                .is_some_and(|v| v == 0.0 && v.is_sign_negative()),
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
        ensure!(
            real == Some(0.0),
            "Negative-zero marker requires a zero real value"
        );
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
    Ok(serde_json::from_value(scalar_value(
        kind, text, boolean, signed, unsigned, real,
    )?)?)
}

fn decode_native_number(
    kind: &str,
    text: Option<String>,
    boolean: Option<i64>,
    signed: Option<i64>,
    unsigned: Option<String>,
    real: Option<f64>,
) -> Result<NativeFormNumber> {
    Ok(serde_json::from_value(scalar_value(
        kind, text, boolean, signed, unsigned, real,
    )?)?)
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
        other => {
            bail!("Unsupported native form field type {other:?}; restore the original journal")
        }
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

#[cfg(test)]
#[path = "../../tests/unit/journal/question_receipts/tests.rs"]
mod tests;

#[path = "question_receipts/read.rs"]
mod read;
#[path = "question_receipts/write.rs"]
mod write;
pub(super) use read::load;
use read::load_payloads;
use read::load_replies;
use read::load_snapshot;
pub(super) use write::save;
