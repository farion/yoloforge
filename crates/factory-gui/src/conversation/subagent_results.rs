use super::tools::pretty_tool_value;
use super::*;

pub(super) const BACKGROUND: Color32 = Color32::from_rgb(17, 35, 35);
pub(super) const ACCENT: Color32 = Color32::from_rgb(79, 188, 159);

fn decoded_input(input: &Value) -> Value {
    input
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| input.clone())
}

pub(super) fn heading(description: &str, session: &str, event: &str) -> String {
    let mut fields = vec!["Subagent".to_owned()];
    if !description.is_empty() {
        fields.push(format!("\"{description}\""));
    }
    if !session.is_empty() {
        fields.push(session.to_owned());
    }
    fields.push(event.to_owned());
    fields.join(" ")
}

pub(super) fn start_session(input: &Value, output: &str) -> String {
    let input = decoded_input(input);
    input["sessionID"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            output
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .find(|token| token.starts_with("ses_"))
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

pub(super) fn start_output(output: &str) -> &str {
    // This suffix is transport guidance, not the subagent's answer. Original
    // tool data remains available through the existing tool dialog and copy.
    output
        .split_once("The subagent is working in the background (sessionID:")
        .map_or(output, |(before, _)| before)
        .trim()
        .trim_start_matches("sessionID:")
        .trim()
}

pub(super) fn start_input(input: &Value) -> Vec<String> {
    let input = decoded_input(input);
    if let Some(fields) = input.as_object() {
        fields
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "description" | "sessionID"))
            .map(|(key, value)| {
                if key == "prompt" {
                    pretty_tool_value(value)
                } else {
                    format!("{key}: {}", pretty_tool_value(value))
                }
            })
            .collect()
    } else if input.is_null() {
        Vec::new()
    } else {
        vec![pretty_tool_value(&input)]
    }
}

fn disclosure(ui: &mut egui::Ui, label: &str, body: impl FnOnce(&mut egui::Ui)) {
    let panel = egui::CollapsingHeader::new(RichText::new(label).monospace().color(MUTED))
        .default_open(false)
        .icon(|ui, open, response| {
            let glyph = if open > 0.5 {
                egui_phosphor::regular::MINUS
            } else {
                egui_phosphor::regular::PLUS
            };
            ui.painter().text(
                response.rect.center(),
                egui::Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(CLI_FONT_SIZE),
                MUTED,
            );
        })
        .show(ui, |ui| {
            ui.add_space(line_height(ui));
            body(ui);
        });
    let height = panel
        .body_response
        .as_ref()
        .map_or(0.0, |body| body.rect.height());
    let clicked = panel.header_response.clicked();
    let changed = ui.data_mut(|data| {
        let id = panel.header_response.id.with("body-height");
        let previous = data.get_temp::<f32>(id);
        data.insert_temp(id, height);
        clicked || previous.is_some_and(|old| (old - height).abs() > 0.5)
    });
    if changed {
        ui.data_mut(|data| data.insert_temp(resize_id(), true));
    }
    #[cfg(test)]
    ui.data_mut(|data| {
        data.insert_temp(
            egui::Id::new("test-subagent-disclosure"),
            panel.header_response.rect,
        )
    });
}

fn resize_id() -> egui::Id {
    egui::Id::new("subagent-disclosure-resized")
}

pub(super) fn take_resized(ui: &mut egui::Ui) -> bool {
    ui.data_mut(|data| data.remove_temp::<bool>(resize_id()).unwrap_or(false))
}

fn marked_block(
    ui: &mut egui::Ui,
    fill: Color32,
    marker: Color32,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let background = ui.painter().add(egui::epaint::Shape::Noop);
    let response = transcript_block(ui, Color32::TRANSPARENT, body);
    paint_marked_background(
        ui,
        background,
        response.rect,
        fill,
        marker,
        USER_MARKER_WIDTH,
    );
    response
}

pub(super) fn render_start(ui: &mut egui::Ui, tool: &Value, source: Option<ToolSelection>) {
    let input = tool_input(tool);
    let output = tool_output(tool);
    let decoded = decoded_input(input);
    let session = start_session(input, &output);
    let title = heading(
        decoded["description"].as_str().unwrap_or(""),
        &session,
        crate::tr!("Start"),
    );
    let error = tool["state"]
        .get("error")
        .or_else(|| tool.get("error"))
        .filter(|v| !v.is_null());
    let failed = matches!(tool_status(tool), "error" | "failed");
    let response = marked_block(ui, BACKGROUND, ACCENT, |ui| {
        let heading = ui.colored_label(if failed { RED } else { ACCENT }, &title);
        if let Some(source) = source {
            if heading
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                ui.data_mut(|data| data.insert_temp(tool_dialog_id(), source));
            }
        }
        disclosure(ui, crate::tr!("Prompt"), |ui| {
            for field in start_input(input) {
                read_text(ui, &field, true);
            }
            let visible = start_output(&output);
            if !visible.is_empty() && visible != session {
                read_text(ui, visible, true);
            }
            if failed || error.is_some() {
                ui.colored_label(RED, crate::tr!("Toolfehler"));
                if let Some(error) = error {
                    read_text(ui, &pretty_tool_value(error), true);
                }
            }
            if input.is_null() && output.is_empty() && error.is_none() {
                read_text(ui, &pretty_tool_value(tool), true);
            }
        });
    });
    copy_block(ui, &response, || {
        format!("{title}\n{}", pretty_tool_value(tool))
    });
}

/// Background delivery uses synthetic messages or native user-role messages.
pub(super) fn result(value: &Value) -> Option<(Vec<(&str, &str)>, &str)> {
    if !matches!(
        value["type"].as_str().or(value["role"].as_str()),
        Some("synthetic" | "user")
    ) {
        return None;
    }
    // User messages are the native transport for background delivery.
    let [Part::Text(text)] = parts(value)[..] else {
        return None;
    };
    let mut rest = text.trim().strip_prefix("<background-result ")?;
    let mut attributes = Vec::new();
    loop {
        rest = rest.trim_start();
        if let Some(body) = rest.strip_prefix('>') {
            let body = body.strip_suffix("</background-result>")?;
            return attributes
                .iter()
                .any(|&(key, value)| key == "kind" && value == "subagent")
                .then_some((attributes, body.trim_matches(['\r', '\n'])));
        }
        let (key, attr) = rest.split_once('=')?;
        let key = key.trim_end();
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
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
    let Some((attributes, body)) = result(value) else {
        return false;
    };
    let state = attributes
        .iter()
        .find(|(key, _)| *key == "state")
        .map(|(_, value)| *value);
    let color = match state {
        Some("failed" | "error" | "cancelled" | "interrupted") => RED,
        _ => ACCENT,
    };
    let get = |key| {
        attributes
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .unwrap_or("")
    };
    let event = if let Some(state) = state {
        format!("{}: {state}", crate::tr!("Rückmeldung"))
    } else {
        crate::tr!("Rückmeldung").to_owned()
    };
    let title = heading(get("description"), get("sessionID"), &event);
    let metadata = attributes
        .iter()
        .filter(|(key, _)| !matches!(*key, "kind" | "description" | "sessionID" | "state"))
        .map(|(key, value)| format!("{key}: {value}"))
        .collect::<Vec<_>>()
        .join(" · ");
    let response = marked_block(ui, BACKGROUND, ACCENT, |ui| {
        ui.colored_label(color, &title);
        disclosure(ui, crate::tr!("Antwort"), |ui| {
            if !metadata.is_empty() {
                read_text(ui, &metadata, true);
            }
            markdown(ui, app, body);
        });
    });
    copy_block(ui, &response, || format!("{title}\n{metadata}\n\n{body}"));
    true
}

pub(super) fn is_spawn(tool: &Value) -> bool {
    tool_name(tool) == "subagent"
}
