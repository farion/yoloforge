//! Strict, text-independent validation of model-authored turn metadata.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnAttention { Idle, NeedsInput }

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
        (!signal.reason.trim().is_empty() && signal.reason.chars().count() <= 240
            && !signal.message_id.is_empty() && signal.message_id.len() < 200
            && signal.message_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then_some(signal)
    }

    pub fn belongs_to_turn(&self, source: &serde_json::Value, prompt: f64, final_reply: &serde_json::Value) -> bool {
        source["id"] == self.message_id && source["type"] == "assistant"
            && source.pointer("/time/created").and_then(|v| v.as_f64())
                .zip(final_reply.pointer("/time/created").and_then(|v| v.as_f64()))
                .is_some_and(|(source, reply)| source >= prompt && source <= reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn structured_signal_validation_and_turn_changes() {
        for status in ["idle", "needs_input"] {
            let signal = TurnSignal::parse(&json!({"status":status,"reason":"User decision","message_id":"a"})).unwrap();
            let source = json!({"id":"a","type":"assistant","time":{"created":20}});
            let reply = json!({"time":{"created":30}});
            assert!(signal.belongs_to_turn(&source, 10., &reply));
            assert!(!signal.belongs_to_turn(&source, 21., &reply));
            assert!(!signal.belongs_to_turn(&source, 10., &json!({"time":{"created":19}})));
        }
        for value in [json!(null), json!({"status":"done","reason":"ok","message_id":"a"}),
            json!({"status":"idle","reason":" ","message_id":"a"}),
            json!({"status":"idle","reason":"ok","message_id":"../invalid"}),
            json!({"status":"idle","reason":"ok","message_id":"a".repeat(200)}),
            json!({"status":"idle","reason":"ok","message_id":"a","extra":true})] {
            assert!(TurnSignal::parse(&value).is_none());
        }
    }
}
