//! Submission-scoped explanations from the cached status projection.
use super::*;

pub(super) fn contains(view: Option<&wire::StatusView>, source: &str) -> bool {
    view.is_some_and(|view| view.delays.iter().any(|delay| delay.source == source))
}

pub(super) fn status(view: Option<&wire::StatusView>, source: &str, status: Status) -> Status {
    if matches!(
        status,
        Status::Current | Status::Unknown | Status::CheckoutWaiting | Status::LocalBehind
    ) && contains(view, source)
    {
        Status::IntegrationWaiting
    } else {
        status
    }
}

fn text(delay: &wire::SyncDelay) -> String {
    let mut text = crate::tr!("Einreichung #{} · {}", delay.integration, delay.blocker);
    if let Some(command) = delay.command {
        text.push_str(&crate::tr!(" · Auftrag {}", command));
    }
    text
}

fn show(ui: &mut egui::Ui, delay: &wire::SyncDelay, now: u64) {
    ui.label(RichText::new(text(delay)).size(design::LIST_CARD_DETAIL_SIZE));
    if let Some(due) = delay.retry_at_ms {
        let next = if due > now {
            crate::tr!("Neuer Versuch in {} s.", (due - now).div_ceil(1000))
        } else {
            crate::tr!("Warte auf nächsten automatischen Versuch.").to_owned()
        };
        ui.colored_label(BLUE, next);
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
}

pub(super) fn target(
    ui: &mut egui::Ui,
    view: Option<&wire::StatusView>,
    source: &str,
    connected: bool,
) {
    if !connected {
        return;
    }
    for delay in view
        .into_iter()
        .flat_map(|view| &view.delays)
        .filter(|delay| delay.source == source)
    {
        show(ui, delay, crate::overview::now_ms());
    }
}

pub(super) fn unassigned(ui: &mut egui::Ui, app: &App, project: ProjectId, runners: &[Row]) {
    let Some(view) = current_view(app, project) else {
        return;
    };
    let sources: std::collections::BTreeSet<_> = local_targets(app, project)
        .iter()
        .map(|copy| format!("desktop/{}", copy.desktop))
        .chain(
            runners
                .iter()
                .map(|runner| format!("personal/{}", runner.id)),
        )
        .collect();
    for delay in &view.delays {
        if !sources.contains(&delay.source) {
            ui.label(RichText::new(&delay.source).strong());
            show(ui, delay, crate::overview::now_ms());
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/project_sync_view/delays_tests.rs"]
mod tests;
