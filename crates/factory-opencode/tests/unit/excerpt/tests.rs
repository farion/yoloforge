use super::*;
use serde_json::json;
#[test]
fn compaction_excerpt_preserves_summary_and_error_text() {
    let (messages, _) = project(json!({"cursor":{"next":null},"data":[
        {"id":"failed", "type":"compaction", "status":"failed", "error":{"message":"Model timed out"}},
        {"id":"completed", "type":"compaction", "status":"completed", "summary":"## Objective\n\n- Fix sync"},
    ]})).unwrap();
    assert_eq!(messages[0].kind, "compaction");
    assert_eq!(messages[0].text, "## Objective\n\n- Fix sync");
    assert_eq!(messages[1].text, "Model timed out");
    assert!(messages.iter().all(|message| !message.truncated));
}

#[test]
fn activity_reports_the_latest_three_lines_in_the_current_turn_without_tool_payloads() {
    let mut page = json!({"cursor":{"next":null},"data":[
        {"id":"new", "type":"assistant", "content":[
            {"type":"text", "text":"Preparing checks"},
            {"type":"tool", "name":"shell", "state":{"status":"running", "input":"secret input", "content":[{"type":"text", "text":"private output"}]}},
            {"type":"reasoning", "text":"private reasoning"}
        ]},
        {"id":"prompt", "type":"user", "text":"private prompt"},
        {"id":"old", "type":"assistant", "text":"Earlier turn"}
    ]});
    assert_eq!(
        activity(&page, "prompt", false).as_deref(),
        Some("Preparing checks\nTool: shell · running")
    );
    assert_eq!(activity(&page, "other-prompt", false), None);
    page["data"][0]["content"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"text", "text":"Checks passed"}));
    assert_eq!(
        activity(&page, "prompt", false).as_deref(),
        Some("Preparing checks\nTool: shell · running\nChecks passed")
    );
    page["data"][0]["content"][3]["text"] = json!("ä".repeat(SESSION_ACTIVITY_MAX_CHARS + 1));
    let preview = activity(&page, "prompt", false).unwrap();
    assert!(preview.chars().count() <= SESSION_ACTIVITY_MAX_CHARS);
    assert!(preview.ends_with('…'));
    page["data"].as_array_mut().unwrap().truncate(1);
    page["cursor"]["next"] = json!("older");
    assert!(prompt_may_be_on_older_page(&page));
    assert_eq!(activity(&page, "prompt", false), None);
    assert_eq!(activity(&page, "prompt", true), Some(preview));
}

#[test]
fn activity_rolls_across_assistant_messages_but_never_into_the_previous_turn() {
    let page = json!({"data":[
        {"type":"assistant","content":[{"type":"text","text":"Fourth activity"}]},
        {"type":"assistant","content":[{"type":"text","text":"First activity\nSecond activity\nThird activity"}]},
        {"type":"user","id":"prompt","text":"not an activity"},
        {"type":"assistant","text":"Previous turn"}
    ]});
    assert_eq!(
        activity(&page, "prompt", false).as_deref(),
        Some("Second activity\nThird activity\nFourth activity")
    );
}

#[test]
fn projects_tool_text_without_provider_state_and_bounds_unicode() {
    let (messages,older)=project(json!({"cursor":{"next":"older"},"data":[
        {"id":"msg_new","type":"assistant","providerState":"opaque","content":[{"type":"tool","name":"shell","state":{"status":"completed","input":{"command":"echo hello"},"content":[{"type":"text","text":"hello"},{"type":"file","data":"binary"}]}}]},
        {"id":"msg_old","type":"user","text":"界".repeat(4000)}
    ]})).unwrap();
    assert!(older);
    assert_eq!(messages[0].id, "msg_old");
    assert!(messages[0].truncated);
    assert!(messages[0].text.len() <= 8192);
    assert!(messages[1].text.contains("hello"));
    assert!(messages[1].text.contains("shell"));
    assert!(!messages[1].text.contains("opaque"));
    assert!(!messages[1].text.contains("binary"));
    assert!(messages[1].truncated);
}
#[test]
fn failed_shapes_are_not_empty_and_oversized_pages_are_marked() {
    assert!(project(json!({"data":[]})).is_err());
    assert!(project(json!({"cursor":{"next":null},"data":[{"type":"user"}]})).is_err());
    let data: Vec<_> = (0..32)
        .map(|n| json!({"id":format!("msg_{n}"),"type":"user","text":"x".repeat(8192)}))
        .collect();
    let (messages, older) = project(json!({"data":data,"cursor":{"next":null}})).unwrap();
    assert!(older);
    assert_eq!(messages.len(), 16);
    assert_eq!(messages.iter().map(|m| m.text.len()).sum::<usize>(), 131072);
}
