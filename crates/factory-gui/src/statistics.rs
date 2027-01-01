use crate::{app::App, design};
use factory_core::statistics::Statistics;

mod table;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub kind: &'static str,
    pub id: String,
}
impl Target {
    pub fn path(&self) -> String {
        format!(
            "/v1/{}/{}/statistics",
            if self.kind == "intent" {
                "tickets"
            } else {
                "directs"
            },
            self.id
        )
    }
}
#[derive(Default)]
pub(crate) struct State {
    target: Option<Target>,
    result: Option<Result<Statistics, String>>,
    pending: bool,
    dirty: bool,
    request: factory_core::RequestId,
}
pub(crate) fn open(app: &mut App, target: Target) {
    app.statistics = State {
        target: Some(target.clone()),
        pending: true,
        ..Default::default()
    };
    app.backend.statistics(target, app.statistics.request);
}
pub(crate) fn changed(app: &mut App, id: &str) {
    let Some(target) = app
        .statistics
        .target
        .clone()
        .filter(|t| id.is_empty() || t.id == id)
    else {
        return;
    };
    // A reconnected backend may have cancelled the old generation's read.
    // Waiting for that old reply would leave the dialog loading indefinitely.
    if id.is_empty() {
        app.statistics.pending = false;
        app.statistics.dirty = false;
    }
    if app.statistics.pending {
        app.statistics.dirty = true;
    } else {
        app.statistics.pending = true;
        app.statistics.request = factory_core::RequestId::new();
        app.backend.statistics(target, app.statistics.request);
    }
}
pub(crate) fn receive(
    app: &mut App,
    target: Target,
    request: factory_core::RequestId,
    result: Result<Statistics, String>,
) {
    if app.statistics.target.as_ref() != Some(&target) || request != app.statistics.request {
        return;
    }
    app.statistics.pending = false;
    app.statistics.result = Some(result);
    if std::mem::take(&mut app.statistics.dirty) {
        changed(app, &target.id);
    }
}

pub(crate) fn show(ctx: &egui::Context, app: &mut App) {
    if app.statistics.target.is_none() {
        return;
    }
    let size = design::dialog_content_size(ctx.content_rect().size());
    let modal = egui::Modal::new(egui::Id::new("execution-statistics"))
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x.min(720.0));
            // An auto-sized modal remembers its previous height (including the
            // small loading state). Reset the content limit so the scroll area
            // can grow when results arrive and when the window gets larger.
            ui.set_max_height(size.y);
            let close_button = design::dialog_header(ui, crate::tr!("Statistik"));
            #[cfg(test)]
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new("test-statistics-close"), close_button.rect)
            });
            let close = close_button.clicked();
            egui::ScrollArea::vertical()
                .max_height(ui.available_height())
                .show(ui, |ui| match &app.statistics.result {
                    None => {
                        crate::skeleton::show(ui, crate::skeleton::Kind::Rows);
                    }
                    Some(Err(error)) => {
                        ui.colored_label(crate::app::RED, error);
                    }
                    Some(Ok(statistics)) => {
                        table::show(ui, statistics);
                    }
                });
            close
        });
    #[cfg(test)]
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-statistics-dialog"), modal.response.rect));
    if modal.inner || modal.should_close() {
        app.statistics = State::default();
    }
}

#[cfg(test)]
#[path = "../tests/unit/statistics/tests.rs"]
mod tests;
