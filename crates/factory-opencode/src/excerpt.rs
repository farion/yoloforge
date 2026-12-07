use anyhow::{ensure, Context, Result};
use factory_core::{ExcerptMessage, SESSION_ACTIVITY_MAX_CHARS};
use serde_json::Value;

pub(super) fn prompt_may_be_on_older_page(page: &Value) -> bool {
    page["cursor"]["next"].is_string()
        && page["data"].as_array().is_some_and(|items| {
            !items.is_empty() && items.iter().all(|item| item["type"] != "user")
        })
}

/// The current turn only. Do not expose prompts, reasoning, tool inputs or outputs.
pub(super) fn activity(page: &Value, prompt_id: &str, older_prompt_confirmed: bool) -> Option<String> {
    let items = page["data"].as_array()?;
    let turn = items.iter().take_while(|item| item["type"] != "user");
    // A continuation may initially return the previous turn. Require proof that
    // the current prompt exists even when it has paged out of the excerpt.
    let belongs_to_turn = items.iter().find(|item| item["type"] == "user")
        .map_or(older_prompt_confirmed, |user| user["id"] == prompt_id);
    if !belongs_to_turn {
        return None;
    }
    const ROWS: usize = 3;
    let mut rows = Vec::new();
    let mut text_rows = |text: &str| {
        for line in text.lines().rev().map(str::trim).filter(|line| !line.is_empty()) {
            let mut chars = line.chars().filter(|c| !c.is_control());
            let mut row: String = chars.by_ref().take(SESSION_ACTIVITY_MAX_CHARS).collect();
            if chars.next().is_some() {
                row.pop();
                row.push('…');
            }
            if !row.trim().is_empty() { rows.push(row); }
            if rows.len() == ROWS { break; }
        }
        rows.len() == ROWS
    };
    'turn: for item in turn.filter(|item| item["type"] == "assistant") {
        let mut content_text = false;
        for part in item["content"].as_array().into_iter().flatten().rev() {
            match part["type"].as_str() {
                Some("text") => {
                    if let Some(text) = part["text"].as_str().filter(|t| !t.trim().is_empty()) {
                        content_text = true;
                        if text_rows(text) { break 'turn; }
                    }
                }
                Some("tool") => {
                    let Some(name) = part["name"].as_str() else { continue; };
                    if name.is_empty() || name.len() > 100 || name.chars().any(char::is_control) {
                        continue;
                    }
                    let status = part["state"]["status"].as_str()
                        .filter(|status| matches!(*status, "running" | "streaming" | "completed" | "error"));
                    let line = status.map_or_else(|| format!("Tool: {name}"), |status| format!("Tool: {name} · {status}"));
                    if text_rows(&line) { break 'turn; }
                }
                _ => {}
            }
        }
        if !content_text && item["text"].as_str().is_some_and(&mut text_rows) { break; }
    }
    if rows.is_empty() { return None; }
    let limit = (SESSION_ACTIVITY_MAX_CHARS + 1) / rows.len() - 1;
    for row in &mut rows {
        if let Some((end, _)) = row.char_indices().nth(limit) {
            row.truncate(end);
            row.pop();
            row.push('…');
        }
    }
    rows.reverse();
    Some(rows.join("\n"))
}

pub(super) fn project(value: Value) -> Result<(Vec<ExcerptMessage>, bool)> {
    let items = value["data"]
        .as_array()
        .context("Invalid messages response")?;
    let cursor = value
        .get("cursor")
        .and_then(Value::as_object)
        .context("Missing messages cursor")?;
    let next = cursor.get("next").unwrap_or(&Value::Null);
    ensure!(next.is_null() || next.is_string(), "Invalid next cursor");
    let mut older = !next.is_null() || items.len() > 32;
    let mut budget = 131072;
    let mut messages = Vec::new();
    let mut ids = std::collections::HashSet::new();
    for item in items.iter().take(32) {
        if budget == 0 {
            older = true;
            break;
        }
        let id = item["id"].as_str().context("Message ID missing")?;
        let kind = item["type"].as_str().context("Message type missing")?;
        ensure!(
            !id.is_empty()
                && id.len() <= 200
                && !id.chars().any(char::is_control)
                && ids.insert(id),
            "Invalid message ID"
        );
        ensure!(
            !kind.is_empty() && kind.len() <= 80 && !kind.chars().any(char::is_control),
            "Invalid message type"
        );
        let mut text = String::new();
        let mut omitted = false;
        if let Some(t) = item["text"].as_str() {
            text.push_str(t);
        }
        if kind == "compaction" {
            if let Some(summary) = item["summary"].as_str() {
                text.push_str(summary);
            }
            let error = &item["error"];
            if !error.is_null() {
                if !text.is_empty() { text.push('\n'); }
                text.push_str(&error["message"].as_str().or_else(|| error.as_str())
                    .map(str::to_owned).unwrap_or_else(|| error.to_string()));
            }
        }
        if let Some(parts) = item["content"].as_array() {
            for part in parts {
                match part["type"].as_str() {
                    Some("text") => {
                        if let Some(t) = part["text"].as_str() {
                            text.push_str(t);
                            text.push('\n');
                        }
                    }
                    Some("tool") => {
                        let state = &part["state"];
                        text.push_str(&format!(
                            "\n[Tool: {} | {}]\nInput: {}\n",
                            part["name"].as_str().unwrap_or("?"),
                            state["status"].as_str().unwrap_or("?"),
                            state["input"]
                        ));
                        if let Some(content) = state["content"].as_array() {
                            for output in content {
                                if let Some(t) =
                                    output["text"].as_str().filter(|_| output["type"] == "text")
                                {
                                    text.push_str(t);
                                    text.push('\n');
                                } else {
                                    text.push_str("[Nicht-textuelle Toolausgabe ausgelassen]\n");
                                    omitted = true;
                                }
                            }
                        }
                        if let Some(error) = state.get("error") {
                            text.push_str(&format!("Fehler: {error}\n"));
                        }
                    }
                    _ => {
                        text.push_str("[Nicht dargestellter Nachrichteninhalt]\n");
                        omitted = true;
                    }
                }
            }
        }
        if item["files"].as_array().is_some_and(|v| !v.is_empty()) {
            text.push_str("\n[Dateianhaenge nicht eingebettet]");
            omitted = true;
        }
        if text.is_empty() {
            text = "[Kein darstellbarer Text; Metadaten nicht eingebettet]".into();
            omitted = true;
        }
        let mut end = text.len().min(8192).min(budget);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let truncated = omitted || end < text.len();
        text.truncate(end);
        budget -= text.len();
        messages.push(ExcerptMessage {
            id: id.into(),
            kind: kind.into(),
            text,
            truncated,
        });
    }
    messages.reverse();
    Ok((messages, older))
}

#[cfg(test)]
mod tests {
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
        assert_eq!(activity(&page, "prompt", false).as_deref(), Some("Preparing checks\nTool: shell · running"));
        assert_eq!(activity(&page, "other-prompt", false), None);
        page["data"][0]["content"].as_array_mut().unwrap().push(json!({"type":"text", "text":"Checks passed"}));
        assert_eq!(activity(&page, "prompt", false).as_deref(), Some("Preparing checks\nTool: shell · running\nChecks passed"));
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
        assert_eq!(activity(&page, "prompt", false).as_deref(),
            Some("Second activity\nThird activity\nFourth activity"));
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
}
