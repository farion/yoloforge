//! Optional project artwork: bounded raster upload, retained form draft and square display.
use crate::design;
use egui::{Rect, Response, Ui};
use factory_core::{Project, ProjectId, ProjectLogo, PROJECT_LOGO_SIDE};
use serde_json::{json, Value};
use std::{
    io::{Cursor, Read},
    path::Path,
    sync::{mpsc, Arc},
};

const SOURCE_LIMIT: u64 = 16 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Picker {
    receiver: Option<mpsc::Receiver<Result<Option<ProjectLogo>, String>>>,
}

impl Picker {
    pub fn busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        body: &mut Value,
        editing: bool,
        blocked: Option<&str>,
    ) -> Option<String> {
        let mut error = None;
        if let Some(receiver) = &self.receiver {
            match receiver.try_recv() {
                Ok(result) => {
                    self.receiver = None;
                    match result {
                        Ok(Some(image)) => set_draft(body, editing, Some(image)),
                        Ok(None) => {}
                        Err(message) => error = Some(message),
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.receiver = None;
                    error = Some(crate::tr!("Das Projektbild konnte nicht geladen werden.").into());
                }
            }
        }
        let image = draft_image(body, editing);
        design::settings_field(ui, crate::tr!("Projektlogo (optional)"), |ui| {
            ui.horizontal(|ui| {
                show_logo(
                    ui,
                    image.as_ref(),
                    body["name"].as_str().unwrap_or_default(),
                    64.0,
                );
                let blocked = blocked.or(design::picking(self.busy()));
                let choose = design::button(
                    ui,
                    egui::Button::new(if image.is_some() {
                        crate::tr!("Bild ersetzen …")
                    } else {
                        crate::tr!("Bild auswählen …")
                    }),
                    blocked,
                );
                let remove = image.as_ref().map(|_| {
                    design::icon_button(
                        ui,
                        egui_phosphor::regular::TRASH,
                        crate::tr!("Projektlogo entfernen"),
                        blocked,
                    )
                });
                #[cfg(test)]
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::new("test-project-logo-choose"), choose.rect);
                    data.insert_temp(
                        egui::Id::new("test-project-logo-remove"),
                        remove.as_ref().map(|r| r.rect),
                    );
                });
                if choose.clicked() {
                    self.open(ui.ctx().clone());
                }
                if remove.is_some_and(|r| r.clicked()) {
                    set_draft(body, editing, None);
                }
                if self.busy() {
                    ui.spinner();
                }
            });
            ui.colored_label(
                crate::app::MUTED,
                crate::tr!("PNG, JPEG, WebP oder GIF · wird mittig quadratisch zugeschnitten."),
            );
        });
        error
    }

    fn open(&mut self, ctx: egui::Context) {
        let (send, receive) = mpsc::channel();
        self.receiver = Some(receive);
        crate::native_dialog::spawn(move || {
            let result = rfd::FileDialog::new()
                .set_title(crate::tr!("Projektbild auswählen"))
                .add_filter(crate::tr!("Bilder"), &["png", "jpg", "jpeg", "webp", "gif"])
                .pick_file()
                .map(|path| load_image(&path))
                .transpose();
            let _ = send.send(result);
            ctx.request_repaint();
        });
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/project_logo/support/impl_Picker.rs"
));

pub(crate) fn set_draft(body: &mut Value, editing: bool, image: Option<ProjectLogo>) {
    body["logo"] = if editing {
        json!({ "image": image })
    } else {
        json!(image)
    };
}

pub(crate) fn draft_image(body: &Value, editing: bool) -> Option<ProjectLogo> {
    let value = if editing {
        &body["logo"]["image"]
    } else {
        &body["logo"]
    };
    serde_json::from_value(value.clone()).ok()
}

fn load_image(path: &Path) -> Result<ProjectLogo, String> {
    let file = std::fs::File::open(path)
        .map_err(|_| crate::tr!("Das Projektbild konnte nicht geladen werden.").to_string())?;
    if !file
        .metadata()
        .is_ok_and(|meta| meta.is_file() && meta.len() <= SOURCE_LIMIT)
    {
        return Err(crate::tr!("Das Projektbild darf höchstens 16 MiB groß sein.").into());
    }
    let mut bytes = vec![];
    file.take(SOURCE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| crate::tr!("Das Projektbild konnte nicht geladen werden.").to_string())?;
    if bytes.len() as u64 > SOURCE_LIMIT {
        return Err(crate::tr!("Das Projektbild darf höchstens 16 MiB groß sein.").into());
    }
    prepare_image(&bytes)
}

fn prepare_image(bytes: &[u8]) -> Result<ProjectLogo, String> {
    let invalid =
        || crate::tr!("Bitte ein gültiges PNG-, JPEG-, WebP- oder GIF-Bild auswählen.").to_string();
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| invalid())?;
    let format = reader
        .format()
        .filter(|format| {
            matches!(
                format,
                image::ImageFormat::Png
                    | image::ImageFormat::Jpeg
                    | image::ImageFormat::WebP
                    | image::ImageFormat::Gif
            )
        })
        .ok_or_else(invalid)?;
    let (width, height) = reader.into_dimensions().map_err(|_| invalid())?;
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || u64::from(width) * u64::from(height) > 16 * 1024 * 1024
    {
        return Err(crate::tr!(
            "Das Projektbild ist zu groß. Bitte höchstens 16 Megapixel verwenden."
        )
        .into());
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let square = reader
        .decode()
        .map_err(|_| invalid())?
        .resize_to_fill(
            PROJECT_LOGO_SIDE,
            PROJECT_LOGO_SIDE,
            image::imageops::FilterType::Lanczos3,
        )
        .to_rgba8();
    let mut png = Cursor::new(vec![]);
    image::DynamicImage::ImageRgba8(square)
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|_| invalid())?;
    ProjectLogo::from_png(png.get_ref()).map_err(|_| invalid())
}

fn image_source(ctx: &egui::Context, image: &ProjectLogo) -> Option<(String, Arc<[u8]>)> {
    type Logos = hashlink::LruCache<egui::Id, Option<Arc<[u8]>>>;
    let id = egui::Id::new(("project-logo", &image.png_base64));
    let (bytes, evicted) = ctx.data_mut(|data| {
        let logos =
            data.get_temp_mut_or_insert_with(egui::Id::new("logo-cache"), || Logos::new(128));
        if let Some(bytes) = logos.get(&id) {
            return (bytes.clone(), None);
        }
        let bytes = image.png_bytes().ok().map(Arc::<[u8]>::from);
        let evicted = if logos.len() == logos.capacity() {
            logos.remove_lru()
        } else {
            None
        };
        logos.insert(id, bytes.clone());
        (bytes, evicted)
    });
    if let Some((old, _)) = evicted {
        ctx.forget_image(&format!("bytes://project-logo-{}.png", old.value()));
    }
    let bytes = bytes?;
    Some((format!("bytes://project-logo-{}.png", id.value()), bytes))
}

pub(crate) fn image_widget(
    ctx: &egui::Context,
    image: &ProjectLogo,
    side: f32,
) -> Option<egui::Image<'static>> {
    let (uri, bytes) = image_source(ctx, image)?;
    Some(
        egui::Image::from_bytes(uri, bytes)
            .fit_to_exact_size(egui::Vec2::splat(side))
            .alt_text(crate::tr!("Projektlogo")),
    )
}

pub(crate) fn paint_tile(ui: &Ui, rect: Rect, project: Option<&Project>) {
    paint_logo(
        ui,
        rect,
        project.and_then(|p| p.logo.as_ref()),
        project.map_or("", |p| p.name.as_str()),
    );
}

pub(crate) fn show_logo(ui: &mut Ui, logo: Option<&ProjectLogo>, name: &str, side: f32) -> Rect {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover());
    paint_logo(ui, rect, logo, name);
    response.on_hover_text(name).widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Image,
            ui.is_enabled(),
            crate::tr!("Projektlogo"),
        )
    });
    rect
}

pub(crate) fn paint_logo(ui: &Ui, rect: Rect, logo: Option<&ProjectLogo>, name: &str) {
    let corner_radius = ui.visuals().widgets.inactive.corner_radius;
    if let Some(image) = logo.and_then(|logo| image_widget(ui.ctx(), logo, rect.width())) {
        image.corner_radius(corner_radius).paint_at(ui, rect);
    } else {
        ui.painter()
            .rect_filled(rect, corner_radius, design::SEPARATOR_COLOR);
        let initial = name
            .trim()
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect::<String>())
            .unwrap_or_else(|| "?".into());
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            initial,
            egui::FontId::proportional(rect.width() * 0.75),
            egui::Color32::WHITE,
        );
    }
}

pub(crate) fn rail_picker(
    ui: &mut Ui,
    projects: &[Project],
    selected: &mut Option<ProjectId>,
    attention: impl Fn(ProjectId) -> Option<crate::overview::FactoryAttention>,
    motion: bool,
) -> Response {
    let project = projects.iter().find(|p| Some(p.id) == *selected);
    let title = crate::tr!(
        "Projekt wechseln: {}",
        project.map_or(crate::tr!("Projekt auswählen"), |p| p.name.as_str())
    );
    let (rect, trigger) = ui.allocate_exact_size(design::RAIL_BUTTON_SIZE, egui::Sense::click());
    if trigger.hovered() || trigger.has_focus() {
        ui.painter().rect_filled(rect, 5, design::HOVER_FILL);
    }
    paint_tile(ui, rect, project);
    trigger.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &title));
    let trigger = trigger
        .on_hover_text(title)
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    design::rail_popup(&trigger).show(|ui| {
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 32.0).max(0.0))
            .show(ui, |ui| {
                for project in projects {
                    let option = rail_project_row(
                        ui,
                        project,
                        Some(project.id) == *selected,
                        attention(project.id)
                            .map(crate::overview::FactoryAttention::rail_indicator),
                        motion,
                    );
                    #[cfg(test)]
                    ui.data_mut(|d| {
                        d.insert_temp(
                            egui::Id::new(("test-project-picker-option", project.id)),
                            (option.rect, ui.clip_rect()),
                        )
                    });
                    if option.clicked() {
                        *selected = Some(project.id);
                        ui.close();
                    }
                }
            });
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-rail-project-popup"), ui.min_rect()));
    });
    trigger
}

fn rail_project_row(
    ui: &mut Ui,
    project: &Project,
    selected: bool,
    indicator: Option<design::RowIndicator>,
    motion: bool,
) -> Response {
    let text = ui.painter().layout(
        project.name.clone(),
        egui::FontId::proportional(16.0),
        ui.visuals().text_color(),
        (ui.available_width() - 88.0).max(1.0),
    );
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(
            ui.available_width(),
            design::PICKER_ROW_HEIGHT.max(text.size().y + 16.0),
        ),
        egui::Sense::click(),
    );
    if selected || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            5,
            if selected {
                design::SELECTED_FILL
            } else {
                design::HOVER_FILL
            },
        );
    }
    paint_tile(
        ui,
        Rect::from_center_size(
            egui::pos2(rect.left() + 26.0, rect.center().y),
            egui::vec2(24.0, 24.0),
        ),
        Some(project),
    );
    ui.painter().galley(
        egui::pos2(rect.left() + 46.0, rect.center().y - text.size().y / 2.0),
        text,
        ui.visuals().text_color(),
    );
    let hint = match indicator {
        Some(design::RowIndicator::Activity(color, hint)) => {
            design::paint_gear(
                ui,
                egui::pos2(rect.right() - 16.0, rect.center().y),
                18.0,
                color,
                design::gear_angle(ui, motion && ui.is_rect_visible(rect)),
            );
            Some(hint)
        }
        Some(design::RowIndicator::Status(icon, color, hint)) => {
            ui.painter().text(
                egui::pos2(rect.right() - 16.0, rect.center().y),
                egui::Align2::CENTER_CENTER,
                icon,
                egui::FontId::proportional(18.0),
                color,
            );
            Some(hint)
        }
        None => None,
    };
    let title = hint.map_or_else(
        || project.name.clone(),
        |hint| format!("{}\n{hint}", project.name),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, &title)
    });
    response
        .on_hover_text(title)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn project_picker(
    ui: &mut Ui,
    width: f32,
    projects: &[Project],
    selected: &mut Option<ProjectId>,
    attention: impl Fn(ProjectId) -> Option<crate::overview::FactoryAttention>,
    motion: bool,
) -> Response {
    let viewport = ui.ctx().content_rect();
    let anchor = ui.cursor().top();
    let room =
        (anchor - viewport.top()).max(viewport.bottom() - anchor - ui.spacing().interact_size.y);
    let project = projects.iter().find(|p| Some(p.id) == *selected);
    let title = project.map_or_else(|| crate::tr!("Projekt auswählen"), |p| p.name.as_str());
    let size = egui::vec2(width, design::RAIL_BUTTON_SIZE.y);
    let trigger = ui
        .allocate_ui(size, |ui| ui.add(egui::Button::new(()).min_size(size)))
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(title);
    if ui.is_rect_visible(trigger.rect) {
        let rect = trigger.rect;
        paint_tile(
            ui,
            Rect::from_center_size(
                egui::pos2(rect.left() + 24.0, rect.center().y),
                egui::vec2(24.0, 24.0),
            ),
            project,
        );
        let color = ui.style().interact(&trigger).text_color();
        let text = ui.painter().layout_job(design::elided_text_job(
            title.into(),
            egui::FontId::proportional(16.0),
            color,
            (rect.width() - 76.0).max(1.0),
            1,
        ));
        ui.painter().galley(
            egui::pos2(
                rect.left() + 44.0,
                rect.center().y - text.mesh_bounds.center().y,
            ),
            text,
            color,
        );
        design::paint_centered_icon(
            ui,
            egui::pos2(rect.right() - 18.0, rect.center().y),
            egui_phosphor::regular::CARET_DOWN,
            20.0,
            color,
        );
    }
    trigger.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, trigger.enabled(), title)
    });
    egui::Popup::menu(&trigger)
        .width(trigger.rect.width())
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(ui.available_width());
            let row_gap = 2.0;
            let content_height = projects.len() as f32 * design::PICKER_ROW_HEIGHT
                + projects.len().saturating_sub(1) as f32 * row_gap;
            let menu_height = content_height.min((room - 24.0).max(design::PICKER_ROW_HEIGHT));
            // Do not let a previously measured popup size clip a short list.
            ui.set_height(menu_height);
            egui::ScrollArea::vertical()
                .max_height(menu_height)
                .min_scrolled_height(0.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = row_gap;
                    for project in projects {
                        let option = design::picker_row_with_logo(
                            ui,
                            &project.name,
                            Some(project.id) == *selected,
                            project.logo.as_ref(),
                            attention(project.id).map(crate::overview::FactoryAttention::indicator),
                            motion,
                        );
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(("test-project-picker-option", project.id)),
                                (option.rect, ui.clip_rect()),
                            )
                        });
                        if option.clicked() {
                            *selected = Some(project.id);
                            ui.close();
                        }
                    }
                });
        });
    trigger
}

#[cfg(test)]
#[path = "../tests/unit/project_logo/tests.rs"]
mod tests;
