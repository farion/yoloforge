use super::*;

/// Background delivery uses synthetic messages or native user-role messages.
pub(super) fn result(value: &Value) -> Option<(Vec<(&str, &str)>, &str)> {
    if !matches!(value["type"].as_str().or(value["role"].as_str()), Some("synthetic" | "user")) {
        return None;
    }
    // User messages are the native transport for background delivery.
    let [Part::Text(text)] = parts(value)[..] else { return None };
    let mut rest = text.trim().strip_prefix("<background-result ")?;
    let mut attributes = Vec::new();
    loop {
        rest = rest.trim_start();
        if let Some(body) = rest.strip_prefix('>') {
            let body = body.strip_suffix("</background-result>")?;
            return attributes.iter().any(|&(key, value)| key == "kind" && value == "subagent")
                .then_some((attributes, body.trim_matches(['\r', '\n'])));
        }
        let (key, attr) = rest.split_once('=')?;
        let key = key.trim_end();
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
            return None;
        }
        let attr = attr.trim_start();
        let quote = attr.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, remainder) = attr[1..].split_once(quote)?;
        attributes.push((key, value));
        rest = remainder;
    }
}

pub(super) fn render(ui: &mut egui::Ui, app: &mut App, value: &Value) -> bool {
    let Some((attributes, body)) = result(value) else { return false };
    let state = attributes.iter().find(|(key, _)| *key == "state").map(|(_, value)| *value);
    let color = match state {
        Some("failed" | "error" | "cancelled" | "interrupted") => RED,
        Some("completed") => GREEN,
        _ => BLUE,
    };
    log_line(ui, LOG_INSET, |ui| {
        ui.colored_label(color, crate::tr!("Subagent · Rückmeldung"));
        let metadata = attributes.iter().filter(|(key, _)| *key != "kind")
            .map(|(key, value)| format!("{key}: {value}")).collect::<Vec<_>>().join(" · ");
        read_text(ui, &metadata, true);
        markdown(ui, app, body);
    });
    true
}

pub(super) fn is_spawn(tool: &Value) -> bool {
    tool_name(tool) == "subagent"
}
