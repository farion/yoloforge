use crate::app::App;
use factory_protocol::InterruptSession;

use factory_core::{CommandId, RequestId};

fn key() -> egui::Id {
    egui::Id::new("opencode-double-escape")
}

fn editor_key(root: CommandId) -> egui::Id {
    egui::Id::new(("session-interrupt-editor", root))
}

pub(crate) fn register_editor(
    ctx: &egui::Context,
    root: CommandId,
    id: egui::Id,
    layer: egui::LayerId,
    rect: egui::Rect,
) {
    ctx.data_mut(|d| d.insert_temp(editor_key(root), (id, layer, rect)));
}

#[derive(Clone, Debug)]
enum Target {
    Command { root: CommandId, command: CommandId },
    Preparing(CommandId),
}

fn target(app: &App) -> Option<Target> {
    let tab = app
        .active_tab
        .checked_sub(1)
        .and_then(|i| app.tabs.get(i))?;
    let snapshot = app.snapshot.as_deref();
    let direct = snapshot.and_then(|s| {
        s.directs
            .iter()
            .find(|d| Some(d.id) == tab.direct_id || d.root_command_id == Some(tab.root))
    });
    if let Some(command) = snapshot
        .and_then(|s| {
            if let Some(direct) = direct {
                direct
                    .current_command_id
                    .and_then(|id| s.commands.iter().find(|c| c.id == id))
            } else {
                s.commands.iter().rev().find(|c| {
                    c.session_root() == tab.root && factory_protocol::session_interruptible(c)
                })
            }
        })
        .filter(|c| factory_protocol::session_interruptible(c))
    {
        return Some(Target::Command {
            root: command.session_root(),
            command: command.id,
        });
    }
    if let Some(direct) = direct.filter(|d| d.state == factory_protocol::directs::DirectState::Open)
    {
        if let Some(id) = direct
            .current_command_id
            .filter(|id| snapshot.is_none_or(|s| !s.commands.iter().any(|c| c.id == *id)))
        {
            return Some(Target::Command {
                root: direct.root_command_id.unwrap_or(direct.id),
                command: id,
            });
        }
    }
    let draft_root = direct.map_or(tab.root, |d| d.id);
    if app
        .session_prompts
        .get(&draft_root)
        .is_some_and(|p| p.preparing_prompt())
    {
        return Some(Target::Preparing(draft_root));
    }
    // The local durable request exists before the Factory receipt/command read.
    // Choose the oldest submission, never the later prompts waiting behind it.
    let direct_id = direct.map(|d| d.id).or(tab.direct_id)?;
    app.settings
        .pending
        .iter()
        .filter(|p| {
            p.server == app.server
                && (p.path == format!("/v1/directs/{direct_id}/prompt")
                    || p.path == format!("/v1/directs/{direct_id}/idle/prompt"))
        })
        .min_by_key(|p| p.id)
        .and_then(|p| serde_json::from_value::<RequestId>(p.body["request_id"].clone()).ok())
        .map(|request| Target::Command {
            root: direct_id,
            command: factory_protocol::directs::prompt_command_id(request),
        })
}

pub(crate) fn hint(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<(CommandId, f64)>(key()))
        .is_some_and(|(_, time)| ctx.input(|i| (0.0..2.0).contains(&(i.time - time))))
}

fn withdraw_local_submission(app: &mut App, command: CommandId) {
    let Some(write) = app
        .settings
        .pending
        .iter()
        .find(|p| {
            p.server == app.server
                && p.path.starts_with("/v1/directs/")
                && p.path.ends_with("/prompt")
                && p.body["request_id"] == serde_json::json!(command)
        })
        .cloned()
    else {
        return;
    };
    app.settings.pending.retain(|p| p.id != write.id);
    app.in_flight.remove(&write.id);
    app.responses.remove(&write.id);
    app.queued_session_prompts
        .retain(|(_, id), _| *id != write.id);
    let next = RequestId::new();
    for prompt in app
        .session_prompts
        .values_mut()
        .filter(|p| p.request == Some(write.id))
    {
        prompt.request = None;
        prompt.id = next;
        prompt.dirty = true;
    }
    for saved in app.settings.session_prompts.iter_mut().filter(|p| {
        p.draft.server == app.server && serde_json::json!(p.id) == write.body["request_id"]
    }) {
        saved.id = next;
    }
}

/// Handle the focused chat composer before TextEdit consumes Escape. Dialogs,
/// previews and menus own their keyboard input instead of the underlying chat.
pub(crate) fn input(ctx: &egui::Context, app: &mut App) {
    let Some(scope) = app
        .active_tab
        .checked_sub(1)
        .and_then(|i| app.tabs.get(i))
        .map(|tab| tab.direct_id.unwrap_or(tab.root))
    else {
        ctx.data_mut(|d| d.remove::<(CommandId, f64)>(key()));
        return;
    };
    let editor =
        ctx.data(|d| d.get_temp::<(egui::Id, egui::LayerId, egui::Rect)>(editor_key(scope)));
    if let Some((id, _, rect)) = editor {
        if ctx.input(|i| {
            i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))
        }) {
            ctx.memory_mut(|m| m.surrender_focus(id));
            ctx.data_mut(|d| d.remove::<(CommandId, f64)>(key()));
            return;
        }
    }
    if app.dialog.is_some()
        || app.image_preview.is_some()
        || egui::Popup::is_any_open(ctx)
        || !editor.is_some_and(|(id, layer, _)| {
            ctx.memory(|m| {
                (m.has_focus(id) || m.focused().is_none() && m.had_focus_last_frame(id))
                    && m.allows_interaction(layer)
            })
        })
    {
        ctx.data_mut(|d| d.remove::<(CommandId, f64)>(key()));
        return;
    }
    let (escapes, now) = ctx.input(|i| {
        (
            i.events
                .iter()
                .filter(|e| {
                    matches!(e, egui::Event::Key {
            key: egui::Key::Escape, pressed: true, repeat: false, modifiers, ..
        } if *modifiers == egui::Modifiers::NONE)
                })
                .count(),
            i.time,
        )
    });
    let previous = ctx.data(|d| d.get_temp::<(CommandId, f64)>(key()));
    if previous.is_some_and(|(id, time)| id != scope || now - time >= 2.0) {
        ctx.data_mut(|d| d.remove::<(CommandId, f64)>(key()));
    }
    if escapes == 0 {
        let remaining = ctx
            .data(|d| d.get_temp::<(CommandId, f64)>(key()))
            .map(|(_, time)| 2.0 - (now - time));
        if let Some(remaining) = remaining {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining.max(0.0)));
        }
        return;
    }
    if target(app).is_none() {
        return;
    }
    ctx.input_mut(|i| {
        i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
    });
    // egui releases focus for Escape at begin_pass, before application input.
    // A handled composer gesture must retain focus for the second physical press.
    if let Some((id, _, _)) = editor {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    let previous = ctx.data_mut(|d| {
        let previous = d.get_temp::<(CommandId, f64)>(key());
        d.remove::<(CommandId, f64)>(key());
        previous
    });
    // SDL can deliver both physical presses in one frame. Do not collapse them
    // into a single boolean: the gesture must not depend on rendering speed.
    if escapes >= 2
        || previous.is_some_and(|(id, time)| id == scope && (0.0..2.0).contains(&(now - time)))
    {
        match target(app) {
            Some(Target::Preparing(root)) => {
                if let Some(prompt) = app.session_prompts.get_mut(&root) {
                    prompt.cancel_preparing_prompt();
                }
            }
            Some(Target::Command { root, command }) => {
                let path = format!("/v1/commands/{root}/interrupt");
                if !app.settings.pending.iter().any(|p| {
                    p.server == app.server
                        && p.path == path
                        && p.body["command_id"] == serde_json::json!(command)
                }) {
                    withdraw_local_submission(app, command);
                    app.write(
                        crate::tr!("Prompt abbrechen"),
                        "POST",
                        path,
                        serde_json::json!(InterruptSession {
                            request_id: RequestId::new(),
                            command_id: command
                        }),
                    );
                }
            }
            None => {}
        }
    } else {
        ctx.data_mut(|d| d.insert_temp(key(), (scope, now)));
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
    }
}

#[cfg(test)]
#[path = "../tests/unit/session_interrupt/tests.rs"]
mod tests;
