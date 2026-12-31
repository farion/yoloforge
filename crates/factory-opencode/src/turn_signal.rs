//! Strict, text-independent validation of model-authored turn metadata.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnAttention {
    Idle,
    NeedsInput,
    Completed,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnSignal {
    pub status: TurnAttention,
    pub reason: String,
    pub message_id: String,
}

impl TurnSignal {
    pub fn parse(value: &serde_json::Value) -> Option<Self> {
        let signal: Self = serde_json::from_value(value.clone()).ok()?;
        (!signal.reason.trim().is_empty()
            && signal.reason.chars().count() <= 240
            && !signal.message_id.is_empty()
            && signal.message_id.len() < 200
            && signal
                .message_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some(signal)
    }

    pub fn belongs_to_turn(
        &self,
        source: &serde_json::Value,
        prompt: f64,
        final_reply: &serde_json::Value,
    ) -> bool {
        source["id"] == self.message_id
            && source["type"] == "assistant"
            && source
                .pointer("/time/created")
                .and_then(|v| v.as_f64())
                .zip(
                    final_reply
                        .pointer("/time/created")
                        .and_then(|v| v.as_f64()),
                )
                .is_some_and(|(source, reply)| source >= prompt && source <= reply)
    }
}

#[cfg(test)]
#[path = "../tests/unit/turn_signal/tests.rs"]
mod tests;
