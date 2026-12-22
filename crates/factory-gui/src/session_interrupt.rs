use crate::app::App;
use factory_protocol::InterruptSession;

use factory_core::{CommandId, RequestId};

fn key() -> egui::Id { egui::Id::new("opencode-double-escape") }

fn editor_key(root: CommandId) -> egui::Id { egui::Id::new(("session-interrupt-editor", root)) }

pub(crate) fn register_editor(ctx: &egui::Context, root: CommandId, id: egui::Id, layer: egui::LayerId, rect: egui::Rect) {
    ctx.data_mut(|d| d.insert_temp(editor_key(root), (id, layer, rect)));
}

#[derive(Clone, Debug)]
enum Target {
    Command { root: CommandId, command: CommandId },
    Preparing(CommandId),
}

fn target(app: &App) -> Option<Target> {
    let tab = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i))?;
    let snapshot = app.snapshot.as_deref();
    let direct = snapshot.and_then(|s| s.directs.iter().find(|d|
        Some(d.id) == tab.direct_id || d.root_command_id == Some(tab.root)));
    if let Some(command) = snapshot.and_then(|s| {
        if let Some(direct) = direct {
            direct.current_command_id.and_then(|id| s.commands.iter().find(|c| c.id == id))
        } else {
            s.commands.iter().rev().find(|c| c.session_root() == tab.root
                && factory_protocol::session_interruptible(c))
        }
    }).filter(|c| factory_protocol::session_interruptible(c)) {
        return Some(Target::Command { root: command.session_root(), command: command.id });
    }
    if let Some(direct) = direct.filter(|d| d.state == factory_protocol::directs::DirectState::Open) {
        if let Some(id) = direct.current_command_id.filter(|id|
            snapshot.is_none_or(|s| !s.commands.iter().any(|c| c.id == *id))) {
            return Some(Target::Command { root: direct.root_command_id.unwrap_or(direct.id), command: id });
        }
    }
    let draft_root = direct.map_or(tab.root, |d| d.id);
    if app.session_prompts.get(&draft_root).is_some_and(|p| p.preparing_prompt()) {
        return Some(Target::Preparing(draft_root));
    }
    // The local durable request exists before the Factory receipt/command read.
    // Choose the oldest submission, never the later prompts waiting behind it.
    let direct_id = direct.map(|d| d.id).or(tab.direct_id)?;
    app.settings.pending.iter().filter(|p| p.server == app.server
        && (p.path == format!("/v1/directs/{direct_id}/prompt")
            || p.path == format!("/v1/directs/{direct_id}/idle/prompt")))
        .min_by_key(|p| p.id)
        .and_then(|p| serde_json::from_value::<RequestId>(p.body["request_id"].clone()).ok())
        .map(|request| Target::Command { root: direct_id,
            command: factory_protocol::directs::prompt_command_id(request) })
}

pub(crate) fn hint(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<(CommandId, f64)>(key()))
        .is_some_and(|(_, time)| ctx.input(|i| (0.0..2.0).contains(&(i.time - time))))
}

fn withdraw_local_submission(app: &mut App, command: CommandId) {
    let Some(write) = app.settings.pending.iter().find(|p| p.server == app.server
        && p.path.starts_with("/v1/directs/") && p.path.ends_with("/prompt")
        && p.body["request_id"] == serde_json::json!(command)).cloned() else { return; };
    app.settings.pending.retain(|p| p.id != write.id);
    app.in_flight.remove(&write.id);
    app.responses.remove(&write.id);
    app.queued_session_prompts.retain(|(_, id), _| *id != write.id);
    let next = RequestId::new();
    for prompt in app.session_prompts.values_mut().filter(|p| p.request == Some(write.id)) {
        prompt.request = None;
        prompt.id = next;
        prompt.dirty = true;
    }
    for saved in app.settings.session_prompts.iter_mut().filter(|p|
        p.draft.server == app.server && serde_json::json!(p.id) == write.body["request_id"]) {
        saved.id = next;
    }
}

/// Handle the focused chat composer before TextEdit consumes Escape. Dialogs,
/// previews and menus own their keyboard input instead of the underlying chat.
pub(crate) fn input(ctx: &egui::Context, app: &mut App) {
    let Some(scope) = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i))
        .map(|tab| tab.direct_id.unwrap_or(tab.root)) else {
        ctx.data_mut(|d| d.remove::<(CommandId, f64)>(key()));
        return;
    };
    let editor = ctx.data(|d| d.get_temp::<(egui::Id, egui::LayerId, egui::Rect)>(editor_key(scope)));
    if let Some((id, _, rect)) = editor {
        if ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p))) {
            ctx.memory_mut(|m| m.surrender_focus(id));
            ctx.data_mut(|d| d.remove::<(CommandId, f64)>(key()));
            return;
        }
    }
    if app.dialog.is_some() || app.image_preview.is_some() || egui::Popup::is_any_open(ctx)
        || !editor.is_some_and(|(id, layer, _)| ctx.memory(|m|
            (m.has_focus(id) || m.focused().is_none() && m.had_focus_last_frame(id))
                && m.allows_interaction(layer)))
    {
        ctx.data_mut(|d| d.remove::<(CommandId, f64)>(key()));
        return;
    }
    let (escapes, now) = ctx.input(|i| (
        i.events.iter().filter(|e| matches!(e, egui::Event::Key {
            key: egui::Key::Escape, pressed: true, repeat: false, modifiers, ..
        } if *modifiers == egui::Modifiers::NONE)).count(),
        i.time,
    ));
    let previous = ctx.data(|d| d.get_temp::<(CommandId, f64)>(key()));
    if previous.is_some_and(|(id, time)| id != scope || now - time >= 2.0) {
        ctx.data_mut(|d| d.remove::<(CommandId, f64)>(key()));
    }
    if escapes == 0 {
        let remaining = ctx.data(|d| d.get_temp::<(CommandId, f64)>(key()))
            .map(|(_, time)| 2.0 - (now - time));
        if let Some(remaining) = remaining {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining.max(0.0)));
        }
        return;
    }
    if target(app).is_none() { return; }
    ctx.input_mut(|i| { i.consume_key(egui::Modifiers::NONE, egui::Key::Escape); });
    // egui releases focus for Escape at begin_pass, before application input.
    // A handled composer gesture must retain focus for the second physical press.
    if let Some((id, _, _)) = editor { ctx.memory_mut(|m| m.request_focus(id)); }
    let previous = ctx.data_mut(|d| {
        let previous = d.get_temp::<(CommandId, f64)>(key());
        d.remove::<(CommandId, f64)>(key());
        previous
    });
    // SDL can deliver both physical presses in one frame. Do not collapse them
    // into a single boolean: the gesture must not depend on rendering speed.
    if escapes >= 2 || previous.is_some_and(|(id, time)| id == scope && (0.0..2.0).contains(&(now - time))) {
        match target(app) {
            Some(Target::Preparing(root)) => {
                if let Some(prompt) = app.session_prompts.get_mut(&root) { prompt.cancel_preparing_prompt(); }
            }
            Some(Target::Command { root, command }) => {
                let path = format!("/v1/commands/{root}/interrupt");
                if !app.settings.pending.iter().any(|p| p.server == app.server && p.path == path
                    && p.body["command_id"] == serde_json::json!(command)) {
                    withdraw_local_submission(app, command);
                    app.write(crate::tr!("Prompt abbrechen"), "POST", path,
                        serde_json::json!(InterruptSession { request_id: RequestId::new(), command_id: command }));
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
mod tests {
    use super::*;
    use factory_core::{AgentPhase, CommandState, RunnerCommand};
    use factory_protocol::SESSION_INTERRUPT_CAPABILITY;

    fn select_command(app: &mut App, command: &RunnerCommand) {
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0] = command.clone();
        if app.tabs.is_empty() { app.open_session(app.settings.project.unwrap(), command.session_root()); }
    }

    #[test]
    fn double_escape_in_opencode_view_preserves_prompt_draft() {
        for (direct, batched) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut app = crate::tests::fixture();
        let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.runners[0].capabilities.push(SESSION_INTERRUPT_CAPABILITY.into());
        s.server_capabilities.push(factory_protocol::SESSION_CHAT_CAPABILITY.into());
        s.server_capabilities.push(factory_protocol::directs::CAPABILITY.into());
        s.server_capabilities.push(factory_protocol::directs::PROMPT_QUEUE_CAPABILITY.into());
        let root = s.commands[0].id;
        s.manual_sessions.push(root);
        s.commands[0].state = CommandState::Accepted;
        s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let chat = direct.then(|| factory_protocol::directs::Direct {
            queue_wait: None, decision_pending: false, reference: None, release_agent: false,
            id: factory_core::CommandId::new(), project_id: s.projects[0].id,
            state: factory_protocol::directs::DirectState::Open, created_unix_ms: 1,
            stream_id: Some(s.commands[0].stream_id),
            selection: Some(factory_protocol::directs::DirectSelection {
                runner_id: s.commands[0].runner_id, model: None, optional_mcps: None,
            }),
            root_command_id: Some(root), current_command_id: Some(root), preparation_failed: false,
        });
        if let Some(chat) = &chat {
            s.commands[0].agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
            s.directs.push(chat.clone());
        }
        let project = app.settings.project.unwrap();
        if let Some(chat) = &chat { app.open_direct(chat); } else { app.open_session(project, root); }
        let draft_root = chat.as_ref().map_or(root, |chat| chat.id);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, time, events| {
            ctx.run(egui::RawInput {
                time: Some(time), events,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
                ..Default::default()
            }, |ctx| app.update(ctx))
        };
        draw(&mut app, 0.0, vec![]);
        app.session_prompts.get_mut(&draft_root).expect("visible composer").draft.prompt = "Keep my draft".into();
        let editor = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
        ctx.memory_mut(|m| m.request_focus(editor));
        assert!(ctx.data(|d| d.get_temp::<(egui::Id, egui::LayerId, egui::Rect)>(editor_key(draft_root))).is_some(), "composer registration {direct}");
        if batched {
            draw(&mut app, 0.1, [escape(false), escape(false)].concat());
        } else {
            let events = escape(false);
            let output = draw(&mut app, 0.1, vec![events[0].clone()]);
            draw(&mut app, 0.11, vec![events[1].clone()]);
            let mut text = vec![];
            for shape in output.shapes { crate::tests::shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|t| t.contains("esc nochmal") || t.contains("press esc again")), "{text:?}");
            assert!(app.settings.pending.is_empty());
            draw(&mut app, 0.2, vec![]);
            draw(&mut app, 0.3, vec![]);
            draw(&mut app, 1.9, vec![events[0].clone()]);
            draw(&mut app, 1.91, vec![events[1].clone()]);
        }
        assert_eq!(app.settings.pending.len(), 1);
        assert!(app.settings.pending[0].path.ends_with("/interrupt"));
        assert_eq!(app.settings.pending[0].body["command_id"], serde_json::json!(root));
        assert_eq!(app.session_prompts[&draft_root].draft.prompt, "Keep my draft");
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        }
    }

    fn escape(repeat: bool) -> Vec<egui::Event> {
        crate::native::enter_key_events(
            sdl3::keyboard::Keycode::Escape, sdl3::keyboard::Mod::NOMOD, repeat,
        )
    }

    fn focus_editor(ctx: &egui::Context, app: &App) {
        let tab = &app.tabs[app.active_tab - 1];
        let id = egui::Id::new("test-interrupt-editor");
        register_editor(ctx, tab.direct_id.unwrap_or(tab.root), id, egui::LayerId::background(), ctx.content_rect());
        ctx.memory_mut(|m| m.request_focus(id));
    }

    #[test]
    fn escape_outside_composer_or_in_a_popup_is_not_consumed_and_clears_the_gesture() {
        for popup in [false, true] {
            let mut app = crate::tests::fixture();
            let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
            command.state = CommandState::Accepted;
            select_command(&mut app, &command);
            let ctx = egui::Context::default();
            let _ = ctx.run(egui::RawInput { time: Some(0.0), events: escape(false),
                ..Default::default() }, |ctx| {
                focus_editor(ctx, &app);
                input(ctx, &mut app);
                assert!(hint(ctx));
            });
            let _ = ctx.run(egui::RawInput { time: Some(0.5), events: escape(false),
                ..Default::default() }, |ctx| {
                if popup {
                    focus_editor(ctx, &app);
                    egui::Popup::open_id(ctx, egui::Id::new("test-menu"));
                } else {
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new("other-field")));
                }
                input(ctx, &mut app);
                assert!(ctx.input(|i| i.key_pressed(egui::Key::Escape)));
                assert!(!hint(ctx));
            });
            assert!(app.settings.pending.is_empty());
        }
    }

    #[test]
    fn hint_expires_without_input_and_next_execution_can_be_interrupted() {
        let mut app = crate::tests::fixture();
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].capabilities.push(SESSION_INTERRUPT_CAPABILITY.into());
        let mut command = snapshot.commands[0].clone();
        command.state = CommandState::Accepted;
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let ctx = egui::Context::default();
        let draw = |app: &mut App, command: &RunnerCommand, time, events| {
            select_command(app, command);
            let _ = ctx.run(egui::RawInput { time: Some(time), events, ..Default::default() }, |ctx| {
                focus_editor(ctx, app);
                input(ctx, app);
            });
            hint(&ctx)
        };
        assert!(draw(&mut app, &command, 0.0, escape(false)));
        assert!(draw(&mut app, &command, 1.999, vec![]));
        assert!(!draw(&mut app, &command, 2.0, vec![]));
        assert!(app.settings.pending.is_empty());
        assert!(draw(&mut app, &command, 2.1, escape(false)));
        assert!(!draw(&mut app, &command, 3.9, escape(false)));
        assert_eq!(app.settings.pending.len(), 1);
        app.settings.pending.clear(); // Receipt has been applied before the next queued execution.
        // Native queued turns reuse the same command, while a continuation may get a new ID.
        assert!(draw(&mut app, &command, 4.0, escape(false)));
        assert!(!draw(&mut app, &command, 5.9, escape(false)));
        assert_eq!(app.settings.pending.len(), 1);
        app.settings.pending.clear();
        command.id = factory_core::CommandId::new();
        app.tabs[0].root = command.id;
        assert!(draw(&mut app, &command, 6.0, escape(false)));
        assert!(!draw(&mut app, &command, 7.9, escape(false)));
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].body["command_id"], serde_json::json!(command.id));
    }

    #[test]
    fn double_escape_interrupts_once_and_ignores_timeout_and_repeat() {
        for scenario in ["double", "factory-hosted", "timeout", "repeat", "typing", "offline", "modal", "other-run", "idle", "factory"] {
            let mut app = crate::tests::fixture();
            let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.runners[0].capabilities.push(SESSION_INTERRUPT_CAPABILITY.into());
            let mut command = snapshot.commands[0].clone();
            if scenario == "factory-hosted" {
                command.runner_id = factory_core::FACTORY_EXECUTOR_ID.parse().unwrap();
                snapshot.server_capabilities.push(SESSION_INTERRUPT_CAPABILITY.into());
            }
            command.state = CommandState::Accepted;
            command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
            let ctx = egui::Context::default();
            let draw = |app: &mut App, command: &RunnerCommand, time, events| {
                select_command(app, command);
                let _ = ctx.run(egui::RawInput { time: Some(time), events, ..Default::default() }, |ctx| {
                    focus_editor(ctx, app);
                    input(ctx, app);
                });
            };
            draw(&mut app, &command, 0.0, escape(false));
            assert!(app.settings.pending.is_empty(), "{scenario}: first ESC");
            if scenario == "typing" {
                draw(&mut app, &command, 0.1, vec![egui::Event::Text("draft".into())]);
            }
            if scenario == "offline" { app.online = false; }
            if scenario == "modal" { app.dialog = Some(crate::dialogs::Dialog::Read {
                title: "Test".into(), request: 99, path: "/test".into(),
            }); }
            if scenario == "other-run" { command.id = factory_core::CommandId::new(); }
            if scenario == "idle" { command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded; }
            if scenario == "factory" { command.agent_spec.as_mut().unwrap().role = "reviewer".into(); }
            draw(&mut app, &command, if scenario == "timeout" { 2.0 } else { 0.2 }, escape(scenario == "repeat"));
            if matches!(scenario, "double" | "factory-hosted" | "typing" | "offline" | "idle") {
                assert_eq!(app.settings.pending.len(), 1);
                assert_eq!(app.settings.pending[0].path, format!("/v1/commands/{}/interrupt", command.session_root()));
                assert_eq!(app.settings.pending[0].body["command_id"], serde_json::json!(command.id));
                draw(&mut app, &command, 0.3, escape(false));
                draw(&mut app, &command, 0.4, escape(false));
                assert_eq!(app.settings.pending.len(), 1);
            } else {
                assert!(app.settings.pending.is_empty(), "{scenario}");
            }
        }
    }

    #[test]
    fn focused_composer_interrupts_every_delivery_phase_without_capabilities() {
        for state in [CommandState::Pending, CommandState::Accepted] {
            for phase in [None, Some(AgentPhase::Starting), Some(AgentPhase::Running), Some(AgentPhase::Unknown)] {
                let mut app = crate::tests::fixture();
                let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
                snapshot.questions.clear();
                snapshot.runners[0].capabilities.clear();
                snapshot.server_capabilities.clear();
                let mut command = snapshot.commands[0].clone();
                command.state = state;
                command.agent_progress = phase.map(|phase| factory_core::AgentProgress {
                    phase, session_id: command.session_id(), message_id: factory_core::agent_message_id(command.id),
                    summary: String::new(),
                });
                select_command(&mut app, &command);
                let ctx = app.backend.context().clone();
                for (time, events) in [(0.1, escape(false)), (1.9, escape(false))] {
                    let _ = ctx.run(egui::RawInput { time: Some(time), events,
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0,900.0))),
                        ..Default::default() }, |ctx| {
                            focus_editor(ctx, &app);
                            input(ctx, &mut app);
                        });
                }
                assert_eq!(app.settings.pending.len(), 1, "{state:?} {phase:?}");
                assert_eq!(app.settings.pending[0].body["command_id"], serde_json::json!(command.id));
            }
        }
    }

    #[test]
    fn escape_before_factory_receipt_withdraws_only_current_submission_and_preserves_queue() {
        let mut app = crate::tests::fixture();
        let project = app.settings.project.unwrap();
        let direct: factory_protocol::directs::Direct = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(),"project_id":project,"state":"open","created_unix_ms":1,
            "root_command_id":null,"current_command_id":null,"selection":null,
            "stream_id":null,"preparation_failed":false
        })).unwrap();
        std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.push(direct.clone());
        app.open_direct(&direct);
        let first = RequestId::new();
        let second = RequestId::new();
        let path = format!("/v1/directs/{}/prompt",direct.id);
        let current = app.write("current","POST",path.clone(),serde_json::json!({"request_id":first,"prompt":"current"}));
        let queued = app.write("queued","POST",path,serde_json::json!({"request_id":second,"prompt":"queued"}));
        let queued_write = app.settings.pending.iter().find(|p|p.id==queued).unwrap().clone();
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput { time:Some(1.0), events:[escape(false),escape(false)].concat(),
            ..Default::default() }, |ctx| {
                focus_editor(ctx, &app);
                input(ctx,&mut app);
            });
        assert!(!app.settings.pending.iter().any(|p|p.id==current));
        assert_eq!(serde_json::to_value(app.settings.pending.iter().find(|p|p.id==queued).unwrap()).unwrap(),
            serde_json::to_value(queued_write).unwrap());
        let stop = app.settings.pending.iter().find(|p|p.path.ends_with("/interrupt")).unwrap();
        assert_eq!(stop.path,format!("/v1/commands/{}/interrupt",direct.id));
        assert_eq!(stop.body["command_id"],serde_json::json!(CommandId(first.0)));
        assert_eq!(app.settings.pending.len(),2);
    }
}
