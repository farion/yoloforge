use crate::model::Page;
use egui::{load::TexturePoll, Color32, Image, ImageSource, Pos2, Rect, Ui, Vec2};

fn artwork(page: Page) -> Option<ImageSource<'static>> {
    Some(match page {
        Page::Overview => egui::include_image!("../../../assets/overview.png"),
        Page::Tasks => egui::include_image!("../../../assets/intents.png"),
        Page::Sessions => egui::include_image!("../../../assets/directs.png"),
        Page::ProjectActivity => {
            egui::include_image!("../../../assets/activity.png")
        }
        Page::Releases => egui::include_image!("../../../assets/releases.png"),
        Page::Synchronization => egui::include_image!("../../../assets/synchronization.png"),
        Page::Infrastructure => egui::include_image!("../../../assets/infrastructure.png"),
        _ => return None,
    })
}

fn cover_uv(viewport: Vec2, image: Vec2) -> Rect {
    let scale = (viewport.x / image.x).max(viewport.y / image.y);
    Rect::from_center_size(Pos2::new(0.5, 0.5), viewport / (image * scale))
}

pub(crate) fn paint(ui: &Ui, page: Page) {
    let Some(artwork) = artwork(page) else { return };
    // The clip rect includes the panel margins and excludes the header and sidebar.
    let rect = ui.clip_rect();
    if !rect.is_positive() {
        return;
    }
    if let Ok(TexturePoll::Ready { texture }) =
        Image::new(artwork).load_for_size(ui.ctx(), rect.size())
    {
        ui.painter().image(
            texture.id,
            rect,
            cover_uv(rect.size(), texture.size),
            Color32::WHITE,
        );
    }
}

#[cfg(test)]
#[path = "../tests/unit/view_background/tests.rs"]
mod tests;
