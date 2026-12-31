use crate::backend::workspace_file::media_extension;
use egui::{Popup, Response};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum FileAction {
    Preview,
    External,
    Save,
}

// CommonMark's link hooks report primary clicks only. On a secondary click use
// the clicked widget's actual rendered label, never the URL of a nearby link.
pub(super) fn prose(block: &Response, text: &str, local: &mut impl FnMut(&str, FileAction)) {
    let ctx = &block.ctx;
    let mut targets = Vec::new();
    if ctx.input(|i| i.pointer.secondary_clicked())
        && ctx.rect_contains_pointer(block.layer_id, block.rect)
    {
        let clicked = ctx
            .interaction_snapshot(|s| s.clicked)
            .and_then(|id| ctx.read_response(id));
        if let Some(link) =
            clicked.filter(|r| r.layer_id == block.layer_id && r.secondary_clicked())
        {
            let pointer = link.interact_pointer_pos().unwrap_or(link.rect.center());
            let label = ctx.graphics(|g| {
                g.get(link.layer_id)?.all_entries().find_map(|s| {
                    let egui::Shape::Text(t) = &s.shape else {
                        return None;
                    };
                    (s.clip_rect.contains(pointer)
                        && t.galley.rows.iter().any(|row| {
                            row.rect_without_leading_space()
                                .contains(pointer - t.pos.to_vec2())
                        }))
                    .then(|| t.galley.text().to_owned())
                })
            });
            if let Some(label) = label {
                use pulldown_cmark::{Event, Parser, Tag, TagEnd};
                let mut current = None;
                let mut caption = String::new();
                for event in Parser::new(text) {
                    match event {
                        Event::Start(Tag::Link { dest_url, .. }) => {
                            current = Some(dest_url);
                            caption.clear();
                        }
                        Event::Text(s) | Event::Code(s) if current.is_some() => {
                            caption.push_str(&s)
                        }
                        Event::End(TagEnd::Link) => {
                            if let Some(url) = current.take().filter(|url| {
                                caption == label && factory_protocol::file_preview::is_local(url)
                            }) {
                                targets.push(url.into_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    show(block, targets, local);
}

pub(super) fn show(
    response: &Response,
    targets: Vec<String>,
    local: &mut impl FnMut(&str, FileAction),
) {
    let id = response.id.with("workspace-file-menu");
    let ctx = &response.ctx;
    let open = !targets.is_empty();
    if !open && !Popup::is_id_open(ctx, id) {
        return;
    }
    if open {
        ctx.data_mut(|d| d.insert_temp(id, targets));
    }
    Popup::menu(response)
        .id(id)
        .at_pointer_fixed()
        .open_memory(open.then_some(egui::SetOpenCommand::Bool(true)))
        .show(|ui| {
            let targets = ctx
                .data(|d| d.get_temp::<Vec<String>>(id))
                .unwrap_or_default();
            for target in &targets {
                if targets.len() > 1 {
                    ui.label(target);
                }
                if media_extension(target).is_some()
                    && ui
                        .button(crate::tr!("Im Standardprogramm öffnen"))
                        .clicked()
                {
                    ui.close();
                    local(target, FileAction::External);
                }
                if ui.button(crate::tr!("Speichern unter …")).clicked() {
                    ui.close();
                    local(target, FileAction::Save);
                }
            }
        });
}
