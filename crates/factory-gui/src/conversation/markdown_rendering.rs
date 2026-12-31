use super::*;

pub(super) fn has_markdown_formatting(text: &str, reject_html: bool) -> bool {
    use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};

    let mut formatted = false;
    for event in Parser::new_ext(text, Options::ENABLE_TABLES) {
        match event {
            // Prompt text can contain literal XML or HTML-like delimiters.
            // The Markdown viewer doesn't display all HTML events.
            Event::Html(_) | Event::InlineHtml(_) if reject_html => return false,
            Event::Start(
                Tag::Heading { .. }
                | Tag::List(_)
                | Tag::BlockQuote(_)
                | Tag::CodeBlock(CodeBlockKind::Fenced(_))
                | Tag::Table(_)
                | Tag::Strong
                | Tag::Emphasis
                | Tag::Link { .. },
            )
            | Event::Code(_)
            | Event::Rule => formatted = true,
            _ => {}
        }
    }
    formatted
}

pub(super) fn prompt_text(ui: &mut egui::Ui, cache: &mut CommonMarkCache, text: &str) {
    prompt_text_with_links(ui, cache, text, &mut |_, _| {});
}

pub(super) fn prompt_text_with_links(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    text: &str,
    local: &mut impl FnMut(&str, FileAction),
) {
    if markdown_prepare::is_prompt(ui.ctx(), text) {
        // The enclosing prompt already copies its exact source, not a rendered fragment.
        render_markdown_links(ui, cache, text, false, local);
    } else {
        read_text(ui, text, true);
    }
}

pub(crate) fn markdown(ui: &mut egui::Ui, app: &mut App, text: &str) {
    render_markdown(ui, &mut app.markdown_cache, text, true);
}

pub(super) fn render_markdown(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    text: &str,
    copy: bool,
) {
    render_markdown_links(ui, cache, text, copy, &mut |_, _| {});
}

pub(super) fn render_markdown_links(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    text: &str,
    copy: bool,
    local: &mut impl FnMut(&str, FileAction),
) {
    render_with_limit(ui, cache, text, copy, MAX_MARKDOWN_BYTES, local);
}

pub(super) fn render_with_limit(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    text: &str,
    copy: bool,
    limit: usize,
    local: &mut impl FnMut(&str, FileAction),
) {
    let literals = markdown_prepare::literals(ui.ctx(), text);
    if !literals.is_empty() {
        let mut start = 0;
        for range in literals.iter().cloned() {
            render_with_limit(ui, cache, &text[start..range.start], copy, limit, local);
            let source = &text[range.clone()];
            let block = ui.scope(|ui| read_text(ui, source, true));
            if copy {
                copy_block(ui, &block.response, || source.to_owned());
            }
            start = range.end;
        }
        render_with_limit(ui, cache, &text[start..], copy, limit, local);
        return;
    }
    if text.len() > limit {
        // Expensive Markdown can fall back to plain text, never to hidden sections.
        let block = ui.scope(|ui| read_text(ui, text, true));
        if copy {
            copy_block(ui, &block.response, || text.to_owned());
        }
    } else {
        // Never load images or local files during Markdown rendering. File link
        // clicks are handled separately by the workspace preview flow.
        let prepared = markdown_prepare::get(ui.ctx(), text);
        let safe = &prepared.safe;
        let viewer = |ui: &mut egui::Ui,
                      cache: &mut CommonMarkCache,
                      prose: &markdown_prepare::Prose,
                      mut local: &mut dyn FnMut(&str, FileAction)| {
            let text = &safe[prose.range.clone()];
            if !text.trim().is_empty() {
                // Preserve padded logs as wrapped plain text, but let CommonMark
                // wrap actual Markdown. Source tokens such as link destinations
                // may be much wider than the text actually displayed.
                let block = ui.scope(|ui| {
                    ui.set_min_width(ui.available_width());
                    if prose.needs_plain_wrap(ui) && !prose.formatted {
                        let text = text.trim_end();
                        // A fenced block inside a quote leaves its opening quote
                        // marker in the preceding source slice.
                        let text = text.strip_suffix("\n>").unwrap_or(text).trim_end();
                        read_text(ui, text, true);
                    } else {
                        for link in &prose.links {
                            cache.add_link_hook(link.as_str());
                        }
                        egui_commonmark::CommonMarkViewer::new()
                            .explicit_image_uri_scheme(true)
                            .show(ui, cache, text);
                        for link in &prose.links {
                            if cache.remove_link_hook(link) == Some(true)
                                && !link.starts_with("yoloforge:")
                            {
                                local(link, FileAction::Preview);
                            }
                        }
                    }
                });
                if !prose.links.is_empty() {
                    file_menu::prose(&block.response, text, &mut local);
                }
                if copy {
                    copy_block(ui, &block.response, || text.trim_end().to_owned());
                }
            }
        };
        for (index, block) in prepared.blocks.iter().enumerate() {
            let prose = &prepared.prose[index];
            viewer(ui, cache, prose, local);
            ui.push_id(("transcript-block", index), |ui| {
                if let markdown_prepare::Content::Code(language, code) = &block.content {
                    // CommonMark uses a TextEdit here, which has its own text
                    // viewport. Code in the transcript should wrap like tool
                    // output and never scroll independently of the transcript.
                    let gap = line_height(ui) * 0.5;
                    if !safe[prose.range.clone()].trim().is_empty() {
                        ui.add_space(gap);
                    }
                    let code = code.strip_suffix('\n').unwrap_or(code);
                    let response = code_block_frame(
                        ui,
                        code,
                        language.as_deref().or_else(|| inferred_code_language(code)),
                    );
                    if copy {
                        copy_block(ui, &response, || code.to_owned());
                    }
                    if !safe[block.range.end..].trim().is_empty() {
                        ui.add_space(gap);
                    }
                } else if let markdown_prepare::Content::Table(table) = &block.content {
                    let text = &safe[block.range.clone()];
                    let block = ui.scope(|ui| table.show(ui, local));
                    if copy {
                        copy_block(ui, &block.response, || text.to_owned());
                    }
                }
            });
        }
        viewer(ui, cache, prepared.prose.last().unwrap(), local);
    }
}

pub(super) fn code_block(ui: &mut egui::Ui, code: &str, language: Option<&str>) {
    let response = code_block_frame(ui, code, language);
    copy_block(ui, &response, || code.to_owned());
}

pub(super) fn code_block_frame(
    ui: &mut egui::Ui,
    code: &str,
    language: Option<&str>,
) -> egui::Response {
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            read_code(ui, code, language);
        })
        .response
}

pub(super) fn is_json_document(text: &str) -> bool {
    text.trim_start().starts_with(['{', '[']) && serde_json::from_str::<Value>(text).is_ok()
}

pub(super) fn inferred_code_language(code: &str) -> Option<&'static str> {
    // Be conservative with unlabelled blocks: logs and command output are
    // also rendered as code. These markers identify Rust snippets.
    (code.contains("embedded_prompt!(")
        || code.contains("format!(")
        || code.lines().any(|line| {
            // `rg -n` can interleave numbered matches with raw source from `sed`.
            let line = line
                .split_once(':')
                .filter(|(number, _)| {
                    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
                })
                .map_or(line, |(_, source)| source)
                .trim_start();
            line.starts_with("use ") && line.ends_with(';') && line.contains("::")
                || (line.starts_with("fn ") || line.starts_with("pub fn ")) && line.contains('(')
        }))
    .then_some("rs")
}

pub(super) fn read_code(ui: &mut egui::Ui, code: &str, language: Option<&str>) {
    read_code_with_limit(ui, code, language, MAX_HIGHLIGHT_BYTES);
}

pub(super) fn read_code_with_limit(
    ui: &mut egui::Ui,
    code: &str,
    language: Option<&str>,
    limit: usize,
) {
    if let Some(language) = language.filter(|_| code.len() <= limit) {
        use egui_extras::syntax_highlighting::{highlight, CodeTheme};

        let mut job = highlight(
            ui.ctx(),
            ui.style(),
            &CodeTheme::dark(CLI_FONT_SIZE),
            code,
            language,
        );
        job.wrap.max_width = ui.available_width();
        job.wrap.break_anywhere = true;
        ui.add(egui::Label::new(job).wrap().selectable(true));
    } else {
        read_text(ui, code, true);
    }
}

pub(super) fn read_activity_output(ui: &mut egui::Ui, output: &str, shell: bool) {
    let language = if shell && output.len() <= MAX_HIGHLIGHT_BYTES {
        inferred_code_language(output)
    } else {
        None
    };
    read_code(ui, output, language);
}

pub(super) fn markdown_code_blocks(text: &str) -> Vec<(Range<usize>, (Option<String>, String))> {
    use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

    let mut blocks = Vec::new();
    let mut code = None;
    for (event, range) in Parser::new_ext(text, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().map(|name| {
                        match name.to_ascii_lowercase().as_str() {
                            "rust" => "rs".to_owned(),
                            other => other.to_owned(),
                        }
                    }),
                    CodeBlockKind::Indented => None,
                };
                code = Some((language, String::new()));
            }
            Event::Text(text) => {
                if let Some((_, code)) = &mut code {
                    code.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(code) = code.take() {
                    blocks.push((range, code));
                }
            }
            _ => {}
        }
    }
    blocks
}

pub(super) fn markdown_without_images(text: &str) -> std::borrow::Cow<'_, str> {
    let mut positions =
        pulldown_cmark::Parser::new_ext(text, pulldown_cmark::Options::ENABLE_TABLES)
            .into_offset_iter()
            .filter_map(|(event, range)| {
                matches!(
                    event,
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::Image { .. })
                )
                .then_some(range.start)
            })
            .collect::<Vec<_>>();
    if positions.is_empty() {
        return std::borrow::Cow::Borrowed(text);
    }
    positions.sort_unstable();
    positions.dedup();
    let mut safe = String::with_capacity(text.len() + positions.len());
    let mut start = 0;
    for position in positions {
        safe.push_str(&text[start..position]);
        safe.push('\\');
        start = position;
    }
    safe.push_str(&text[start..]);
    std::borrow::Cow::Owned(safe)
}
