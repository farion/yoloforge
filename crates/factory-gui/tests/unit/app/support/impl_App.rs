impl App {
    #[cfg(test)]
    pub fn notification_target(&self, n: &Notification) -> Option<Target> {
        let Some(project) = n.project_id else {
            return Some(Target::Diagnose(None));
        };
        if let Some(q) = n.question_id {
            let session = self
                .snapshot
                .as_ref()?
                .questions
                .iter()
                .find(|v| v.id == q)?
                .session_id
                .clone();
            return Some(Target::Questions(project, session));
        }
        if let Some(t) = n.ticket_id.filter(|id| {
            self.snapshot
                .as_ref()
                .is_some_and(|s| s.tickets.iter().any(|t| t.id == *id))
        }) {
            return Some(if n.kind == INTENT_ATTENTION_EVENT {
                Target::IntentProblem(project, t)
            } else {
                Target::Task(project, t)
            });
        }
        if let Some(id) = n.command_id {
            let snapshot = self.snapshot.as_ref()?;
            let c = snapshot.commands.iter().find(|c| c.id == id)?;
            if c.kind != CommandKind::RunAgent {
                if c.kind == CommandKind::PrepareWorkspace
                    && snapshot
                        .streams
                        .iter()
                        .any(|w| w.id == c.stream_id && w.goal == "Orchestrator")
                {
                    return Some(Target::RunDetails(c.id));
                }
                return Some(Target::Diagnose(Some(project)));
            }
            return Some(Target::Session(project, c.session_root()));
        }
        Some(Target::Diagnose(Some(project)))
    }
}
