//! Severity is independent of translated display text and component filtering.
use factory_protocol::FactoryEvent;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Severity {
    Debug,
    #[default]
    Info,
    Warn,
    Error,
}

impl Severity {
    pub const ALL: [Self; 4] = [Self::Debug, Self::Info, Self::Warn, Self::Error];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }

    pub fn includes(self, entry: Self) -> bool { entry >= self }

    fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_uppercase().as_str() {
            "TRACE" | "DEBUG" => Some(Self::Debug),
            "INFO" => Some(Self::Info),
            "WARN" | "WARNING" => Some(Self::Warn),
            "ERROR" | "FATAL" => Some(Self::Error),
            _ => None,
        }
    }
}

pub(crate) fn event_severity(event: &FactoryEvent) -> Severity {
    // Prefer a producer's explicit level. Never infer severity from localized
    // text, an agent's prose, or user-supplied prompts.
    for key in ["severity", "level"] {
        if let Some(level) = event.payload.get(key).and_then(|v| v.as_str()).and_then(Severity::parse) {
            return level;
        }
    }
    let state = event.payload.get("state").and_then(|v| v.as_str());
    let phase = event.payload.pointer("/agent_progress/phase").and_then(|v| v.as_str());
    if matches!(state, Some("failed" | "error")) || phase == Some("failed")
        || event.kind.ends_with(".failed") || event.kind.ends_with(".error")
    {
        Severity::Error
    } else if matches!(state, Some("blocked" | "unreachable" | "unknown" | "interrupted"))
        || event.kind.ends_with(".blocked") || event.kind.ends_with("_blocked")
        || event.kind == factory_protocol::INTENT_ATTENTION_EVENT
    {
        Severity::Warn
    } else if event.kind.ends_with(".debug") || event.kind.ends_with(".trace")
        || (event.kind == "command.updated" && state == Some("accepted")
            && matches!(phase, Some("starting" | "running" | "finalizing")))
    {
        Severity::Debug
    } else {
        Severity::Info
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn thresholds_include_all_higher_severities() {
        for (index, minimum) in Severity::ALL.into_iter().enumerate() {
            for (entry_index, entry) in Severity::ALL.into_iter().enumerate() {
                assert_eq!(minimum.includes(entry), entry_index >= index);
            }
        }
    }

    #[test]
    fn event_levels_use_structured_evidence_not_message_words() {
        let mut event = FactoryEvent {sequence: 1, kind: "command.updated".into(),
            aggregate_id: "command".into(), created_unix_ms: 1, payload: json!({"state":"failed"})};
        assert_eq!(event_severity(&event), Severity::Error);
        event.kind = "scheduler.blocked".into();
        event.payload = json!({});
        assert_eq!(event_severity(&event), Severity::Warn);
        event.kind = "command.created".into();
        event.payload = json!({"message":"ERROR WARN DEBUG are user text"});
        assert_eq!(event_severity(&event), Severity::Info);
        event.payload = json!({"level":"debug"});
        assert_eq!(event_severity(&event), Severity::Debug);
        event.payload = json!({"severity":"WARN"});
        assert_eq!(event_severity(&event), Severity::Warn);
        event.kind = "command.updated".into();
        event.payload = json!({"state":"accepted","agent_progress":{"phase":"running"}});
        assert_eq!(event_severity(&event), Severity::Debug);
    }
}
