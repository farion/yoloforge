//! Read-only unified/custom patch projection. Never reads source files locally.
use crate::{
    app::{AMBER, MUTED, RED},
    conversation::{line_height, CLI_FONT_SIZE, TEXT},
};
use egui::{self, Color32, FontId, RichText, TextFormat};
use serde_json::Value;

const ADD_BG: Color32 = Color32::from_rgb(31, 55, 66);
const REMOVE_BG: Color32 = Color32::from_rgb(63, 34, 44);
const ADD: Color32 = Color32::from_rgb(168, 207, 123);
const HUNK: Color32 = Color32::from_rgb(153, 155, 208);

#[derive(Debug)]
pub struct Patch<'a> {
    pub path: &'a str,
    pub text: &'a str,
}

/// File labels only; compact call rows must not project the patch body.
pub fn path_summary(part: &Value) -> Option<String> {
    let mut paths = Vec::new();
    let mut add = |path: &str| {
        if !path.trim().is_empty() && !paths.iter().any(|existing| existing == path) {
            paths.push(path.to_owned());
        }
    };
    if let Some(files) = part["state"]["metadata"]["files"].as_array() {
        for file in files {
            if let Some(path) = file["file"]
                .as_str()
                .or(file["path"].as_str())
                .or(file["filePath"].as_str())
            {
                add(path);
            }
        }
    }
    let input = crate::conversation::tool_input(part);
    if let Some(text) = input["patchText"].as_str().or(input.as_str()) {
        for line in text.lines() {
            if let Some(path) = [
                "*** Update File: ",
                "*** Add File: ",
                "*** Delete File: ",
                "*** Move to: ",
            ]
            .iter()
            .find_map(|prefix| line.strip_prefix(prefix))
            {
                add(path);
            }
        }
    }
    (!paths.is_empty()).then(|| paths.join(", "))
}

pub fn patches(part: &Value) -> Vec<Patch<'_>> {
    let mut patches = Vec::new();
    if let Some(files) = part["state"]["metadata"]["files"].as_array() {
        for file in files {
            if let Some(text) = file["patch"].as_str().filter(|s| !s.is_empty()) {
                patches.push(Patch {
                    path: file["file"]
                        .as_str()
                        .or(file["path"].as_str())
                        .unwrap_or(""),
                    text,
                });
            }
        }
    }
    if !patches.is_empty() {
        return patches;
    }
    let input = crate::conversation::tool_input(part);
    if let Some(text) = input["patchText"].as_str() {
        let mut start = 0;
        let mut path = None;
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            let header = ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
                .iter()
                .find_map(|prefix| line.trim_end_matches(['\r', '\n']).strip_prefix(prefix));
            if let Some(next_path) = header {
                if let Some(path) = path {
                    patches.push(Patch {
                        path,
                        text: &text[start..offset],
                    });
                }
                path = Some(next_path);
                start = offset + line.len();
            } else if line.trim_end_matches(['\r', '\n']) == "*** End Patch" {
                if let Some(path) = path.take() {
                    patches.push(Patch {
                        path,
                        text: &text[start..offset],
                    });
                }
            }
            offset += line.len();
        }
        if let Some(path) = path {
            patches.push(Patch {
                path,
                text: &text[start..],
            });
        }
    }
    if patches.is_empty() {
        if let Some(text) = part["state"]["metadata"]["diff"].as_str() {
            patches.push(Patch {
                path: input["path"]
                    .as_str()
                    .or(input["filePath"].as_str())
                    .unwrap_or(""),
                text,
            });
        }
    }
    patches
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Context,
    Add,
    Remove,
    Hunk,
    Header,
}
#[derive(Debug)]
pub struct Line<'a> {
    pub old: Option<u64>,
    pub new: Option<u64>,
    pub text: &'a str,
    pub kind: Kind,
}
fn starts_with_any(text: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| text.starts_with(prefix))
}

pub fn lines(text: &str) -> Vec<Line<'_>> {
    let mut old = None;
    let mut new = None;
    let mut in_hunk = false;
    text.lines()
        .map(|line| {
            if line.starts_with("@@") {
                in_hunk = true;
                let tokens = line.split_whitespace().collect::<Vec<_>>();
                old = tokens
                    .get(1)
                    .and_then(|s| s.strip_prefix('-'))
                    .and_then(|s| s.split(',').next())
                    .and_then(|s| s.parse().ok());
                new = tokens
                    .get(2)
                    .and_then(|s| s.strip_prefix('+'))
                    .and_then(|s| s.split(',').next())
                    .and_then(|s| s.parse().ok());
                return Line {
                    old: None,
                    new: None,
                    text: line,
                    kind: Kind::Hunk,
                };
            }
            if (!in_hunk && starts_with_any(line, &["--- ", "+++ "]))
                || starts_with_any(line, &["diff ", "Index: ", "===", "*** ", "\\ No newline"])
            {
                if starts_with_any(line, &["diff ", "Index: "]) {
                    in_hunk = false;
                }
                return Line {
                    old: None,
                    new: None,
                    text: line,
                    kind: Kind::Header,
                };
            }
            let (kind, text) = match line.as_bytes().first() {
                Some(b'+') => (Kind::Add, &line[1..]),
                Some(b'-') => (Kind::Remove, &line[1..]),
                Some(b' ') => (Kind::Context, &line[1..]),
                _ => (Kind::Header, line),
            };
            let row = Line {
                old: if kind != Kind::Add { old } else { None },
                new: if kind != Kind::Remove { new } else { None },
                text,
                kind,
            };
            if matches!(kind, Kind::Context | Kind::Remove) {
                old = old.and_then(|n: u64| n.checked_add(1));
            }
            if matches!(kind, Kind::Context | Kind::Add) {
                new = new.and_then(|n: u64| n.checked_add(1));
            }
            row
        })
        .collect()
}

fn language(path: &str) -> &str {
    let extension = std::path::Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    match extension {
        "md" | "txt" | "log" | "csv" | "" => "text",
        _ => extension,
    }
}

fn row_job(
    ui: &egui::Ui,
    row: &Line<'_>,
    path: &str,
    width: usize,
    height: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let format = |color| TextFormat {
        font_id: FontId::monospace(CLI_FONT_SIZE),
        color,
        line_height: Some(height),
        ..Default::default()
    };
    if matches!(row.kind, Kind::Header | Kind::Hunk) {
        job.append(
            row.text,
            0.0,
            format(if row.kind == Kind::Hunk { HUNK } else { MUTED }),
        );
        return job;
    }
    let number = row
        .new
        .or(row.old)
        .map(|n| n.to_string())
        .unwrap_or_default();
    job.append(&format!("{number:>width$} "), 0.0, format(MUTED));
    let (marker, color) = match row.kind {
        Kind::Add => ("+", ADD),
        Kind::Remove => ("-", RED),
        _ => (" ", MUTED),
    };
    job.append(&format!("{marker}  "), 0.0, format(color));
    if language(path) == "text" {
        job.append(row.text, 0.0, format(TEXT));
    } else {
        let highlighted = egui_extras::syntax_highlighting::highlight(
            ui.ctx(),
            ui.style(),
            &egui_extras::syntax_highlighting::CodeTheme::dark(CLI_FONT_SIZE),
            row.text,
            language(path),
        );
        for section in highlighted.sections {
            let mut style = section.format;
            style.font_id = FontId::monospace(CLI_FONT_SIZE);
            style.line_height = Some(height);
            style.background = Color32::TRANSPARENT;
            job.append(&highlighted.text[section.byte_range], 0.0, style);
        }
    }
    job
}

pub fn show(ui: &mut egui::Ui, patch: &Patch<'_>, show_path: bool) {
    if show_path {
        ui.label(RichText::new(patch.path).monospace().color(MUTED));
    }
    let rows = lines(patch.text);
    let id = ui.make_persistent_id(("patch-page", patch.path));
    let pages = rows.len().div_ceil(160).max(1);
    let mut page = ui
        .data_mut(|d| d.get_temp::<usize>(id))
        .unwrap_or(0)
        .min(pages - 1);
    if pages > 1 {
        ui.horizontal_wrapped(|ui| {
            if crate::design::button(
                ui,
                egui::Button::new(crate::tr!("Vorherige Patchzeilen")),
                (page == 0).then_some(crate::tr!("Der erste Abschnitt ist bereits sichtbar.")),
            )
            .clicked()
            {
                page -= 1;
            }
            ui.label(crate::tr!(
                "Zeilenabschnitt {} / {pages} · {} Patchzeilen",
                page + 1,
                rows.len(),
                pages = pages
            ));
            if crate::design::button(
                ui,
                egui::Button::new(crate::tr!("Weitere Patchzeilen")),
                (page + 1 >= pages)
                    .then_some(crate::tr!("Der letzte Abschnitt ist bereits sichtbar.")),
            )
            .clicked()
            {
                page += 1;
            }
        });
        ui.data_mut(|d| d.insert_temp(id, page));
    }
    let digits = rows
        .iter()
        .filter_map(|r| r.new.or(r.old))
        .max()
        .unwrap_or(0)
        .to_string()
        .len()
        .max(3);
    let height = line_height(ui);
    ui.scope(|ui| {
        ui.visuals_mut().override_text_color = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in rows.iter().skip(page * 160).take(160) {
            if row.kind == Kind::Header
                && (starts_with_any(
                    row.text,
                    &["--- ", "+++ ", "diff ", "Index: ", "===", "*** "],
                ) || row.text.is_empty())
            {
                continue;
            }
            let background = match row.kind {
                Kind::Add => ADD_BG,
                Kind::Remove => REMOVE_BG,
                _ => Color32::TRANSPARENT,
            };
            egui::Frame::new().fill(background).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if row.text.len() > 16 * 1024 {
                    ui.colored_label(
                        AMBER,
                        crate::tr!("Sehr lange Patchzeile · vollständiger Text in Abschnitten"),
                    );
                    crate::dialogs::read_text(ui, row.text, true);
                } else {
                    let mut job = row_job(ui, row, patch.path, digits, height);
                    job.wrap.max_width = ui.available_width();
                    ui.add(egui::Label::new(job).wrap().selectable(true));
                }
            });
        }
    });
}

#[cfg(test)]
#[path = "../tests/unit/patch_view/tests.rs"]
mod tests;
