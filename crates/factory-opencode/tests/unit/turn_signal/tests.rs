use super::*;
use serde_json::json;

#[test]
fn structured_signal_validation_and_turn_changes() {
    for status in ["idle", "needs_input", "completed"] {
        let signal =
            TurnSignal::parse(&json!({"status":status,"reason":"User decision","message_id":"a"}))
                .unwrap();
        let source = json!({"id":"a","type":"assistant","time":{"created":20}});
        let reply = json!({"time":{"created":30}});
        assert!(signal.belongs_to_turn(&source, 10., &reply));
        assert!(!signal.belongs_to_turn(&source, 21., &reply));
        assert!(!signal.belongs_to_turn(&source, 10., &json!({"time":{"created":19}})));
    }
    for value in [
        json!(null),
        json!({"status":"done","reason":"ok","message_id":"a"}),
        json!({"status":"idle","reason":" ","message_id":"a"}),
        json!({"status":"idle","reason":"ok","message_id":"../invalid"}),
        json!({"status":"idle","reason":"ok","message_id":"a".repeat(200)}),
        json!({"status":"idle","reason":"ok","message_id":"a","extra":true}),
    ] {
        assert!(TurnSignal::parse(&value).is_none());
    }
}
