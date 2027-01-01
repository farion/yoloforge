use super::*;

impl App {
    /// Reuse the bounded archive preview cache and its background reads in all card views.
    pub(super) fn card_cli_preview(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        command: Option<&RunnerCommand>,
        git: &[String],
        hidden: bool,
    ) {
        if hidden {
            return;
        }
        let lines = self.factory_flow.activity_lines(command.map(|run| run.id));
        if command.is_some() || !git.is_empty() {
            ui.add_space(4.0);
        }
        if command.is_some() {
            crate::overview::inline_activity(ui, lines.unwrap_or_default());
        } else if !git.is_empty() {
            let lines: Vec<conversation::PreviewLine> = git
                .iter()
                .map(|line| {
                    egui::text::LayoutJob::simple(
                        line.clone(),
                        egui::FontId::monospace(11.0),
                        MUTED,
                        f32::INFINITY,
                    )
                    .into()
                })
                .collect();
            crate::overview::inline_activity(ui, &lines);
        }
        crate::overview::poll_activity(
            ui,
            self,
            snapshot,
            command.into_iter().map(|run| run.id).collect(),
        );
    }

    pub(super) fn card_runner_model(
        &self,
        snapshot: &Snapshot,
        command: Option<&RunnerCommand>,
        project: ProjectId,
    ) -> String {
        let project = snapshot.projects.iter().find(|p| p.id == project);
        let runner = command
            .map(|run| run.runner_id)
            .or_else(|| project.and_then(|p| p.setup.as_ref().map(|setup| setup.runner_id)));
        let name = runner
            .and_then(|id| {
                snapshot
                    .runner_names
                    .get(&id)
                    .map(String::as_str)
                    .or_else(|| {
                        snapshot
                            .runners
                            .iter()
                            .find(|r| r.id == id)
                            .map(|r| r.name.as_str())
                    })
            })
            .unwrap_or("Auto Runner");
        let profile = command
            .and_then(|run| run.agent_spec.as_ref().map(|spec| &spec.profile))
            .or_else(|| project.map(|p| &p.profile));
        let accesses = self
            .models
            .factory
            .value
            .as_ref()
            .map_or(&[][..], |settings| settings.accesses.as_slice());
        let model =
            profile.and_then(|profile| crate::overview::card_model_label(profile, accesses));
        model.map_or_else(|| name.to_owned(), |model| format!("{name} · {model}"))
    }
}
