#[cfg(test)]
fn archived_tool_row(
    ui: &mut egui::Ui,
    part: &Value,
    command: CommandId,
    entry: &ArchivedMessage,
    index: Option<usize>,
    revision: bool,
) {
    render_tool_row(
        ui,
        part,
        Some(ToolSelection::new(command, entry, index, part, revision)),
        TOOL_BACKGROUND,
    );
}
