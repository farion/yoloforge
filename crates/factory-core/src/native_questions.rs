//! Closed native question contract, based on the V2 OpenAPI Form/Permission
//! schemas. Open-ended metadata requires an explicit domain adapter.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Exact native JSON-value comparison at transport/migration boundaries.
/// Object key order is irrelevant; number representation (including -0.0 and
/// integer versus real) is not. serde_json's ordinary equality equates signed
/// zeroes and therefore cannot prove lossless storage or immutable replay.
pub fn native_value_exact_eq(left: &serde_json::Value, right: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => a.to_string() == b.to_string(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| native_value_exact_eq(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| native_value_exact_eq(a, b)))
        }
        _ => left == right,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NativeFormValue {
    Text(String),
    Number(serde_json::Number),
    Boolean(bool),
    Selections(Vec<String>),
}
pub type NativeFormAnswer = BTreeMap<String, NativeFormValue>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum NativeFormNumber {
    Number(serde_json::Number),
    Special(NativeSpecialNumber),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum NativeSpecialNumber {
    #[serde(rename = "Infinity")]
    Infinity,
    #[serde(rename = "-Infinity")]
    NegativeInfinity,
    NaN,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFormOption {
    pub value: String,
    // Older native fixtures legitimately omit label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativeFormFieldKind {
    String,
    Number,
    Integer,
    Boolean,
    Multiselect,
    External,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NativeFormComparison {
    Eq,
    Neq,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFormCondition {
    pub key: String,
    pub op: NativeFormComparison,
    pub value: NativeFormValue,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NativeFormField {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: NativeFormFieldKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Vec<NativeFormCondition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<NativeFormValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<NativeFormOption>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<NativeFormNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum: Option<NativeFormNumber>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_items: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "status", rename_all = "snake_case")]
pub enum NativeFormState {
    Pending,
    Answered {
        answer: NativeFormAnswer,
    },
    Cancelled {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativePermissionSource {
    #[serde(rename = "type")]
    pub kind: NativePermissionSourceKind,
    pub id: String,
    #[serde(rename = "messageID")]
    pub message_id: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NativePermissionSourceKind {
    Tool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeHandoffMetadata {
    // Historic/forged target attempts must remain available to the permission
    // policy, which rejects them. Storage must not convert them to an empty grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_id: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeDirectIntent {
    pub title: String,
    pub prompt: String,
    pub enqueue: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeQuestionMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<NativeQuestionTool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factory_handoff: Option<NativeHandoffMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_intent: Option<NativeDirectIntent>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeQuestionTool {
    pub id: String,
    #[serde(rename = "messageID")]
    pub message_id: String,
}

/// Historic V1 question shape, retained only as an explicit migration variant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeLegacyQuestion {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiple: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<NativeLegacyOption>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeLegacyOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeQuestionPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, rename = "sessionID", skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<NativeFormField>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<NativeLegacyQuestion>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<NativeFormState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<NativeQuestionMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resources: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NativePermissionSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    // Factory-origin clarification, a distinct closed extension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_command_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
}

impl NativeQuestionPayload {
    pub fn from_wire(value: &serde_json::Value) -> Result<Self, String> {
        let parsed:Self=serde_json::from_value(value.clone()).map_err(|e|format!(
            "Native question adapter is missing or incompatible: {e}; add a typed adapter before saving or migrating"))?;
        if !native_value_exact_eq(
            &serde_json::to_value(&parsed).map_err(|e| e.to_string())?,
            value,
        ) {
            return Err("Native question has an unsupported null/optional encoding; add a lossless typed adapter before migration".into());
        }
        for field in parsed.fields.iter().flatten() {
            if field
                .when
                .iter()
                .flatten()
                .any(|c| matches!(c.value, NativeFormValue::Selections(_)))
            {
                return Err(
                    "Native form conditions require scalar values; add the matching typed adapter"
                        .into(),
                );
            }
        }
        Ok(parsed)
    }
}

#[cfg(test)]
#[path = "../tests/unit/native_questions/tests.rs"]
mod tests;
