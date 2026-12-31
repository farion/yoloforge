use super::*;

fn role(command: &RunnerCommand) -> &str {
    match intent_run_stage(command) {
        "Integrator" => "Agent Merge",
        "Discussion" => crate::tr!("Diskussion"),
        other => other,
    }
}

pub(super) fn label(command: &RunnerCommand, number: usize) -> String {
    title(command, number)
}

fn title(command: &RunnerCommand, number: usize) -> String {
    format!("{} · {} {}", role(command), crate::tr!("Lauf"), number)
}

/// A run boundary is neutral structure, not another Factory action or a
/// retrospectively completed status at the start of the run.
pub(super) fn show(ui: &mut egui::Ui, command: &RunnerCommand, number: usize) -> egui::Response {
    let height = conversation::line_height(ui);
    ui.add_space(height * 0.5);
    let bounds = ui.available_rect_before_wrap();
    let heading = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(24, 0))
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(title(command, number))
                            .monospace()
                            .size(conversation::CLI_FONT_SIZE)
                            .strong(),
                    )
                    .wrap(),
                )
            })
            .inner
        })
        .inner;
    let y = heading.rect.center().y;
    for (from, to) in [
        (bounds.left(), heading.rect.left() - 8.0),
        (heading.rect.right() + 8.0, bounds.right()),
    ] {
        if to > from {
            ui.painter().line_segment(
                [egui::pos2(from, y), egui::pos2(to, y)],
                egui::Stroke::new(1.0_f32, design::SEPARATOR_COLOR),
            );
        }
    }
    let time = ui
        .with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(timestamp(command.created_unix_ms))
                        .monospace()
                        .size(conversation::CLI_FONT_SIZE)
                        .color(MUTED),
                )
                .wrap(),
            )
        })
        .inner;
    heading.union(time)
}

/// Generic execution events previously omitted the Implementer identity.
/// Preserve the original event and details, and qualify it at presentation.
pub(super) fn event_message(
    event: &TaskHistoryEntry,
    commands: &BTreeMap<CommandId, RunnerCommand>,
) -> String {
    if event
        .command_id
        .and_then(|id| commands.get(&id))
        .is_some_and(|command| intent_run_stage(command) == "Implementer")
    {
        format!("Implementer · {}", event.message)
    } else {
        event.message.clone()
    }
}
