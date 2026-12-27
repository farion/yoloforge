use super::*;
use super::tools::pretty_tool_value;

pub(super) const BACKGROUND:Color32=Color32::from_rgb(17,35,31);
pub(super) const START_BACKGROUND:Color32=Color32::from_rgb(17,35,38);

pub(super) fn start_input(input: &Value) -> Vec<String> {
    let decoded = input.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(Value::is_object);
    let input = decoded.as_ref().unwrap_or(input);
    if let Some(fields) = input.as_object() {
        fields.iter().map(|(key, value)| format!("{key}: {}", pretty_tool_value(value))).collect()
    } else if input.is_null() {
        Vec::new()
    } else {
        vec![pretty_tool_value(input)]
    }
}

fn marked_block(ui:&mut egui::Ui,fill:Color32,marker:Color32,body:impl FnOnce(&mut egui::Ui))->egui::Response {
    let background=ui.painter().add(egui::epaint::Shape::Noop);
    let response=transcript_block(ui,Color32::TRANSPARENT,body);
    paint_marked_background(ui,background,response.rect,fill,marker,USER_MARKER_WIDTH);
    response
}

pub(super) fn render_start(ui:&mut egui::Ui,tool:&Value,source:Option<ToolSelection>) {
    let title=crate::tr!("Subagent · Start");
    let input=tool_input(tool);
    let output=tool_output(tool);
    let error=tool["state"].get("error").or_else(||tool.get("error")).filter(|v|!v.is_null());
    let failed=matches!(tool_status(tool),"error"|"failed");
    let response=marked_block(ui,START_BACKGROUND,PETROL,|ui| {
        ui.colored_label(if failed {RED}else{PETROL},title);
        for field in start_input(input) {read_text(ui,&field,true);}
        if !output.is_empty() {read_text(ui,&output,true);}
        if failed || error.is_some() {
            ui.colored_label(RED,crate::tr!("Toolfehler"));
            if let Some(error)=error {read_text(ui,&pretty_tool_value(error),true);}
        }
        if input.is_null() && output.is_empty() && error.is_none() {
            read_text(ui,&pretty_tool_value(tool),true);
        }
    });
    if let Some(source)=source {
        if response.clone().interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            ui.data_mut(|data|data.insert_temp(tool_dialog_id(),source));
        }
    }
    copy_block(ui,&response,||format!("{title}\n{}",pretty_tool_value(tool)));
}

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
    let metadata = attributes.iter().filter(|(key, _)| *key != "kind")
        .map(|(key, value)| format!("{key}: {value}")).collect::<Vec<_>>().join(" · ");
    let response=marked_block(ui,BACKGROUND,GREEN,|ui| {
        ui.colored_label(color, crate::tr!("Subagent · Rückmeldung"));
        ui.add(egui::Label::new(RichText::new(&metadata).monospace().color(MUTED)).wrap().selectable(true));
        markdown(ui, app, body);
    });
    copy_block(ui,&response,||format!("{}\n{metadata}\n\n{body}",crate::tr!("Subagent · Rückmeldung")));
    true
}

pub(super) fn is_spawn(tool: &Value) -> bool {
    tool_name(tool) == "subagent"
}
