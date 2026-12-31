use super::*;

/// Presentation only: keep native names intact for routing, classification and details.
pub(super) fn tool_display_name(name: &str) -> &str {
    let Some((server, tool)) = name.split_once('_') else {
        return name;
    };
    if tool.is_empty() {
        return name;
    }
    let remote = server
        .strip_prefix("yfr-")
        .and_then(|value| value.rsplit_once('-'))
        .is_some_and(|(id, revision)| {
            factory_core::valid_repo_skill_id(id)
                && !revision.is_empty()
                && revision.bytes().all(|byte| byte.is_ascii_digit())
        });
    let local = server
        .strip_prefix("yf-")
        .and_then(|value| value.rsplit_once('-'))
        .is_some_and(|(id, digest)| {
            factory_core::valid_repo_skill_id(id)
                && digest.len() == 12
                && digest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        });
    if remote || local {
        tool
    } else {
        name
    }
}

pub(crate) fn tool_row(ui: &mut egui::Ui, part: &Value) {
    render_tool_row(ui, part, None, TOOL_BACKGROUND);
}

pub(super) fn tool_heading(name: &str, status: &str, argument: &str) -> String {
    let shell = matches!(name, "shell" | "bash");
    let label = if shell {
        "Shell"
    } else if name.is_empty() {
        crate::tr!("Tool-Aufruf ohne Namen")
    } else {
        name
    };
    let state = match status {
        "pending" => crate::tr!("Noch nicht gestartet"),
        "streaming" if shell => crate::tr!("Befehl wird geschrieben …"),
        "streaming" => crate::tr!("Eingabe wird geschrieben …"),
        "running" if shell && argument.is_empty() => crate::tr!("läuft – kein Befehl übermittelt"),
        "running" => crate::tr!("läuft"),
        "error" | "failed" => crate::tr!("Fehler"),
        "completed" | "success" if name.is_empty() || (shell && argument.is_empty()) => {
            crate::tr!("abgeschlossen")
        }
        "completed" | "success" => "",
        "" => crate::tr!("Kein Status übermittelt"),
        other => other,
    };
    let mut title = format!("$ {label}");
    if !argument.is_empty() {
        if shell {
            title.push_str(" · ");
        } else {
            title.push(' ');
        }
        title.push_str(argument);
    }
    if !state.is_empty() {
        title.push_str(" · ");
        title.push_str(state);
    }
    title
}

pub(super) fn render_tool_row(
    ui: &mut egui::Ui,
    part: &Value,
    source: Option<ToolSelection>,
    fill: Color32,
) {
    render_tool_row_active(ui, part, source, fill, tool_running(part));
}

pub(super) fn render_tool_row_active(
    ui: &mut egui::Ui,
    part: &Value,
    source: Option<ToolSelection>,
    fill: Color32,
    active: bool,
) {
    if subagent_results::is_spawn(part) {
        subagent_results::render_start(ui, part, source);
        return;
    }
    if native_blocks::question(ui, part) {
        return;
    }
    if !matches!(tool_name(part), "question" | "form" | "permission") {
        if let Some(source) = source {
            compact_tool_row(ui, part, source, active);
            return;
        }
    }
    let input = tool_input(part);
    let patches = patch_view::patches(part);
    let name = tool_name(part);
    let shell = matches!(name, "shell" | "bash");
    let keys: &[&str] = if shell {
        &["command"]
    } else if name.is_empty() {
        &[]
    } else {
        &[
            "command",
            "filePath",
            "path",
            "pattern",
            "description",
            "query",
        ]
    };
    let field_summary = keys
        .iter()
        .find_map(|&key| nonblank_string(&input[key]).map(|text| (key, text)));
    let (summary_key, summary) = if let Some((key, text)) = field_summary {
        (Some(key), text)
    } else if shell || name.is_empty() {
        (None, "")
    } else {
        (
            None,
            nonblank_string(input)
                .or_else(|| patches.first().map(|patch| patch.path))
                .unwrap_or(""),
        )
    };
    // Streaming input can be a raw JSON fragment, not a command.
    let extra_input =
        !input.is_object() && !input.is_null() && (!input.is_string() || shell || name.is_empty());
    let fields = || {
        input
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(key, value)| {
                if (!patches.is_empty() && key == "patchText") || Some(key.as_str()) == summary_key
                {
                    return None;
                }
                let text = value
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| serde_json::to_string_pretty(value).unwrap_or_default());
                Some(format!("{key}: {text}"))
            })
    };
    let captured_output = tool_output(part);
    // Shell/file/patch output has its own presentation and must retain its source text.
    let generic_json = !shell && patches.is_empty() && !matches!(name, "read" | "read_file");
    let output_sections = prepared_sections(ui.ctx(), &captured_output, generic_json);
    let error = part["state"]
        .get("error")
        .or_else(|| part.get("error"))
        .filter(|value| !value.is_null());
    let truncated = (part["state"]["metadata"]["truncated"] == true).then(|| {
        crate::tr!("Die erfasste Toolausgabe ist gekürzt; nicht als vollständigen Stand behandeln.")
    });
    let mut budget = ToolPreview::new(source.is_some());
    let heading = tool_heading(name, tool_status(part), summary);
    let block = activity_block(
        ui,
        budget.take(&heading).unwrap_or(""),
        active,
        fill,
        |ui| {
            tool_detail_section(ui, "input", |ui| {
                if input.is_null() && captured_output.is_empty() && error.is_none() {
                    budget.json(ui, &pretty_tool_value(part));
                }
                if generic_json && !input.is_null() {
                    budget.json(ui, &pretty_tool_json_value(input));
                } else {
                    if extra_input {
                        budget.text(ui, &pretty_tool_value(input));
                    }
                    for field in fields() {
                        budget.text(ui, &field);
                        if budget.cut {
                            break;
                        }
                    }
                }
                for (index, patch) in patches.iter().enumerate() {
                    let path = if patches.len() > 1 {
                        budget.take(patch.path).unwrap_or("")
                    } else {
                        patch.path
                    };
                    if let Some(text) = budget.take(patch.text) {
                        let patch = patch_view::Patch { path, text };
                        ui.push_id(("patch", index), |ui| {
                            patch_view::show(ui, &patch, patches.len() > 1)
                        });
                    } else {
                        if patches.len() > 1 && !path.is_empty() {
                            read_text(ui, path, true);
                        }
                        if budget.cut {
                            break;
                        }
                    }
                }
                if let Some(warning) = truncated {
                    ui.colored_label(AMBER, warning);
                }
            });
            if !captured_output.is_empty() && !budget.cut {
                tool_detail_section(ui, "output", |ui| {
                    let height = line_height(ui);
                    ui.add_space(height);
                    let source = matches!(name, "read" | "read_file")
                        .then(|| {
                            input["filePath"]
                                .as_str()
                                .or(input["path"].as_str())
                                .or(input["file_path"].as_str())
                        })
                        .flatten();
                    let mut show_output = |ui: &mut egui::Ui| {
                        for (text, json) in output_sections.iter() {
                            let Some(visible) = budget.take(text) else {
                                break;
                            };
                            if visible.len() == text.len()
                                && native_blocks::source(ui, visible, source)
                            {
                                continue;
                            }
                            if *json {
                                read_code_with_limit(ui, visible, Some("json"), 256 * 1024);
                            } else {
                                read_activity_output(ui, visible, shell);
                            }
                        }
                    };
                    if patches.is_empty() && native_blocks::file_read(name, &captured_output) {
                        native_blocks::file_read_block(ui, show_output);
                    } else {
                        show_output(ui);
                    }
                });
            }
            if let Some(error) = error {
                tool_detail_section(ui, "error", |ui| {
                    if let Some(label) = budget.take(crate::tr!("Toolfehler")) {
                        ui.colored_label(RED, label);
                    }
                    budget.text(ui, &pretty_tool_value(error));
                });
            }
        },
    );
    tool_details_link(ui, budget.cut, source);
    copy_block(ui, &block, || {
        let mut text = heading.clone();
        if input.is_null() && captured_output.is_empty() && error.is_none() {
            text.push('\n');
            text.push_str(&pretty_tool_value(part));
        } else if generic_json {
            if !input.is_null() {
                text.push('\n');
                text.push_str(&pretty_tool_json_value(input));
            }
        } else if extra_input {
            text.push('\n');
            text.push_str(&pretty_tool_value(input));
        }
        for field in fields().filter(|_| !generic_json) {
            text.push('\n');
            text.push_str(&field);
        }
        for patch in &patches {
            text.push('\n');
            if patches.len() > 1 {
                text.push_str(patch.path);
                text.push('\n');
            }
            text.push_str(patch.text);
        }
        if let Some(warning) = truncated {
            text.push('\n');
            text.push_str(warning);
        }
        if !captured_output.is_empty() {
            text.push_str("\n\n");
            for (section, _) in output_sections.iter() {
                text.push_str(section);
            }
        }
        if let Some(error) = error {
            text.push('\n');
            text.push_str(crate::tr!("Toolfehler"));
            text.push('\n');
            text.push_str(&serde_json::to_string_pretty(error).unwrap_or_default());
        }
        text
    });
}

pub(super) fn compact_tool_row(
    ui: &mut egui::Ui,
    part: &Value,
    source: ToolSelection,
    active: bool,
) {
    if reserve_offscreen_compact_row(ui) {
        return;
    }
    let input = tool_input(part);
    let name = tool_name(part);
    let patch_paths = matches!(name, "patch" | "apply_patch")
        .then(|| patch_view::path_summary(part))
        .flatten();
    let keys: &[&str] = if matches!(name, "shell" | "bash") {
        &["command"]
    } else {
        &[
            "command",
            "filePath",
            "file_path",
            "path",
            "pattern",
            "query",
            "description",
        ]
    };
    let argument = patch_paths
        .as_deref()
        .or_else(|| keys.iter().find_map(|key| nonblank_string(&input[*key])))
        .or_else(|| {
            (!matches!(name, "shell" | "bash"))
                .then(|| nonblank_string(input))
                .flatten()
        })
        .unwrap_or("");
    compact_activity_row(ui, name, argument, tool_status(part), source, active, false);
}

pub(super) fn reserve_offscreen_compact_row(ui: &mut egui::Ui) -> bool {
    // Compact rows have an exact height. Reserve it without parsing patch paths
    // or laying out long arguments outside the viewport. The selection scope
    // expands this same clip rect when offscreen selection endpoints are needed.
    let size = egui::vec2(ui.available_width(), line_height(ui) + 8.0);
    if ui.is_rect_visible(egui::Rect::from_min_size(ui.next_widget_position(), size)) {
        return false;
    }
    ui.allocate_exact_size(size, egui::Sense::hover());
    true
}

pub(super) fn compact_activity_row(
    ui: &mut egui::Ui,
    name: &str,
    argument: &str,
    status: &str,
    source: ToolSelection,
    active: bool,
    background: bool,
) {
    if reserve_offscreen_compact_row(ui) {
        return;
    }
    #[cfg(test)]
    ui.data_mut(|data| {
        *data.get_temp_mut_or_default::<usize>(egui::Id::new("test-compact-layout-count")) += 1
    });
    let title = format!(
        "{} {}",
        if name.is_empty() {
            crate::tr!("Tool-Aufruf ohne Namen")
        } else {
            tool_display_name(name)
        },
        argument
    )
    .split_whitespace()
    .collect::<Vec<_>>()
    .join(" ");
    let height = line_height(ui) + 8.0;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::click(),
    );
    let font = FontId::monospace(CLI_FONT_SIZE);
    let indent = 2.0 * activity_glyph_width(ui, &font);
    let mut start = rect.left_top() + egui::vec2(f32::from(LOG_INSET) + indent, 4.0);
    let (icon, color) = match status {
        "error" | "failed" => (egui_phosphor::regular::X, RED),
        "completed" | "success" => (egui_phosphor::regular::CHECK, GREEN),
        _ => (egui_phosphor::regular::CLOCK, AMBER),
    };
    if active {
        paint_activity_spinner(
            ui,
            ui.painter(),
            start - egui::vec2(24.0, 0.0),
            16.0,
            height - 8.0,
        );
    } else {
        ui.painter().text(
            start - egui::vec2(24.0, 0.0),
            egui::Align2::LEFT_TOP,
            icon,
            FontId::proportional(CLI_FONT_SIZE),
            color,
        );
    }
    if background {
        ui.painter().text(
            start,
            egui::Align2::LEFT_TOP,
            egui_phosphor::regular::STACK,
            FontId::proportional(CLI_FONT_SIZE),
            MUTED,
        );
        start.x += 24.0;
    }
    let text_color = if response.hovered() || response.has_focus() {
        Color32::WHITE
    } else {
        MUTED
    };
    let mut job = egui::text::LayoutJob::simple_singleline(title.clone(), font, text_color);
    job.wrap.max_width = (rect.right() - f32::from(LOG_INSET) - start.x).max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    ui.painter().galley(start, galley, text_color);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &title)
    });
    let response = response.on_hover_text(if background {
        format!("{}\n{title}", crate::tr!("Background-Task"))
    } else {
        title
    });
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        ui.data_mut(|data| data.insert_temp(tool_dialog_id(), source));
    }
}

pub(super) fn pretty_tool_value(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| serde_json::to_string_pretty(value).unwrap_or_default())
}

pub(super) fn pretty_tool_json_value(value: &Value) -> String {
    value
        .as_str()
        .map(|text| pretty_json_text(text).unwrap_or_else(|| text.to_owned()))
        .unwrap_or_else(|| serde_json::to_string_pretty(value).unwrap_or_default())
}

pub(super) fn pretty_json_text(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    // Ordinary scalar output (e.g. a count or a quoted message) stays native text.
    (value.is_object() || value.is_array())
        .then(|| serde_json::to_string_pretty(&value).ok())
        .flatten()
}

#[derive(Default)]
struct Sections;

impl egui::cache::ComputerMut<(&str, bool), Arc<Vec<(String, bool)>>> for Sections {
    fn compute(&mut self, (text, json): (&str, bool)) -> Arc<Vec<(String, bool)>> {
        Arc::new(tool_output_sections(text, json))
    }
}

pub(super) fn prepared_sections(
    ctx: &egui::Context,
    text: &str,
    json: bool,
) -> Arc<Vec<(String, bool)>> {
    type Cache = egui::cache::FrameCache<Arc<Vec<(String, bool)>>, Sections>;
    ctx.memory_mut(|m| m.caches.cache::<Cache>().get((text, json)))
}

/// Parse a leading JSON value with serde, leaving any accompanying text intact.
/// Specialized tools keep their own source presentation.
pub(super) fn tool_output_sections(text: &str, generic_json: bool) -> Vec<(String, bool)> {
    if generic_json {
        let mut values = serde_json::Deserializer::from_str(text).into_iter::<Value>();
        if let Some(Ok(value)) = values.next() {
            if value.is_object() || value.is_array() {
                if let Ok(pretty) = serde_json::to_string_pretty(&value) {
                    let mut sections = vec![(pretty, true)];
                    let suffix = &text[values.byte_offset()..];
                    if !suffix.is_empty() {
                        sections.push((suffix.to_owned(), false));
                    }
                    return sections;
                }
            }
        }
    }
    vec![(text.to_owned(), false)]
}
