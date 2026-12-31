use super::*;
use serde_json::json;

#[test]
fn stateless_stream_and_tool_updates_have_no_projection_consumers() {
    let updates = [
        json!({"type":"assistant","content":[{"type":"text","text":"Antwort"}]}),
        json!({"type":"assistant","content":[{"type":"tool","name":"read","state":{"status":"completed","output":"factory_turn_signal"}}]}),
        json!({"type":"assistant","finish":"stop","content":[{"type":"text","text":"Fertig."}]}),
        json!({"type":"assistant","content":[{"type":"tool","name":"factory_turn_signal","state":{"status":"running"}}]}),
    ];
    for update in &updates {
        assert_eq!(facts(update), Facts::default());
    }
}

#[test]
fn stateless_archive_routes_only_explicit_facts() {
    assert_eq!(
        facts(
            &json!({"type":"assistant","content":[{"type":"tool","name":"factory_turn_signal",
        "state":{"status":"completed","input":{"status":"needs_input"}}}]})
        ),
        Facts {
            decision: true,
            ..Facts::default()
        }
    );
    assert_eq!(
        facts(
            &json!({"type":"assistant","tokens":{"input":3,"output":4,"reasoning":0,
        "cache":{"read":0,"write":0}}})
        ),
        Facts {
            measurement: true,
            statistics: true,
            ..Facts::default()
        }
    );
    assert_eq!(
        facts(
            &json!({"type":"assistant","finish":"stop","content":[{"type":"text",
        "text":"[Freigeben](yoloforge://direct/release)"}]})
        ),
        Facts {
            decision: true,
            ..Facts::default()
        }
    );
}

#[test]
fn stateless_measure_archive_followup_work() {
    // Historical schema 195 scheduled both projections on every header.
    let old_stats = include_str!("../../../postgres/current/statistics.sql");
    let old_tokens = include_str!("../../../postgres/current/token_projection.sql");
    assert!(
        old_stats.contains("statistics_archive_dirty AFTER INSERT OR UPDATE ON archive_messages")
    );
    assert!(old_tokens
        .contains("token_projection_dirty AFTER INSERT OR UPDATE OR DELETE ON archive_messages"));
    let text = json!({"type":"assistant","content":[{"type":"text","text":"Zwischenstand"}]});
    let tool = json!({"type":"assistant","content":[{"type":"tool","name":"read","state":{"status":"running"}}]});
    let measured = json!({"type":"assistant","tokens":{"input":7,"output":2,"reasoning":0,"cache":{"read":0,"write":0}}});
    let mut followups = 0;
    for i in 1..=10_000 {
        let event = if i % 100 == 0 {
            &measured
        } else if i % 2 == 0 {
            &tool
        } else {
            &text
        };
        let f = facts(event);
        followups += usize::from(f.statistics) + usize::from(f.measurement);
    }
    assert_eq!(followups, 200);
    eprintln!("10,000 archive headers, 100 measurements: projection writes 20000 -> {followups}");
}
