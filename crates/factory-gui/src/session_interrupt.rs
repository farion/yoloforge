use crate::app::App;
use factory_core::RunnerCommand;
use factory_protocol::{InterruptSession, SESSION_INTERRUPT_CAPABILITY};

/// Shared by every OpenCode session surface, before TextEdit can surrender focus.
pub(crate) fn handle(ui: &mut egui::Ui, app: &mut App, command: Option<RunnerCommand>) -> bool {
    let key = egui::Id::new("opencode-double-escape");
    let target = command.filter(|c| app.online && app.dialog.is_none() && app.image_preview.is_none()
        && ui.is_enabled() && ui.is_visible() && !egui::Popup::is_any_open(ui.ctx())
        && factory_protocol::session_interruptible(c)
        && app.snapshot.as_deref().is_some_and(|s|
            c.runner_id.to_string() == factory_core::FACTORY_EXECUTOR_ID
                && s.server_capabilities.iter().any(|v| v == SESSION_INTERRUPT_CAPABILITY)
            || s.runners.iter().any(|r| r.id == c.runner_id
                && r.capabilities.iter().any(|v| v == SESSION_INTERRUPT_CAPABILITY))))
        .filter(|c| !app.settings.pending.iter().any(|p| p.server == app.server
            && p.path == format!("/v1/commands/{}/interrupt", c.session_root())));
    let Some(command) = target else {
        ui.ctx().data_mut(|d| d.remove::<(factory_core::CommandId, f64)>(key));
        return false;
    };
    let (escapes, now) = ui.input(|i| (
        i.events.iter().filter(|e| matches!(e, egui::Event::Key {
            key: egui::Key::Escape, pressed: true, repeat: false, modifiers, ..
        } if *modifiers == egui::Modifiers::NONE)).count(),
        i.time,
    ));
    let previous = ui.ctx().data(|d| d.get_temp::<(factory_core::CommandId, f64)>(key));
    if previous.is_some_and(|(id, time)| id != command.id || now - time >= 2.0) {
        ui.ctx().data_mut(|d| d.remove::<(factory_core::CommandId, f64)>(key));
    }
    if escapes == 0 {
        let remaining = ui.ctx().data(|d| d.get_temp::<(factory_core::CommandId, f64)>(key))
            .map(|(_, time)| 2.0 - (now - time));
        if let Some(remaining) = remaining {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(remaining.max(0.0)));
        }
        return remaining.is_some();
    }
    ui.input_mut(|i| { i.consume_key(egui::Modifiers::NONE, egui::Key::Escape); });
    let previous = ui.ctx().data_mut(|d| {
        let previous = d.get_temp::<(factory_core::CommandId, f64)>(key);
        d.remove::<(factory_core::CommandId, f64)>(key);
        previous
    });
    // SDL can deliver both physical presses in one frame. Do not collapse them
    // into a single boolean: the gesture must not depend on rendering speed.
    if escapes >= 2 || previous.is_some_and(|(id, time)| id == command.id && (0.0..2.0).contains(&(now - time))) {
        app.write(crate::tr!("Prompt abbrechen"), "POST",
            format!("/v1/commands/{}/interrupt", command.session_root()),
            serde_json::json!(InterruptSession { request_id: factory_core::RequestId::new(), command_id: command.id }));
        false
    } else {
        ui.ctx().data_mut(|d| d.insert_temp(key, (command.id, now)));
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use factory_core::{AgentPhase, CommandState};

    #[test]
    fn double_escape_in_opencode_view_preserves_prompt_draft() {
        for (direct, batched) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut app = crate::tests::fixture();
        let s = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.runners[0].capabilities.push(SESSION_INTERRUPT_CAPABILITY.into());
        s.server_capabilities.push(factory_protocol::SESSION_CHAT_CAPABILITY.into());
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
            let mut hint = false;
            let _ = ctx.run(egui::RawInput { time: Some(time), events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    hint = handle(ui, app, Some(command.clone()));
                });
            });
            hint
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
                let _ = ctx.run(egui::RawInput { time: Some(time), events, ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| handle(ui, app, Some(command.clone())));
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
            if matches!(scenario, "double" | "factory-hosted" | "typing") {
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
}
