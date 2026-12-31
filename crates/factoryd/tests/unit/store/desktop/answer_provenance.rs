use super::*;
use serde_json::json;

#[test]
fn stateless_answer_provenance_requires_the_actual_answer_request_and_agent_decision() {
    assert_eq!(
        agent_name(
            Some("answer-1"),
            "answer-1",
            "answer queued: follows the intent",
            "orchestrator-question"
        ),
        Some("Orchestrator")
    );
    assert_eq!(
        agent_name(
            Some("answer-1"),
            "answer-1",
            "answer queued: approved project FAQ source revision 2",
            "implementer"
        ),
        Some("Factory")
    );
    for (answer, request, outcome, role) in [
        (
            None,
            "answer-1",
            "answer queued: follows the intent",
            "orchestrator-question",
        ),
        (
            Some("manual-answer"),
            "answer-1",
            "answer queued: follows the intent",
            "orchestrator-question",
        ),
        (
            Some("answer-1"),
            "answer-1",
            "human: user must decide",
            "orchestrator-question",
        ),
        (
            Some("answer-1"),
            "answer-1",
            "pending",
            "orchestrator-question",
        ),
        (
            Some("answer-1"),
            "answer-1",
            "answer queued: approved project FAQ",
            "implementer",
        ),
        (
            Some(""),
            "",
            "answer queued: invalid request",
            "orchestrator-question",
        ),
    ] {
        assert_eq!(agent_name(answer, request, outcome, role), None);
    }
}

#[test]
fn stateless_answer_provenance_annotates_only_the_exact_native_question_without_changing_content() {
    for key in ["content", "parts"] {
        let mut message = json!({"id":"message-1"});
        message[key] = json!([
            {"type":"tool","name":"question","id":"call-1","state":{"metadata":{"answers":[["A"]]},"output":"original"}},
            {"type":"tool","tool":"question","callID":"call-2","state":{"output":"other question"}},
            {"type":"tool","name":"shell","id":"call-1","state":{"output":"not a question"}}
        ]);
        let mut messages = BTreeMap::from([(1, message.clone())]);
        let authors = BTreeMap::from([(
            ("message-1".into(), "call-1".into()),
            (
                "Orchestrator".into(),
                "Follows the explicit intent, including ü and →.".into(),
            ),
        )]);
        project(&mut messages, &authors);
        assert_eq!(messages[&1][key][0][ANSWER_AGENT], "Orchestrator");
        assert_eq!(
            messages[&1][key][0][ANSWER_REASON],
            "Follows the explicit intent, including ü and →."
        );
        messages.get_mut(&1).unwrap()[key][0]
            .as_object_mut()
            .unwrap()
            .remove(ANSWER_AGENT);
        messages.get_mut(&1).unwrap()[key][0]
            .as_object_mut()
            .unwrap()
            .remove(ANSWER_REASON);
        assert_eq!(messages[&1], message);
        project(
            &mut messages,
            &BTreeMap::from([(
                ("different-message".into(), "call-1".into()),
                ("Orchestrator".into(), "Different decision".into()),
            )]),
        );
        assert_eq!(messages[&1], message);
    }
}
