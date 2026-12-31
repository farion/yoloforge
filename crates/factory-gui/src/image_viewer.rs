mod geometry;
mod worker;
pub(crate) use worker::Source;

use geometry::{ImageInfo, Tile, View};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct ImageViewer {
    worker: Option<worker::Worker>,
    info: Option<ImageInfo>,
    view: View,
    textures: BTreeMap<Tile, egui::TextureHandle>,
    loading: bool,
    decoded: Vec<(Tile, egui::ColorImage)>,
    error: Option<String>,
    drag_pointer: Option<egui::Pos2>,
}

impl ImageViewer {
    pub fn prepare(&mut self, ui: &egui::Ui, source: &Source) -> Option<&str> {
        if self.worker.is_none() {
            let side = ui.ctx().input(|i| i.max_texture_side).clamp(1, 512) as u32;
            self.worker = Some(worker::Worker::start(
                source.clone(),
                side,
                ui.ctx().clone(),
            ));
        }
        let worker = self.worker.as_ref().unwrap();
        while let Ok(reply) = worker.replies.try_recv() {
            match reply {
                worker::Reply::Ready(info) => self.info = Some(info),
                worker::Reply::Pixels(pixels) => {
                    self.loading = false;
                    self.decoded = pixels;
                }
                worker::Reply::Failed(error) => self.error = Some(error),
            }
        }
        self.error.as_deref()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        let Some(worker) = &self.worker else {
            return;
        };
        let ppp = ui.ctx().pixels_per_point();
        let top = ui.cursor().top();
        let mut zoom_action = None;
        ui.horizontal_wrapped(|ui| {
            let fit = ui.add_enabled(
                self.info.is_some(),
                egui::Button::new(crate::tr!("Einpassen")),
            );
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("test-image-fit"), fit.rect));
            if fit.clicked() {
                self.view.fitting = true;
            }
            let actual = ui
                .add_enabled(self.info.is_some(), egui::Button::new(crate::tr!("100 %")))
                .on_hover_text(crate::tr!("Ein Bildpixel pro Displaypixel"));
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("test-image-actual"), actual.rect));
            if actual.clicked() {
                self.view.actual(ppp);
            }
            for (label, factor) in [
                (crate::tr!("Verkleinern"), 0.5),
                (crate::tr!("Vergrößern"), 2.0),
            ] {
                if ui
                    .add_enabled(self.info.is_some(), egui::Button::new(label))
                    .clicked()
                {
                    zoom_action = Some(factor);
                }
            }
            if self.info.is_some() {
                ui.label(format!("{:.0} %", self.view.scale * ppp * 100.0));
            }
        });
        let size = egui::vec2(size.x, (size.y - (ui.cursor().top() - top)).max(1.0));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::drag());
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("test-original-image-surface"), rect));
        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let Some(info) = self.info else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                crate::tr!("Bild lädt …"),
                egui::FontId::proportional(14.0),
                ui.visuals().text_color(),
            );
            return;
        };
        if self.view.fitting {
            self.view.fit(info.size(), size, ppp);
        }
        if let Some(factor) = zoom_action {
            self.view
                .zoom(factor, egui::Vec2::ZERO, info.size(), size, ppp);
        }
        if response.drag_started() {
            self.drag_pointer = ui.input(|i| i.pointer.press_origin());
        }
        if response.dragged() {
            self.view.fitting = false;
            if let Some(position) = response.interact_pointer_pos() {
                if let Some(previous) = self.drag_pointer {
                    self.view.pan += position - previous;
                }
                self.drag_pointer = Some(position);
            }
        }
        if response.drag_stopped() {
            self.drag_pointer = None;
        }
        if response.hovered() {
            let (zoom, scroll, ctrl, pointer) = ui.input(|i| {
                (
                    i.zoom_delta(),
                    i.smooth_scroll_delta,
                    i.modifiers.ctrl || i.modifiers.command,
                    i.pointer.hover_pos(),
                )
            });
            let factor = if zoom != 1.0 {
                zoom
            } else if ctrl {
                (scroll.y * 0.003).exp()
            } else {
                1.0
            };
            if factor != 1.0 {
                self.view.zoom(
                    factor,
                    pointer.unwrap_or(rect.center()) - rect.center(),
                    info.size(),
                    size,
                    ppp,
                );
            } else if scroll != egui::Vec2::ZERO && !ctrl {
                self.view.fitting = false;
                self.view.pan += scroll;
            }
        }
        self.view.constrain(info.size(), size);
        let Some(needed) = info.visible(self.view, rect, ppp) else {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER,
                crate::tr!("Die Ansicht überschreitet das Texturbudget (128 MiB). Fenster verkleinern oder Einpassen wählen."),
                egui::FontId::proportional(14.0), ui.visuals().error_fg_color);
            return;
        };
        // A reply may belong to a previous zoom or pan. Only upload and paint
        // tiles matching this frame's source level and visible coordinates.
        let visible: BTreeSet<_> = needed.into_iter().collect();
        self.textures.retain(|tile, _| visible.contains(tile));
        if !self.decoded.is_empty() {
            let _span = crate::render_profile::Span::new("image.tiles_upload");
            for (tile, pixels) in self.decoded.drain(..) {
                if visible.contains(&tile) {
                    let texture = ui.ctx().load_texture(
                        format!("original-{tile:?}"),
                        pixels,
                        egui::TextureOptions::NEAREST,
                    );
                    self.textures.insert(tile, texture);
                }
            }
        }
        if !self.loading && visible.len() != self.textures.len() {
            let missing = visible
                .into_iter()
                .filter(|t| !self.textures.contains_key(t))
                .collect();
            self.loading = worker.requests.try_send(missing).is_ok();
        }
        let bounds = self.view.bounds(info.size(), rect, ppp);
        for (tile, texture) in &self.textures {
            let original = info.tile_rect(*tile);
            let target = egui::Rect::from_min_size(
                bounds.min + original.min.to_vec2() * self.view.scale,
                original.size() * self.view.scale,
            );
            let clipped = target.intersect(bounds).intersect(rect);
            if !clipped.is_positive() {
                continue;
            }
            let uv = egui::Rect::from_min_max(
                ((clipped.min - target.min) / target.size()).to_pos2(),
                ((clipped.max - target.min) / target.size()).to_pos2(),
            );
            painter.image(texture.id(), clipped, uv, egui::Color32::WHITE);
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Image,
                true,
                crate::tr!("Bildbetrachter: Zoom und Verschieben"),
            )
        });
    }
}

pub(crate) fn workspace_image_name(target: &str) -> Option<String> {
    let path = target.split(['#', '?']).next()?;
    let name = path.rsplit(['/', '\\']).next()?;
    let (_, extension) = name.rsplit_once('.')?;
    let format = image::ImageFormat::from_extension(extension)?;
    matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::Gif
            | image::ImageFormat::WebP
    )
    .then(|| name.to_owned())
}

#[cfg(test)]
#[path = "../tests/unit/image_viewer_tests.rs"]
mod tests;
