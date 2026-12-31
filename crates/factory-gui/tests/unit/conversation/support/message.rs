#[cfg(test)]
fn message(
    ui: &mut egui::Ui,
    app: &mut App,
    command: CommandId,
    entry: &ArchivedMessage,
    versions: bool,
) -> egui::Response {
    message_content(
        ui,
        app,
        command,
        &Arc::new(entry.clone()),
        versions,
        None,
        true,
        false,
    )
}
