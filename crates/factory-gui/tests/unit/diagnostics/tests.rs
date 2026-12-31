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
    let mut event = FactoryEvent {
        sequence: 1,
        kind: "command.updated".into(),
        aggregate_id: "command".into(),
        created_unix_ms: 1,
        payload: json!({"state":"failed"}),
    };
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
