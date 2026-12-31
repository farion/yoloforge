use egui::{Align, Color32, FontId, Label, Layout, Margin, TextFormat, Ui};
use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

use super::{line_height, BLUE, CLI_FONT_SIZE, EMPHASIS, TEXT};

pub(super) struct Table<'a> {
    alignments: Vec<Alignment>,
    rows: Vec<Vec<Vec<Event<'a>>>>,
}

pub(super) fn parse(text: &str) -> Vec<(Range<usize>, Table<'_>)> {
    if !text.contains('|') {
        return Vec::new();
    }
    let mut tables = Vec::new();
    let mut table = None;
    let mut row = Vec::new();
    let mut cell = None;
    for (event, range) in Parser::new_ext(text, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::Table(alignments)) => {
                table = Some(Table {
                    alignments,
                    rows: Vec::new(),
                });
            }
            Event::Start(Tag::TableCell) => cell = Some(Vec::new()),
            Event::End(TagEnd::TableCell) => row.push(cell.take().unwrap_or_default()),
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                if let Some(table) = &mut table {
                    table.rows.push(std::mem::take(&mut row));
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(table) = table.take() {
                    tables.push((range, table));
                }
            }
            event => {
                if let Some(cell) = &mut cell {
                    cell.push(event);
                }
            }
        }
    }
    tables
}

struct Cell<'a> {
    job: egui::text::LayoutJob,
    links: Vec<(Range<usize>, &'a str)>,
}

impl<'a> Cell<'a> {
    fn new(events: &'a [Event<'_>], color: Color32, code_bg: Color32) -> Self {
        let mut job = egui::text::LayoutJob::default();
        let mut links = Vec::new();
        let mut emphasis = 0;
        let mut link = None;
        let mut chars = 0;
        for event in events {
            let text = match event {
                Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) => text.as_ref(),
                Event::SoftBreak | Event::HardBreak => "\n",
                Event::Start(Tag::Emphasis | Tag::Strong) => {
                    emphasis += 1;
                    continue;
                }
                Event::End(TagEnd::Emphasis | TagEnd::Strong) => {
                    emphasis -= 1;
                    continue;
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    link = Some((chars, dest_url.as_ref()));
                    continue;
                }
                Event::End(TagEnd::Link) => {
                    if let Some((start, url)) = link.take() {
                        if !url.starts_with("yoloforge:") {
                            links.push((start..chars, url));
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            let mut format = TextFormat::simple(FontId::monospace(CLI_FONT_SIZE), color);
            format.italics = emphasis > 0;
            if matches!(event, Event::Code(_)) {
                format.background = code_bg;
            }
            if link.is_some() {
                format.color = BLUE;
                format.underline = egui::Stroke::new(1.0_f32, BLUE);
            }
            job.append(text, 0.0, format);
            chars += text.chars().count();
        }
        Self { job, links }
    }

    fn show(
        mut self,
        ui: &mut Ui,
        width: f32,
        align: Align,
        local: &mut impl FnMut(&str, super::FileAction),
    ) {
        self.job.wrap.max_width = width;
        self.job.halign = align;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(self.job));
        let response = ui.add(Label::new(galley.clone()).selectable(true));
        let mut menu = Vec::new();
        if let Some(pointer) = response.hover_pos().filter(|_| !self.links.is_empty()) {
            let x = align
                .align_size_within_range(0.0, response.rect.x_range())
                .min;
            let origin = egui::pos2(x, response.rect.top());
            let index = galley.cursor_from_pos(pointer - origin).index;
            if let Some((_, url)) = self.links.iter().find(|(range, _)| range.contains(&index)) {
                if response.clicked() {
                    if factory_protocol::file_preview::is_local(url) {
                        local(url, super::FileAction::Preview);
                    } else {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(*url));
                    }
                }
                if response.secondary_clicked() && factory_protocol::file_preview::is_local(url) {
                    menu.push((*url).to_owned());
                }
                response
                    .clone()
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(*url);
            }
        }
        if !self.links.is_empty() {
            super::file_menu::show(&response, menu, local);
        }
    }
}

// Give every column a readable baseline, then divide the remaining space
// according to how much each column needs. Distribute any surplus evenly.
fn column_widths(preferred: &[f32], available: f32, minimum: f32) -> Vec<f32> {
    let baseline = minimum * preferred.len() as f32;
    let remaining = (available - baseline).max(0.0);
    let demand: f32 = preferred
        .iter()
        .map(|width| (width - minimum).max(0.0))
        .sum();
    let fraction = if demand > 0.0 {
        (remaining / demand).min(1.0)
    } else {
        0.0
    };
    let surplus = (remaining - demand).max(0.0) / preferred.len() as f32;
    preferred
        .iter()
        .map(|width| minimum + (width - minimum).max(0.0) * fraction + surplus)
        .collect()
}

impl Table<'_> {
    pub(super) fn into_owned(self) -> Table<'static> {
        Table {
            alignments: self.alignments,
            rows: self
                .rows
                .into_iter()
                .map(|row| {
                    row.into_iter()
                        .map(|cell| cell.into_iter().map(Event::into_static).collect())
                        .collect()
                })
                .collect(),
        }
    }

    pub(super) fn show(&self, ui: &mut Ui, local: &mut impl FnMut(&str, super::FileAction)) {
        let inset = Margin::symmetric(10, 4);
        let code_bg = ui.visuals().code_bg_color;
        let body_bg = ui.visuals().extreme_bg_color;
        let mut preferred = vec![0.0_f32; self.alignments.len()];
        let rows: Vec<Vec<_>> = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                row.iter()
                    .enumerate()
                    .map(|(column, events)| {
                        let cell =
                            Cell::new(events, if index == 0 { EMPHASIS } else { TEXT }, code_bg);
                        let width = ui
                            .fonts_mut(|fonts| fonts.layout_job(cell.job.clone()))
                            .size()
                            .x;
                        preferred[column] = preferred[column].max(width + inset.sum().x);
                        cell
                    })
                    .collect()
            })
            .collect();

        let gap = line_height(ui) * 0.5;
        let minimum = 96.0;
        let available = ui.available_width();
        let widths = column_widths(&preferred, available, minimum);
        let show_rows = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            for (index, row) in rows.into_iter().enumerate() {
                let fill = match index {
                    0 => Color32::from_rgb(48, 57, 72),
                    n if n % 2 == 0 => body_bg,
                    _ => Color32::from_rgb(32, 39, 51),
                };
                egui::Frame::new().fill(fill).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        for ((cell, &width), alignment) in
                            row.into_iter().zip(&widths).zip(&self.alignments)
                        {
                            let align = match alignment {
                                Alignment::None | Alignment::Left => Align::Min,
                                Alignment::Center => Align::Center,
                                Alignment::Right => Align::Max,
                            };
                            let width = width - inset.sum().x;
                            egui::Frame::new().inner_margin(inset).show(ui, |ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(width, 0.0),
                                    Layout::top_down(align),
                                    |ui| {
                                        ui.set_width(width);
                                        cell.show(ui, width, align, local);
                                    },
                                );
                            });
                        }
                    });
                });
            }
        };
        ui.add_space(gap);
        if available < minimum * widths.len() as f32 {
            egui::ScrollArea::horizontal()
                .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
                .auto_shrink(false)
                .show(ui, show_rows);
        } else {
            show_rows(ui);
        }
        ui.add_space(gap);
    }
}
