use crate::{app::App, design, dialogs::Dialog, model::*};
use factory_core::*;
use factory_protocol::*;
use serde_json::json;
use std::sync::Arc;

mod sidebar_rail;

pub(crate) fn click_events(pos: egui::Pos2) -> Vec<egui::Event> {
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    vec![egui::Event::PointerMoved(pos), button(true), button(false)]
}

pub(crate) fn assert_server_compatibility_tooltip(
    ctx: &egui::Context,
    pos: egui::Pos2,
    draw: impl FnMut(Vec<egui::Event>) -> egui::FullOutput,
) {
    assert_hover_tooltip(ctx, pos, crate::tr!("Funktion deaktiviert: Serverversion inkompatibel"), draw);
}

pub(crate) fn assert_hover_tooltip(
    ctx: &egui::Context,
    pos: egui::Pos2,
    reason: &str,
    draw: impl FnMut(Vec<egui::Event>) -> egui::FullOutput,
) {
    let text = hover_frame_text(ctx, pos, draw);
    assert!(text.iter().any(|line| line == reason), "Missing tooltip {reason:?}: {text:?}");
}

pub(crate) fn hover_frame_text(
    ctx: &egui::Context,
    pos: egui::Pos2,
    mut draw: impl FnMut(Vec<egui::Event>) -> egui::FullOutput,
) -> Vec<String> {
    ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
    // egui suppresses tooltip activation from pointer movement immediately after a click.
    for _ in 0..8 {
        let _ = draw(vec![]);
    }
    let mut output = draw(vec![egui::Event::PointerMoved(pos)]);
    for _ in 0..7 {
        output = draw(vec![]);
    }
    let mut text = vec![];
    for shape in output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    text
}

fn enter_events(modifiers: egui::Modifiers) -> Vec<egui::Event> {
    [true, false].into_iter().map(|pressed| egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }).collect()
}

pub(crate) fn fixture() -> App {
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, "http://127.0.0.1:1".into(), None, None);
    app.settings.page = Page::Tasks;
    let p = ProjectId::new();
    let w = StreamId::new();
    let runner = RunnerId::new();
    let c = CommandId::new();
    let t = TicketId::new();
    let question = |id| json!({"id":id,"command_id":c,"session_id":agent_session_id(c),"revision":1,"external":{"external_id":format!("form_{id}"),"kind":"form","payload":{"title":"Farbe wählen","fields":[{"key":"color","title":"Farbe","type":"string","required":true,"options":[{"value":"blue","label":"Blau"}]}]}},"state":"pending","answer":null,"answer_request":null});
    let snapshot: Snapshot = serde_json::from_value(json!({
        "protocol_version":1,"server_version":"test","boot_id":BootId::new(),"revision":1,"event_cursor":0,
        "server_capabilities":[INTENT_STATE_CAPABILITY],
        "runners":[{"id":runner,"name":"Test-Runner","location":"local","version":"test","connection":"online","last_seen_unix_ms":0,"opencode":{"status":"ready","version":"test"}}],
        "projects":[{"id":p,"revision":1,"name":"Projekt 界","repository":"factory:managed","base_branch":"main","created_unix_ms":0}],
        "tickets":[{"id":t,"project_id":p,"revision":1,"title":"Aufgabe Grüße","description":"Vollständiger Prompt\n".repeat(100),"acceptance_criteria":"Alle Informationen erreichbar","priority":1,"status":"in_progress","created_unix_ms":0,"updated_unix_ms":0,"execution_command":c}],
        "streams":[{"id":w,"project_id":p,"revision":1,"goal":"Test-Arbeitsbereich","runner_id":runner,"ownership_epoch":1,"branch":"factory/test","ticket_ids":[t],"status":"waiting_input","created_unix_ms":0}],
        "commands":[{"id":c,"stream_id":w,"runner_id":runner,"ownership_epoch":1,"kind":"run_agent","state":"accepted","result":null,"agent_spec":{"prompt":"Test","profile":ExecutionProfile::default(),"read_only":false},"agent_progress":{"session_id":agent_session_id(c),"message_id":agent_message_id(c),"phase":"waiting_input","summary":"Wartet auf Rückfragen"},"created_unix_ms":0}],
        "questions":[question(QuestionId::new()),question(QuestionId::new())],"controls":[]
    })).unwrap();
    app.settings.project = Some(p);
    app.snapshot = Some(Arc::new(snapshot));
    app.online = true;
    app.dialog = None;
    app.settings_dirty = false;
    app
}

#[test]
#[ignore = "manual replay of a bounded desktop view; no server or database access"]
fn replay_desktop_view_frame_profile() {
    #[derive(serde::Deserialize)]
    struct Replay {
        query: factory_protocol::desktop_reads::ViewQuery,
        response: factory_protocol::desktop_reads::ViewResponse,
    }
    let path = std::env::var("YOLOFORGE_RENDER_VIEW_FIXTURE").expect("path to captured desktop views");
    let views: Vec<Replay> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    for mut view in views {
        let project = view.query.project;
        view.query.overview_project = project;
        let mut app = fixture();
        app.settings.project = project;
        app.settings.page = Page::Overview;
        app.backend.set_desktop_scope(view.query.clone());
        app.backend.emit_for_test(crate::backend::Event::DesktopView(view.query, view.response, vec![]));
        app.receive();
        let ctx = app.backend.context().clone();
        let mut layout = std::time::Duration::ZERO;
        let mut tessellation = std::time::Duration::ZERO;
        let mut last_delay = std::time::Duration::MAX;
        for frame in 0..40 {
            let started = std::time::Instant::now();
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 1232.0))),
                time: Some(10.0 + frame as f64 / 60.0),
                ..Default::default()
            }, |ctx| {
                app.factory_flow.observe(&app.server, app.snapshot.as_deref().unwrap(), true, frame * 1_000);
                egui::CentralPanel::default().show(ctx, |ui| crate::overview::show(ui, &mut app));
            });
            let layout_time = started.elapsed();
            last_delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let started = std::time::Instant::now();
            let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
            if frame >= 8 {
                layout += layout_time;
                tessellation += started.elapsed();
            }
        }
        assert!(app.backend.desktop_query_is_current(&app.desktop_window.as_ref().unwrap().0),
            "replay must render the loaded view rather than a loading placeholder");
        eprintln!("overview replay {project:?}: layout {:.3} ms, tessellation {:.3} ms, requested repaint {last_delay:?}; causes {:?}",
            layout.as_secs_f64() * 1000.0 / 32.0, tessellation.as_secs_f64() * 1000.0 / 32.0,
            ctx.repaint_causes());
    }
}

#[test]
fn image_preview_stays_above_the_opencode_tab_and_new_intent_dialog() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
        for opencode in [false, true] {
            let mut app = fixture();
            app.online = opencode;
            let ctx = app.backend.context().clone();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let image = PromptImage {
                name: "screenshot.png".into(), mime: "image/png".into(), data: "AA==".into(),
            };
            let root = app.snapshot.as_ref().unwrap().commands[0].id;
            let mut task_id = None;
            let thumbnail = if opencode {
                let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
                snapshot.questions.clear();
                snapshot.commands[0].state = CommandState::Succeeded;
                let ticket = snapshot.tickets[0].id;
                app.view_intent_run(ticket, Some(root));
                app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
                    sequence: 1, sample_revision: 1, captured_unix_ms: 1,
                    message: json!({"id":"image-message", "type":"user", "parts":[
                        {"type":"text", "text":"Nachricht mit Bild"},
                        {"type":"file", "name":image.name, "mime":image.mime, "data":image.data},
                    ]}),
                })]);
                format!("archive/{root}/1/0")
            } else {
                app.new_task();
                let Some(Dialog::Task(task)) = &mut app.dialog else { panic!("missing draft dialog") };
                task.draft.prompt = "Nicht abgeschickter Prompt".into();
                task.draft.images.push(image.clone());
                task_id = Some(task.id);
                format!("draft/{}", image_digest(std::slice::from_ref(&image)))
            };
            let texture = ctx.load_texture("test-attachment",
                egui::ColorImage::filled([640, 480], egui::Color32::BLUE), Default::default());
            app.previews.insert(thumbnail.clone(), Some(Ok(texture.clone())));
            let draw = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(screen), events, ..Default::default()
            }, |ctx| {
                if opencode { app.draw_shell(ctx); }
                app.draw_dialog(ctx);
            });
            let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
            for _ in 0..3 { draw(&mut app, vec![]); }
            let thumb = rect(egui::Id::new(("test-image-surface", &thumbnail)));
            draw(&mut app, click_events(thumb.center()));
            assert!(app.image_preview.is_some(), "clicking the thumbnail opens the overlay");
            assert!(app.clipboard_image_target().is_none());
            for _ in 0..2 { draw(&mut app, vec![]); }
            let full = app.previews.keys().find(|key| key.starts_with("full/")).unwrap().clone();
            app.previews.insert(full.clone(), Some(Ok(texture)));
            for _ in 0..2 { draw(&mut app, vec![]); }
            let output = draw(&mut app, vec![]);
            let bounds = rect(egui::Id::new("test-image-preview-bounds"));
            let close = rect(egui::Id::new("test-image-preview-close"));
            let enlarged = rect(egui::Id::new(("test-image-surface", &full)));
            assert!(screen.shrink(30.0).contains_rect(bounds), "preview outside margins: {bounds:?}");
            assert!(bounds.contains_rect(close) && bounds.contains_rect(enlarged));
            assert!(enlarged.width() > thumb.width() && enlarged.height() > thumb.height());
            let mut text = vec![];
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            let parent_text = if opencode { "Nachricht mit Bild" } else { "Nicht abgeschickter Prompt" };
            // The persistent composer may clip an older transcript line on a
            // small window. Its session stays visible and its archive intact.
            let parent = text.iter().position(|line| line == parent_text).or_else(|| {
                if !opencode {return None;}
                assert!(app.tabs[0].archives[&root][0].message.to_string().contains(parent_text));
                let title=&app.snapshot.as_ref().unwrap().tickets[0].title;
                text.iter().position(|line|line==title)
            }).expect("parent session or draft is still drawn");
            let overlay = text.iter().position(|line| line == &image.name).expect("image title is drawn");
            assert!(parent < overlay, "the image must be painted above the parent");
            if opencode {
                assert!(app.dialog.is_none());
                draw(&mut app, vec![egui::Event::Key {
                    key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
                assert!(app.dialog.is_none());
                assert_eq!(app.tabs[app.active_tab - 1].root, root, "the OpenCode tab must survive");
            } else {
                draw(&mut app, click_events(close.center()));
                let Some(Dialog::Task(task)) = &app.dialog else { panic!("draft dialog was closed") };
                assert_eq!(Some(task.id), task_id);
                assert_eq!(task.draft.prompt, "Nicht abgeschickter Prompt");
                assert_eq!(task.draft.images, vec![image.clone()]);
            }
            assert!(app.image_preview.is_none(), "only the top layer closes");
            if !opencode {
                for _ in 0..2 { draw(&mut app, vec![]); }
                draw(&mut app, click_events(thumb.center()));
                for _ in 0..2 { draw(&mut app, vec![]); }
                assert!(app.image_preview.is_some());
                draw(&mut app, click_events(egui::pos2(10.0, 10.0)));
                assert!(app.image_preview.is_none(), "the backdrop closes only the image");
                assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if Some(task.id) == task_id));
                for _ in 0..2 { draw(&mut app, vec![]); }
                let remove = rect(egui::Id::new(("test-attachment-remove", image.name.as_str())));
                draw(&mut app, click_events(remove.center()));
                assert!(app.image_preview.is_none(), "remove must not open the preview");
                assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if task.draft.images.is_empty()));
            }
        }
    }
}

#[test]
fn legacy_publication_failure_stays_in_queue_and_completion_notice_is_corrected() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    let command = &mut s.commands[0];
    command.state = CommandState::Succeeded;
    let agent = command.agent_progress.as_mut().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "Agent fertig\n\nErgebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert: Projektordner enthaelt eigene Aenderungen".into();
    command.result = Some(CommandOutput::Agent { agent: agent.clone() });
    let ticket = &mut s.tickets[0];
    ticket.execution_command = Some(command.id);
    ticket.key = "YOLO-7".into();
    ticket.status = TicketState::IntegrationCheckoutBlocked;
    let n = Notification {
        id: 1, project_id: Some(ticket.project_id), command_id: Some(command.id),
        ticket_id: Some(ticket.id), question_id: None, title: "Aufgabe abgeschlossen".into(),
        kind: "command.updated".into(), created_unix_ms: 1, read: false,
    };
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    let label = task_status(s, &s.tickets[0]);
    assert_eq!(label, TicketState::IntegrationCheckoutBlocked.label_de());
    // Historical notifications retain their event wording, never drive state.
    assert_eq!(app.notification_label(&n), "YOLO-7: Übernahme blockiert");
}

#[test]
fn manually_completed_merger_moves_to_archive_without_changing_run_history() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = &mut snapshot.commands[0];
    command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    command.state = CommandState::Failed;
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::RecoveryQueued;
    let project = ticket.project_id;
    snapshot.intent_problems.push(IntentProblem {
        ticket_id: ticket.id, command_id: command.id, reason: "Merge fehlgeschlagen".into(), solution: None, mcp: None,
    });
    assert_eq!(task_bucket(snapshot, &snapshot.tickets[0]), TaskBucket::Current);
    assert_eq!(active_intent_problems(snapshot, project).count(), 1);
    snapshot.tickets[0].status = TicketState::Done;
    assert_eq!(task_bucket(snapshot, &snapshot.tickets[0]), TaskBucket::Archive);
    assert_eq!(task_display_status(snapshot, &snapshot.tickets[0]), crate::tr!("Abgeschlossen"));
    assert_eq!(active_intent_problems(snapshot, project).count(), 0);
    assert_eq!(intent_problems_for_status(snapshot, project, true).count(), 1);
    assert_eq!(snapshot.commands[0].state, CommandState::Failed);

    snapshot.tickets[0].status = TicketState::MergerExhausted;
    let ticket = snapshot.tickets[0].id;
    let revision = snapshot.tickets[0].revision;
    app.navigate(Target::IntentProblem(project, ticket));
    assert!(app.dialog.is_none(), "The intent dialog must not hide the Inbox actions");
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            events, ..Default::default()
        }, |ctx| {
            if app.dialog.is_none() {
                let snapshot = app.snapshot.clone().unwrap();
                egui::CentralPanel::default().show(ctx, |ui| {
                    let problems = active_intent_problems(&snapshot, project).collect();
                    app.intent_problems(ui, &snapshot, problems);
                });
            }
            app.draw_dialog(ctx);
        });
    };
    draw(&mut app, vec![]);
    let action: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-intent-recovery-complete", ticket)))).unwrap();
    draw(&mut app, click_events(action.center()));
    assert!(app.settings.pending.is_empty());
    for _ in 0..3 { draw(&mut app, vec![]); }
    let confirm: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-intent-complete-confirm"))).unwrap();
    draw(&mut app, click_events(confirm.center()));
    let [pending] = app.settings.pending.as_slice() else { panic!("Expected exactly one pending confirmation") };
    assert_eq!(pending.path, format!("/v1/tickets/{ticket}"));
    assert_eq!(pending.body["status"], "done");
    assert_eq!(pending.body["expected_revision"], json!(revision));
}

#[test]
fn intent_offers_reset_after_merger_only_with_a_compatible_runner() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].status = TicketState::MergerExhausted;
    s.streams[0].status = StreamState::Blocked;
    s.questions.clear();
    let mut merger = s.commands[0].clone();
    merger.id = CommandId::new();
    merger.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    merger.state = CommandState::Failed;
    let work = &mut s.commands[0];
    work.state = CommandState::Succeeded;
    let mut result = work.agent_progress.clone().unwrap();
    result.phase = AgentPhase::Succeeded;
    result.summary = PUBLICATION_CONFLICT_PREFIX.into();
    work.result = Some(CommandOutput::Agent { agent: result });
    let ticket = &s.tickets[0];
    let (project, ticket) = (ticket.project_id, ticket.id);
    s.intent_problems.push(IntentProblem {
        ticket_id: ticket, command_id: work.id, reason: "Übernahme blockiert".into(), solution: None, mcp: None,
    });
    s.commands.push(merger);
    s.server_capabilities.extend([DRAFT_RESET_CAPABILITY.into(), MERGER_DRAFT_RESET_CAPABILITY.into()]);
    s.runners[0].capabilities.push(DRAFT_RESET_CAPABILITY.into());
    app.navigate(Target::IntentProblem(project, ticket));
    let ctx = app.backend.context().clone();
    let intent_labels = |app: &mut App| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut labels = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut labels); }
        labels
    };
    let reset_label = crate::tr!("Zurück zum Entwurf");
    let labels = intent_labels(&mut app);
    assert!(labels.iter().any(|label| label == "Übernahme blockiert"), "The blocker must be visible even when the runner cannot reset it");
    assert!(!labels.iter().any(|label| label == reset_label));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].capabilities.push(MERGER_DRAFT_RESET_CAPABILITY.into());
    let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
    let _ = ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events: click_events(more.center()), ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    assert!(intent_labels(&mut app).iter().any(|label| label == reset_label));

    // Automatic Merger recovery does not offer a user action for an earlier failure.
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::IntegrationCheckoutBlocked;
    assert_eq!(active_intent_problems(app.snapshot.as_ref().unwrap(), project).count(), 0);
    assert!(!intent_labels(&mut app).iter().any(|label| label == reset_label));
}

#[test]
fn completion_notifications_use_the_ticket_key_instead_of_the_project_name() {
    use crate::i18n::{set_language, Language};

    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.projects[0].name = "YoloForge".into();
    let ticket = &mut snapshot.tickets[0];
    ticket.key = "YOLO-5".into();
    let mut notification = Notification {
        id: 1,
        project_id: Some(ticket.project_id),
        command_id: ticket.execution_command,
        question_id: None,
        ticket_id: None,
        title: "Aufgabe abgeschlossen".into(),
        kind: "command.updated".into(),
        created_unix_ms: 0,
        read: false,
    };

    set_language(Language::German);
    assert_eq!(app.notification_label(&notification), "YOLO-5 abgeschlossen");
    set_language(Language::English);
    assert_eq!(app.notification_label(&notification), "YOLO-5 completed");

    set_language(Language::German);
    notification.command_id = Some(CommandId::new());
    assert_eq!(app.notification_label(&notification), "YoloForge: Intent abgeschlossen");
    notification.title = "Aufgabe fehlgeschlagen".into();
    assert_eq!(app.notification_label(&notification), "YoloForge: Aufgabe fehlgeschlagen");
}

#[test]
fn task_advanced_toggle_hides_choices_and_second_divider_by_default() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(INTENT_RUNNER_CAPABILITY.into());
    let project = app.settings.project.unwrap();
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    let Dialog::Task(task) = &mut dialog else { unreachable!() };
    let id = task.id;
    task.draft.prompt = "Eingabe beim Einklappen behalten".into();
    task.draft.local_mcps = Some(vec![]);
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| { assert!(!dialog.show(ctx, app)); });
    for expanded in [false, true, false] {
        for _ in 0..4 { let _ = render(&mut dialog, &mut app, vec![]); }
        let output = render(&mut dialog, &mut app, vec![]);
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert_eq!(text.iter().any(|t| t == "Projektwissen hinzufügen"), expanded);
        assert_eq!(text.iter().any(|t| t == "MCPs"), expanded);
        assert_eq!(text.iter().any(|t| t == "Auto Runner"), expanded);
        assert_eq!(text.iter().filter(|t| t.as_str() == "Grill me").count(), 1);
        let advanced: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-advanced", id)))).unwrap();
        let grill_me: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-grill-me", id)))).unwrap();
        let submit: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-action", id, false)))).unwrap();
        assert!(advanced.right() < grill_me.left() && grill_me.right() < submit.left());
        assert!((advanced.center().y - submit.center().y).abs() < 1.0);
        assert!((grill_me.center().y - submit.center().y).abs() < 1.0);
        let Dialog::Task(task) = &dialog else { unreachable!() };
        assert_eq!(task.advanced, expanded);
        assert_eq!(task.draft.prompt, "Eingabe beim Einklappen behalten");
        assert_eq!(task.draft.local_mcps, Some(vec![]));
        if expanded {
            let divider: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-footer-divider", id)))).unwrap();
            let mcps: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-mcps", id)))).unwrap();
            assert!(mcps.bottom() < divider.top() && divider.bottom() < submit.top());
        } else {
            assert!(ctx.memory(|m| m.area_rect(egui::Id::new(("factory-task", id)))).unwrap().height() < 400.0);
        }
        if task.draft.grill_me.is_none() {
            let _ = render(&mut dialog, &mut app, click_events(grill_me.center()));
            let Dialog::Task(task) = &dialog else { unreachable!() };
            assert_eq!(task.draft.grill_me, Some(true));
        } else {
            assert_eq!(task.draft.grill_me, Some(true));
        }
        let _ = render(&mut dialog, &mut app, click_events(advanced.center()));
    }
    assert!(app.settings.pending.is_empty());
    let Dialog::Task(fresh) = Dialog::task(app.server.clone(), project, None) else { unreachable!() };
    assert!(!fresh.advanced);
    assert_eq!(fresh.draft.grill_me, None);
}

#[test]
fn dropdowns_use_available_height_and_scroll_only_on_overflow() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    for (height, count) in [(420.0, 4), (900.0, 8), (420.0, 30)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, height));
        let id = egui::Id::new(("dropdown-height", count));
        let mut selected = None;
        let mut render = |events, open| {
            let mut rows = vec![];
            let mut button = egui::Rect::NOTHING;
            let mut popup = id;
            let _ = ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add_space(height - 70.0);
                    let response = egui::ComboBox::from_id_salt(id)
                        .width(240.0).selected_text("Auswahl")
                        .show_ui(ui, |ui| {
                            for index in 0..count {
                                let row = design::navigation_row(ui, &format!("Option {index}"), selected == Some(index), None);
                                rows.push((row.rect, ui.clip_rect()));
                                if row.clicked() {
                                    selected = Some(index);
                                    ui.close();
                                }
                            }
                        }).response;
                    button = response.rect;
                    popup = response.id.with("popup");
                    if open { egui::Popup::open_id(ctx, popup); }
                });
            });
            (rows, button, popup)
        };
        let _ = render(vec![], true);
        // Popup sizing and placement settle over subsequent frames.
        for _ in 0..4 { let _ = render(vec![], false); }
        let (rows, button, popup) = render(vec![], false);
        assert_eq!(rows.len(), count);
        let popup_rect = ctx.memory(|m| m.area_rect(popup)).unwrap();
        assert!(screen.contains_rect(popup_rect), "{popup_rect:?} outside {screen:?}");
        if count <= 8 {
            assert!(popup_rect.bottom() <= button.top(), "Menu should open above the button");
            for (row, clip) in &rows {
                assert!(clip.contains_rect(*row), "Fitting option clipped: {row:?}, clip {clip:?}");
            }
            let _ = render(click_events(rows.last().unwrap().0.center()), false);
        } else {
            let (last, clip) = rows.last().unwrap();
            assert!(!clip.contains_rect(*last), "Overflow must remain scrollable");
            let events = vec![
                egui::Event::PointerMoved(popup_rect.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -300.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let _ = render(events, false);
            let (scrolled, _, _) = render(vec![], false);
            assert!(scrolled[0].0.top() < rows[0].0.top(), "Overflow should scroll with the wheel");
        }
        drop(render);
        if count <= 8 { assert_eq!(selected, Some(count - 1)); }
        egui::Popup::close_id(&ctx, popup);
    }
}

#[test]
fn checkboxes_have_a_global_comfortable_gap_before_their_labels() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    assert_eq!(ctx.style().spacing.icon_spacing, 12.0);
    let mut checked = false;
    let mut rows = vec![];
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            rows.push(("Aktive Checkbox", ui.checkbox(&mut checked, "Aktive Checkbox").rect));
            ui.add_enabled_ui(false, |ui| {
                rows.push(("Deaktivierte Checkbox", ui.checkbox(&mut checked, "Deaktivierte Checkbox").rect));
            });
        });
    });
    for (label, rect) in rows {
        let text_position = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text == label => Some(text.pos),
            _ => None,
        }).unwrap();
        let gap = text_position.x - rect.left() - ctx.style().spacing.icon_width;
        assert!(gap >= 11.5, "{label}: {gap}");
    }
}

#[test]
fn task_action_checkboxes_persist_and_offline_has_one_action_without_mcps() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    let Dialog::Task(task) = &dialog else { unreachable!() };
    let id = task.id;
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| { assert!(!dialog.show(ctx, app)); });
    for _ in 0..3 { let _ = render(&mut dialog, &mut app, vec![]); }
    for key in ["test-task-keep-open", "test-task-as-draft"] {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new((key, id)))).unwrap();
        let _ = render(&mut dialog, &mut app, click_events(rect.center()));
    }
    assert!(app.settings.task_keep_open && app.settings.task_as_draft);
    assert!(app.settings_dirty);
    let output = render(&mut dialog, &mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert_eq!(text.iter().filter(|t| t.as_str() == "Entwurf & neu").count(), 1);
    assert!(!text.iter().any(|t| t == "Einreihen" || t == "Einreihen & neu"));
    let saved = serde_json::to_value(&app.settings).unwrap();
    let mut restored = fixture();
    restored.settings = serde_json::from_value(saved).unwrap();
    restored.online = false;
    let mut offline = Dialog::task(restored.server.clone(), project, None);
    let Dialog::Task(task) = &mut offline else { unreachable!() };
    let offline_id = task.id;
    task.draft.prompt = "Offline und danach direkt weiter".into();
    let ctx = restored.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| { assert!(!dialog.show(ctx, app)); });
    for _ in 0..3 { let _ = render(&mut offline, &mut restored, vec![]); }
    let output = render(&mut offline, &mut restored, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|t| t == "Nicht schließen"));
    assert!(text.iter().any(|t| t == "Vorbereiten & neu"));
    assert!(!text.iter().any(|t| t == "Entwurf" || t == "MCPs" || t == "Lokal vorbereiten"));
    let _ = render(&mut offline, &mut restored, enter_events(egui::Modifiers::NONE));
    let _ = render(&mut offline, &mut restored, vec![]);
    assert!(matches!(&offline, Dialog::Task(task) if task.id != offline_id && task.draft.prompt.is_empty()));
    assert_eq!(restored.settings.offline_tasks.len(), 1);
    assert!(restored.settings.pending.is_empty());
    assert!(restored.settings.task_keep_open && restored.settings.task_as_draft);
}

#[test]
fn task_advanced_options_use_two_rows_without_widening_the_dialog() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(INTENT_RUNNER_CAPABILITY.into());
    crate::model_settings::seed(&mut app, true);
    let project = app.settings.project.unwrap();
    let factory = app.models.factory.value.as_mut().unwrap();
    factory.default_model.as_mut().unwrap().model_id = "gpt-6.2-sol".into();
    factory.accesses[0].models = vec!["gpt-6.2-sol".into()];
    app.models.projects.entry(project).or_default().value =
        Some(factory_protocol::models::ProjectModelSettings {
            revision: Revision(1), roles: Default::default(),
        });
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(1360.0, 900.0), egui::vec2(680.0, 400.0)] {
        let mut dialog = Dialog::task(app.server.clone(), project, None);
        let Dialog::Task(task) = &dialog else { unreachable!() };
        let id = task.id;
        let modal_id = egui::Id::new(("factory-task", id));
        let modal_rect = || ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let render = |app: &mut App, dialog: &mut Dialog| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| { dialog.show(ctx, app); });
        for _ in 0..3 { let _ = render(&mut app, &mut dialog); }
        let collapsed = modal_rect();
        let Dialog::Task(task) = &mut dialog else { unreachable!() };
        task.advanced = true;
        for _ in 0..3 { let _ = render(&mut app, &mut dialog); }
        let output = render(&mut app, &mut dialog);
        let expanded = modal_rect();
        assert!((expanded.width() - collapsed.width()).abs() < 1.0, "{collapsed:?} {expanded:?}");
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|t| t == "Default (gpt-6.2-sol / OpenAI Arbeit)"));
        assert!(text.iter().any(|t| t == "Projektwissen hinzufügen"));
        assert!(!text.iter().any(|t| t == "Implementer-Modell" || t == "OpenAI Arbeit · gpt-6.2-sol"));

        let rect = |key| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((key, id)))).unwrap();
        let (model, runner) = (rect("test-task-model"), rect("test-task-runner"));
        let (knowledge, attachments, mcps) = (rect("test-task-knowledge"), rect("test-task-attachments"), rect("test-task-mcps"));
        let divider = rect("test-task-footer-divider");
        let queue: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-action", id, false)))).unwrap();
        let (body, _): (egui::Rect, egui::Vec2) = ctx.data_mut(|d| d.get_temp(modal_id.with("test-body-scroll"))).unwrap();
        assert!(body.bottom() <= model.top());
        assert!(model.width() >= 300.0 && model.width() <= 421.0);
        assert!(model.right() < runner.left() && (model.center().y - runner.center().y).abs() < 1.0);
        assert!(model.bottom().max(runner.bottom()) < knowledge.top());
        assert!(knowledge.right() < attachments.left() && attachments.right() < mcps.left());
        for action in [attachments, mcps] {
            assert!((action.center().y - knowledge.center().y).abs() < 1.0);
        }
        assert!(mcps.bottom() < divider.top() && divider.bottom() < queue.top());
        for control in [model, runner, knowledge, attachments, mcps, queue] {
            assert!(expanded.contains_rect(control) && control.bottom() <= size.y, "{control:?} in {expanded:?}");
        }
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn overview_is_the_start_destination_and_survives_offline_fallback() {
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, String::new(), None, None);
    assert_eq!(app.settings.page, Page::Overview);
    app.enter_offline_mode();
    assert_eq!(app.page(), Page::Tasks);
    app.connecting = true;
    let output = ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1340.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    assert_eq!(app.page(), Page::Overview);
    assert!(crate::skeleton::tests::overview_visible(&output));
    app.connecting = false;
    app.online = true;
    assert_eq!(app.page(), Page::Overview);
}

#[test]
fn offline_shell_redirects_disables_navigation_and_shows_status_in_header() {
    let mut app = fixture();
    let snapshot = app.snapshot.clone().unwrap();
    app.cache_projects(&snapshot.projects);
    app.set_page(Page::Releases);
    assert_eq!(app.page(), Page::Releases);
    app.dialog = Some(Dialog::FactorySettings);
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Err("network gone".into())));
    app.receive();
    assert!(!app.online);
    assert_eq!(app.page(), Page::Tasks);
    assert_eq!(app.active_tab, 0);
    assert!(app.dialog.is_none());
    app.snapshot = None; // A restart still has the server-scoped project cache.
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    app.settings.page = Page::Synchronization; // A saved Sync view cannot open before connection.
    assert_eq!(app.project().unwrap().id, snapshot.projects[0].id);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    assert_eq!(app.page(), Page::Tasks);
    let output = render(&mut app, vec![]);
    let mut text = vec![];
    for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|t| t == "Keine Verbindung zum Server"
        || t == "Bereite Aufgaben für ein gespeichertes Projekt vor."));
    assert!(text.iter().any(|t| t == crate::tr!("Noch keine lokal vorbereiteten Aufgaben für dieses Projekt.")));
    assert!(text.iter().any(|t| t == Page::Tasks.icon()));
    let (bounds, state): (egui::Rect, egui::Rect) =
        ctx.data_mut(|d| d.get_temp(egui::Id::new("test-list-empty-state"))).unwrap();
    assert!(bounds.height() > 200.0);
    assert!((bounds.center() - state.center()).length() < 1.0, "{bounds:?} {state:?}");
    let connection: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-header-connect"))).unwrap();
    assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if connection.contains(text.pos)
            && text.galley.job.text == "Nicht verbunden" && text.fallback_color == crate::app::MUTED)));
    assert!(!text.iter().any(|t| t.starts_with("Offline-Modus:")));
    for (navigation, page) in [
        ("test-project-navigation", Page::Releases),
        ("test-project-navigation", Page::Synchronization),
        ("test-factory-navigation", Page::Infrastructure),
        ("test-project-navigation", Page::Overview),
    ] {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new((navigation, page)))).unwrap();
        assert_hover_tooltip(&ctx, rect.center(), crate::tr!("Keine Verbindung zum Server."), |events| render(&mut app, events));
        let _ = render(&mut app, click_events(rect.center()));
        assert_eq!(app.page(), Page::Tasks);
    }
    app.set_page(Page::Synchronization);
    assert_eq!(app.page(), Page::Tasks);
    app.set_page(Page::Settings);
    assert!(app.dialog.is_none());
    let settings: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-icon-button", Page::Settings.title())))).unwrap();
    assert_hover_tooltip(&ctx, settings.center(), crate::tr!("Keine Verbindung zum Server."), |events| render(&mut app, events));
    let _ = render(&mut app, click_events(settings.center()));
    assert!(app.dialog.is_none());
    assert_eq!(app.page(), Page::Tasks);
    let version: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-sidebar-version"))).unwrap();
    let _ = render(&mut app, click_events(version.center()));
    assert!(matches!(app.dialog.take(), Some(Dialog::About)));
    let (_, menu): (egui::Rect, egui::Rect) = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-project-controls"))).unwrap();
    assert_hover_tooltip(&ctx, menu.center(), crate::tr!("Keine Verbindung zum Server."), |events| render(&mut app, events));
    let output = render(&mut app, click_events(menu.center()));
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|t| t == "Projekteinstellungen"));
    app.new_task();
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if !task.read_only));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn log_is_reachable_without_a_connection_and_stays_open_on_connection_loss() {
    use crate::backend::Event;

    let mut app = fixture();
    let snapshot = app.snapshot.take().unwrap();
    app.online = false;
    app.settings.project = None;
    let error = "Factory connection refused";
    app.backend.emit_for_test(Event::Snapshot(Err(error.into())));
    app.receive();

    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let assert_log = |app: &mut App, messages: &[&str]| {
        for _ in 0..3 { let _ = render(app, vec![]); }
        let output = render(app, vec![]);
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert_eq!(app.page(), Page::Diagnostics);
        for message in messages {
            assert!(text.iter().any(|line| line.contains(message)), "{text:?}");
        }
    };

    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let log: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-factory-navigation", Page::Diagnostics)))).unwrap();
    let _ = render(&mut app, click_events(log.center()));
    assert_log(&mut app, &[error]);
    assert!(!app.events_loading, "Opening the log offline must not start a history request");

    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.as_ref().clone())));
    app.receive();
    assert!(app.online);
    app.events.push(FactoryEvent { sequence: 1, kind: "command.created".into(),
        aggregate_id: "cached-event".into(), created_unix_ms: 1, payload: json!({}) });
    let lost = "Factory connection lost";
    app.backend.emit_for_test(Event::Snapshot(Err(lost.into())));
    app.receive();
    assert!(!app.online);
    assert_log(&mut app, &[lost, "cached-event"]);

    app.set_page(Page::Tasks);
    app.navigate(Target::Diagnose(None));
    assert_log(&mut app, &[lost]);
}

#[test]
fn open_project_menu_explains_why_actions_need_a_selected_project() {
    let mut app = fixture();
    app.settings.project = None;
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..4 { let _ = render(&mut app, vec![]); }
    let (_, menu): (egui::Rect, egui::Rect) = ctx.data(|d| d.get_temp(egui::Id::new("test-project-controls"))).unwrap();
    let _ = render(&mut app, click_events(menu.center()));
    for _ in 0..4 { let _ = render(&mut app, vec![]); }
    let [_, settings, pause, usage, delete]: [egui::Rect; 5] =
        ctx.data(|d| d.get_temp(egui::Id::new("test-project-menu-rows"))).unwrap();
    let local_copy: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-project-menu-local-copy"))).unwrap();
    for row in [settings, local_copy, pause, usage, delete] {
        assert_hover_tooltip(&ctx, row.center(), crate::tr!("Wähle zuerst ein Projekt aus."), |events| render(&mut app, events));
    }
    let _ = render(&mut app, click_events(delete.center()));
    assert!(app.dialog.is_none());
    assert!(app.settings.pending.is_empty());
}

#[test]
fn local_copy_menu_opens_compact_dialog_with_safe_folder_actions() {
    use crate::backend::Event;

    for size in [egui::vec2(520.0, 360.0), egui::vec2(1440.0, 900.0)] {
        let mut app = fixture();
        app.backend.use_manual_snapshots_for_test();
        let project = app.settings.project.unwrap();
        let ctx = app.backend.context().clone();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(screen), events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
        let choose = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-local-copy-choose"))).unwrap();
        let confirm = || ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-local-copy-confirm"))).unwrap();
        let text_in = |output: egui::FullOutput, label: &str| {
            let mut text = vec![];
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|line| line.contains(label)), "Missing {label}: {text:?}");
        };
        for _ in 0..4 { let _ = render(&mut app, vec![]); }
        let (_, menu): (egui::Rect, egui::Rect) = ctx.data(|d| d.get_temp(egui::Id::new("test-project-controls"))).unwrap();
        let _ = render(&mut app, click_events(menu.center()));
        for _ in 0..3 { let _ = render(&mut app, vec![]); }
        let row = rect("test-project-menu-local-copy");
        let [_, settings, ..]: [egui::Rect; 5] = ctx.data(|d| d.get_temp(egui::Id::new("test-project-menu-rows"))).unwrap();
        assert_eq!((row.left(), row.width()), (settings.left(), settings.width()));
        let _ = render(&mut app, click_events(row.center()));
        assert!(matches!(app.dialog, Some(Dialog::LocalCopy { project: id, confirm_remove: false }) if id == project));
        assert!(app.local_copy_picker.is_none());
        for _ in 0..3 { let _ = render(&mut app, vec![]); }
        text_in(render(&mut app, vec![]), crate::tr!("Keine lokale Kopie registriert"));
        assert!(!choose().1, "A server without sync-target support cannot configure a folder");
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.protocol_version = PROTOCOL_VERSION;
        snapshot.server_capabilities.push(project_sync::TARGETS_CAPABILITY.into());
        let _ = render(&mut app, vec![]);
        assert!(choose().1);
        let _ = render(&mut app, click_events(choose().0.center()));
        assert_eq!(app.local_copy_picker, Some((app.server.clone(), project)));
        let _ = render(&mut app, vec![]);
        assert!(!choose().1);
        app.backend.emit_for_test(Event::LocalCopyFolder(project, None));
        app.receive();
        assert!(app.settings.local_copies.is_empty());
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, click_events(choose().0.center()));
        let path = "/home/test/Projekt mit Leerzeichen";
        app.backend.emit_for_test(Event::LocalCopyFolder(project, Some(path.into())));
        app.receive();
        assert_eq!(app.settings.local_copies[0].path, path);
        text_in(render(&mut app, vec![]), path);

        let _ = render(&mut app, click_events(rect("test-local-copy-remove").center()));
        text_in(render(&mut app, vec![]), crate::tr!("Entfernt nur die Zuordnung. Dateien bleiben erhalten."));
        let bounds = rect("test-local-copy-bounds");
        let body = rect("test-local-copy-body");
        let (remove, cancel) = confirm();
        let close = rect("test-dialog-close-rect");
        assert!(screen.shrink(30.0).contains_rect(bounds), "{screen:?} vs {bounds:?}; body {body:?}, close {close:?}, remove {remove:?}");
        assert!(bounds.height() < 260.0 && bounds.width() <= 490.0, "{bounds:?}");
        assert!(bounds.contains_rect(close) && bounds.contains_rect(remove));
        assert!((12.0..55.0).contains(&(remove.top() - body.bottom())), "{body:?} vs {remove:?}");
        let _ = render(&mut app, click_events(cancel.center()));
        assert_eq!(app.settings.local_copies[0].path, path);
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, click_events(rect("test-local-copy-remove").center()));
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, click_events(confirm().0.center()));
        assert!(app.settings.local_copies.is_empty());
        let _ = render(&mut app, vec![]);
        let _ = render(&mut app, click_events(rect("test-dialog-close-rect").center()));
        assert!(app.dialog.is_none());
    }
}

#[test]
fn offline_task_editor_prepares_locally_with_attachments_and_keeps_closed_edits() {
    let mut app = fixture();
    app.online = false;
    app.new_task();
    let Some(Dialog::Task(task)) = &mut app.dialog else { panic!("Expected local task editor") };
    task.draft.prompt = "Offline vorbereiten".into();
    let file = PromptFile::from_bytes("notizen.txt".into(), b"offline notes").unwrap();
    task.draft.files = vec![file.clone()];
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| {
        app.draw_shell(ctx);
        if let Some(mut dialog) = app.dialog.take() {
            if !dialog.show(ctx, app) { app.dialog = Some(dialog); }
        }
    });
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let output = render(&mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|t| t == "Entwurf" || t == "Entwurf & neu" || t == egui_phosphor::regular::FLOPPY_DISK));
    let _ = render(&mut app, vec![egui::Event::Key {
        key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
    }]);
    let _ = render(&mut app, vec![]);
    assert!(app.dialog.is_none());
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.settings.offline_tasks.len(), 1);
    let saved = app.settings.offline_tasks[0].clone();
    assert_eq!(saved.draft.prompt, "Offline vorbereiten");
    assert_eq!(saved.draft.files, vec![file]);
    app.edit_offline_task(saved.id);
    let Some(Dialog::Task(task)) = &mut app.dialog else { panic!("Expected local task editor") };
    task.draft.prompt = "Überarbeitung bleibt erhalten".into();
    app.dialog.take().unwrap().persist_drafts(&mut app);
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    app.online = true;
    app.sync_offline_tasks(false);
    assert!(app.settings.pending.is_empty(), "Unfinished edits must not be uploaded");
    app.edit_offline_task(saved.id);
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if task.draft.prompt == "Überarbeitung bleibt erhalten"));
}

#[test]
fn offline_tasks_sync_only_to_their_factory_as_drafts_and_retry_the_same_request() {
    use crate::backend::{Event, Failure};
    let mut app = fixture();
    let snapshot = app.snapshot.clone().unwrap();
    app.online = false;
    let Dialog::Task(mut task) = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None) else { unreachable!() };
    task.draft.prompt = "Dauerhafte Offline-Aufgabe".into();
    task.draft.files.push(PromptFile::from_bytes("anhang.txt".into(), b"keep me").unwrap());
    let id = app.save_offline_task(None, task.draft.clone()).unwrap();
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    let server = app.server.clone();
    app.server = "http://another-factory:7432".into();
    app.online = true;
    app.sync_offline_tasks(false);
    assert!(app.settings.pending.is_empty());
    app.server = server;
    app.online = false;
    app.backend.emit_for_test(Event::Snapshot(Ok((*snapshot).clone())));
    app.receive();
    assert_eq!(app.settings.pending.len(), 1);
    let pending = app.settings.pending[0].clone();
    assert_eq!(pending.body["submission"]["draft"], true);
    assert_eq!(pending.body["submission"]["task"]["request_id"], json!(id));
    assert_eq!(pending.body["submission"]["files"], json!(task.draft.files));
    let mut another = Dialog::task(app.server.clone(), task.draft.project, None);
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| { another.show(ctx, &mut app); });
    assert!(matches!(&another, Dialog::Task(editor) if editor.request.is_none()),
        "An offline upload must not lock an unrelated new-task editor");
    // The durable journal can be written just before the sync reference.
    // Recover that crash boundary without creating another submission.
    app.settings.offline_tasks[0].sync_request = None;
    app.settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    app.sync_offline_tasks(false);
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.offline_tasks[0].sync_request, Some(pending.id));
    app.backend.emit_for_test(Event::Request(pending.id, Err(Failure { message: "HTTP technical diagnostic".into(), uncertain: true })));
    app.receive();
    assert_eq!(app.settings.offline_tasks.len(), 1);
    assert_eq!(app.settings.pending.len(), 1);
    app.sync_offline_tasks(true);
    assert_eq!(app.settings.pending[0].body, pending.body);
    assert_eq!(app.settings.offline_tasks[0].sync_request, Some(pending.id));
    // Even a nominal 200 must not remove data unless it confirms the draft.
    app.backend.emit_for_test(Event::Request(pending.id, Ok(json!({"unexpected": true}))));
    app.receive();
    assert_eq!(app.settings.offline_tasks.len(), 1);
    assert_eq!(app.settings.pending.len(), 1);
    let mut ticket = snapshot.tickets[0].clone();
    ticket.id = TicketId::new();
    ticket.draft = true;
    ticket.status = TicketState::Draft;
    ticket.prompt = Some(task.draft.prompt);
    ticket.images = task.draft.images;
    ticket.files = task.draft.files;
    app.backend.emit_for_test(Event::Request(pending.id, Ok(json!(ticket))));
    app.receive();
    assert!(app.settings.offline_tasks.is_empty());
    assert!(app.settings.pending.is_empty());
    assert!(app.snapshot.as_ref().unwrap().tickets.iter().any(|t| t.id == ticket.id && t.draft));
}

#[test]
fn offline_tasks_keep_missing_projects_and_definite_rejections_locally() {
    use crate::backend::{Event, Failure};
    let mut app = fixture();
    let Dialog::Task(mut task) = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None) else { unreachable!() };
    task.draft.prompt = "Bleibt lokal".into();
    let id = app.save_offline_task(None, task.draft.clone()).unwrap();
    let projects = app.snapshot.as_ref().unwrap().projects.clone();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.clear();
    app.sync_offline_tasks(false);
    assert!(app.settings.pending.is_empty());
    assert!(app.settings.offline_tasks[0].sync_error.is_some());
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects = projects;
    app.settings.offline_tasks[0].sync_error = None;
    app.sync_offline_tasks(false);
    let request = app.settings.pending[0].id;
    app.backend.emit_for_test(Event::Request(request, Err(Failure { message: "Forbidden HTTP details".into(), uncertain: false })));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.settings.offline_tasks[0].id, id);
    assert!(app.settings.offline_tasks[0].sync_request.is_none());
    assert!(app.settings.offline_tasks[0].sync_error.is_some());
    app.sync_offline_tasks(false);
    assert!(app.settings.pending.is_empty(), "Definite rejections must not loop");
    assert!(app.action_errors.iter().any(|(_, e)| e.contains("Forbidden HTTP details")));
    assert!(!app.notices.iter().any(|toast| toast.0.contains("Forbidden HTTP")));
}

#[test]
fn native_image_drop_and_clipboard_target_work_in_an_open_session() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).manual_sessions.push(root);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    for _ in 0..3 { let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx)); }
    let target = app.clipboard_image_target().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("session.png");
    image::RgbaImage::new(2, 2).save(&image).unwrap();
    let _ = ctx.run(egui::RawInput {
        dropped_files: vec![egui::DroppedFile { path: Some(image), ..Default::default() }],
        ..Default::default()
    }, |ctx| app.handle_file_drop(ctx));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while app.session_prompts[&root].draft.images.is_empty() && std::time::Instant::now() < deadline {
        app.receive();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.session_prompts[&root].draft.images.len(), 1);
    assert_eq!(app.session_prompts[&root].draft.images[0].name, "session.png");
    assert_eq!(app.session_prompts[&root].id, target);
    app.dialog = Some(Dialog::ConnectionInfo);
    assert_eq!(app.clipboard_image_target(), None, "Do not paste into a session behind another modal");
    app.dialog = None;
    let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx));
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_eq!(restored.draft.images.len(), 1);
}

#[test]
fn toasts_use_pill_colors_and_the_originating_project_logo() {
    use crate::app::{ToastKind, AMBER, BLUE, GREEN, PURPLE, RED};
    fn has_stroke(shape: &egui::Shape, color: egui::Color32) -> bool {
        match shape {
            egui::Shape::Rect(rect) => rect.stroke.color == color,
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| has_stroke(shape, color)),
            _ => false,
        }
    }
    let mut app = fixture();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(128, 128).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let logo = ProjectLogo::from_png(png.get_ref()).unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut other_project = snapshot.projects[0].clone();
    other_project.id = ProjectId::new();
    other_project.logo = Some(logo.clone());
    let project = other_project.id;
    snapshot.projects.push(other_project);
    let ctx = app.backend.context().clone();
    for (index, (title, kind, color)) in [
        ("Hinweis", ToastKind::Info, BLUE),
        ("Antwort erforderlich", ToastKind::Action, PURPLE),
        ("Warnung", ToastKind::Warning, AMBER),
        ("Aufgabe abgeschlossen", ToastKind::Success, GREEN),
        ("Aufgabe fehlgeschlagen", ToastKind::Error, RED),
    ].into_iter().enumerate() {
        app.notices.clear();
        app.project_notice(kind, Some(project), title);
        assert_eq!(app.notices[0].2, kind);
        assert_eq!(app.notices[0].3.as_ref().and_then(|(logo, _)| logo.as_ref()), Some(&logo));
        let time = (index * 2) as f64;
        let _ = ctx.run(egui::RawInput { time: Some(time), ..Default::default() }, |ctx| app.draw_toasts(ctx));
        let output = ctx.run(egui::RawInput { time: Some(time + 1.0), ..Default::default() }, |ctx| app.draw_toasts(ctx));
        assert!(output.shapes.iter().any(|shape| has_stroke(&shape.shape, color)), "{kind:?}: missing status color");
    }
    app.notices.clear();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.last_mut().unwrap().logo = None;
    app.project_notice(ToastKind::Info, Some(project), "Without uploaded logo");
    let (_, name) = app.notices[0].3.as_ref().unwrap();
    let initial = name.trim().chars().next().unwrap().to_uppercase().collect::<String>();
    let _ = ctx.run(egui::RawInput { time: Some(12.0), ..Default::default() }, |ctx| app.draw_toasts(ctx));
    let output = ctx.run(egui::RawInput { time: Some(13.0), ..Default::default() }, |ctx| app.draw_toasts(ctx));
    let mut text = vec![];
    for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.contains(&initial));
    app.notice("Global notice");
    assert!(app.notices.last().unwrap().3.is_none());
}

#[test]
fn pending_delivery_does_not_repeat_question_toasts_and_recovery_opens_in_intent_tab() {
    use crate::app::ToastKind;
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let (ticket, command, question) = {
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.tickets[0].status=TicketState::HandoffBlocked;
        let ticket = snapshot.tickets[0].id;
        let command = snapshot.commands[0].id;
        snapshot.questions[0].orchestration_note = QUESTION_AUTOMATION_PENDING.into();
        snapshot.questions[1].state = QuestionState::AnswerQueued;
        snapshot.intent_problems = vec![
            IntentProblem { ticket_id: ticket, command_id: command, reason: "Entscheidung zur Zielversion erforderlich".into(), solution: Some(IntentSolution::ContinueSession), mcp: None },
            IntentProblem { ticket_id: ticket, command_id: CommandId::new(), reason: "Alter Lauf".into(), solution: None, mcp: None },
        ];
        (ticket, command, snapshot.questions[0].id)
    };
    let snapshot = app.snapshot.as_ref().unwrap();
    assert_eq!(active_intent_problems(snapshot, project).count(), 1);
    let event = |id, kind: &str, question_id| Notification {
        id, kind: kind.into(), title: "Test".into(), project_id: Some(project), command_id: Some(command),
        question_id, ticket_id: Some(ticket), created_unix_ms: 0, read: false,
    };
    let problem = event(3, INTENT_ATTENTION_EVENT, None);
    assert!(matches!(app.notification_target(&problem), Some(Target::IntentProblem(p, t)) if p == project && t == ticket));
    let entries = vec![problem, event(2, "question.created", Some(question)), event(1, "command.updated", None)];
    app.notifications_initialized = true;
    for _ in 0..2 {
        app.backend.emit_for_test(crate::backend::Event::Notifications(
            Ok(NotificationPage { entries: entries.clone(), unread: 3, next_before: None }), false));
        app.receive();
    }
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].2, ToastKind::Action);
    let ctx = app.backend.context().clone();
    app.navigate(Target::IntentProblem(project, ticket));
    let active = &app.tabs[app.active_tab - 1];
    assert_eq!(active.intent, Some(ticket));
    assert_eq!(active.phase_log, Some("intent"));
    assert!(app.dialog.is_none(), "Opening the Intent must not open a recovery dialog");
    let output = ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let mut labels = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut labels);
    }
    assert_eq!(app.tabs[app.active_tab - 1].phase_log, Some("intent"));
    assert!(labels.iter().any(|label| label.contains("Entscheidung zur Zielversion erforderlich")));
    assert!(labels.iter().any(|label| label == crate::tr!("Lösung annehmen")),
        "The recovery action must be visible in the Intent tab without opening the header menu");
    assert!(!labels.iter().any(|label| label.contains("Alter Lauf")));
    let _ = ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect: egui::Rect = ctx.data(|data| data.get_temp(egui::Id::new(("test-intent-recovery-accept", ticket)))).unwrap();
    let _ = ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events: click_events(rect.center()), ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    assert!(app.dialog.is_some());
    assert!(app.settings.pending.is_empty(), "Opening the confirmation must not submit the solution");
    let draw_dialog = |app: &mut App, events| {
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            events, ..Default::default()
        }, |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
    };
    for _ in 0..3 { draw_dialog(&mut app, vec![]); }
    let confirm: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-inbox-solution-confirm"))).unwrap();
    draw_dialog(&mut app, click_events(confirm.center()));
    assert_eq!(app.settings.pending.len(), 1);
    let pending = &app.settings.pending[0];
    assert_eq!(pending.path, format!("/v1/tasks/{ticket}/accept-solution"));
    assert_eq!(pending.body["previous_command"], json!(command));
    assert!(pending.body.get("solution").is_none(), "The server selects the recorded action");
}

#[test]
fn accepted_attachments_return_keyboard_focus_to_the_intent_and_session_prompts() {
    use crate::backend::{Event, InputAttachment};

    for session in [false, true] {
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
        let project = app.settings.project.unwrap();
        let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).manual_sessions.push(root);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        if session { app.open_session(project, root); } else { app.new_task(); }
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
                events, ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
        };
        for _ in 0..4 { draw(&mut app, vec![]); }
        let target = app.clipboard_image_target().unwrap();
        let editor_id = || ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
        let original_id = editor_id();

        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let image = PromptImage::from_bytes("screenshot.png".into(), png.get_ref()).unwrap();
        let file = PromptFile::from_bytes("notes.txt".into(), b"Anhang").unwrap();
        for (attachment, text) in [(InputAttachment::Image(image), "a"), (InputAttachment::File(file), "b")] {
            ctx.memory_mut(|m| m.surrender_focus(original_id));
            app.backend.emit_for_test(Event::Attachment(target, Ok(attachment)));
            app.receive();
            draw(&mut app, vec![]);
            assert_eq!(editor_id(), original_id, "Attachments must not change the editor ID");
            assert!(ctx.memory(|m| m.has_focus(original_id)), "The prompt must regain focus without a click");
            draw(&mut app, vec![egui::Event::Text(text.into())]);
        }
        let draft = if session { &app.session_prompts[&root].draft } else {
            let Some(Dialog::Task(task)) = &app.dialog else { unreachable!() };
            &task.draft
        };
        assert_eq!(draft.prompt, "ab");
        assert_eq!((draft.images.len(), draft.files.len()), (1, 1));
    }
}

#[test]
fn question_answer_receipt_updates_intent_status_before_the_next_snapshot() {
    let mut app = fixture();
    let mut original = app.snapshot.as_deref().unwrap().clone();
    original.questions.truncate(1);
    original.tickets[0].status = TicketState::ImplementationNeedsReply;
    let mut answer = original.questions[0].clone();
    app.snapshot = Some(Arc::new(original.clone()));
    let status = |app: &App| {
        let s = app.snapshot.as_ref().unwrap();
        task_status(s, &s.tickets[0])
    };
    assert_eq!(status(&app), TicketState::ImplementationNeedsReply.label_de());
    let request_id = RequestId::new();
    let id = app.write(
        crate::tr!("Frage beantworten"), "POST", format!("/v1/questions/{}/answer", answer.id),
        json!({"request_id":request_id,"answer":{}}),
    );
    answer.answer_request = Some(request_id);
    answer.answer = Some(json!({}));
    answer.state = QuestionState::AnswerQueued;
    answer.update_seq.0 += 1;
    app.backend.emit_for_test(crate::backend::Event::Request(id, Ok(json!(answer))));
    app.receive();
    assert_eq!(status(&app), TicketState::ImplementationNeedsReply.label_de());

    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(original.clone())));
    app.receive();
    assert_eq!(status(&app), TicketState::ImplementationNeedsReply.label_de());
    answer.state = QuestionState::Answered;
    answer.update_seq.0 += 1;
    original.questions[0] = answer;
    original.tickets[0].status = TicketState::InProgress;
    original.event_cursor += 1;
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(original.clone())));
    app.receive();
    assert_eq!(status(&app), TicketState::InProgress.label_de());

    original.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Unknown;
    original.tickets[0].status = TicketState::ImplementationWaitingRunner;
    original.event_cursor += 1;
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(original)));
    app.receive();
    assert_eq!(status(&app), TicketState::ImplementationWaitingRunner.label_de());
}

#[test]
fn discussion_status_shows_when_the_current_turn_needs_a_reply() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.truncate(1);
    s.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
    let spec = s.commands[0].agent_spec.as_mut().unwrap();
    spec.discussion = true;
    spec.read_only = true;

    let assert_status = |s: &Snapshot, label| {
        assert_eq!(task_display_status(s, &s.tickets[0]), label);
        assert_eq!(crate::overview::intent_status_label(s, &s.tickets[0]), label);
        assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    };
    let input = crate::model::intent_status_label(TicketState::DiscussionNeedsReply);
    let running = TicketState::DiscussionRunning.label_de();
    assert_eq!(crate::views::pill_status_color(input), crate::app::PURPLE);
    assert_eq!(visible_routing_note(&s.tickets[0]), None);

    let question = s.questions.pop().unwrap();
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running); // WaitingInput can arrive before the question.
    assert!(!command_waits_for_answer(s, &s.commands[0]));
    s.questions.push(question);
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert!(visible_question(&s.questions[0]));
    assert_status(s, input);
    s.questions[0].orchestration_note = QUESTION_AUTOMATION_PENDING.into();
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert!(!visible_question(&s.questions[0]));
    assert_status(s, running);
    s.questions[0].orchestration_note.clear();
    s.questions[0].state = QuestionState::Rejected;
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert_status(s, input);
    s.questions[0].state = QuestionState::AnswerQueued;
    assert_status(s, input);
    s.questions[0].state = QuestionState::Unknown;
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running); // No saved answer means there is no delivery to confirm.
    s.questions[0].answer = Some(json!({"value":"saved"}));
    s.tickets[0].status = TicketState::DiscussionWaitingRunner;
    assert_status(s, TicketState::DiscussionWaitingRunner.label_de());
    let mut open = s.questions[0].clone();
    open.id = QuestionId::new();
    open.state = QuestionState::Pending;
    open.answer = None;
    s.questions.push(open);
    s.tickets[0].status = TicketState::DiscussionNeedsReply;
    assert_status(s, input);
    s.questions.pop();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].status = TicketState::DiscussionRunning;
    assert_status(s, running);
    s.runners[0].connection = ConnectionState::Unreachable;
    assert_status(s, crate::tr!("Wartet auf Runner"));
    assert_eq!(s.tickets[0].status, TicketState::DiscussionRunning,
        "the live Runner blocker changes presentation, not the canonical Intent state");
    assert!(intent_status_description(s, &s.tickets[0]).contains("Test-Runner"));
    s.runners[0].connection = ConnectionState::Online;
    assert_status(s, running);
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    s.tickets[0].status = TicketState::DiscussionNeedsDecision;
    assert_status(s, crate::model::intent_status_label(TicketState::DiscussionNeedsDecision));
    assert!(!command_waits_for_answer(s, &s.commands[0]));

    // Answering an earlier Form does not approve the current proposal.
    let mut previous_question = s.questions.pop().unwrap();
    previous_question.state = QuestionState::Answered;
    s.questions.push(previous_question.clone());
    assert_status(s, crate::model::intent_status_label(TicketState::DiscussionNeedsDecision));
    s.questions.clear();

    previous_question.state = QuestionState::Pending;
    s.questions.push(previous_question);
    let mut follow_up = s.commands[0].clone();
    follow_up.id = CommandId::new();
    follow_up.state = CommandState::Pending;
    follow_up.agent_progress = None;
    s.tickets[0].execution_command = Some(follow_up.id);
    s.tickets[0].status = TicketState::DiscussionQueued;
    s.commands.push(follow_up);
    assert_status(s, TicketState::DiscussionQueued.label_de());
    s.tickets[0].execution_command = None;
    s.tickets[0].status = TicketState::Backlog;
    assert_status(s, crate::tr!("Eingereiht"));
    s.tickets[0].execution_command = Some(s.commands[0].id);
    s.tickets[0].status = TicketState::Done;
    assert_eq!(task_display_status(s, &s.tickets[0]), crate::tr!("Abgeschlossen"));
}

#[test]
fn new_intent_sdl_shift_enter_inserts_newline_and_enter_queues_the_full_prompt() {
    use sdl3::keyboard::{Keycode, Mod};
    let mut app = fixture();
    app.online = true;
    app.new_task();
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| {
        app.draw_shell(ctx);
        if let Some(mut dialog) = app.dialog.take() {
            if !dialog.show(ctx, app) { app.dialog = Some(dialog); }
        }
    });
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let target = app.clipboard_image_target().unwrap();
    let prompt = format!("{}Letzte Anforderung.", "Details: ä, ö, ü.\n".repeat(3_000));
    let _ = render(&mut app, crate::native::clipboard_text_events(target, prompt.clone()));
    let enter = |mods, repeat| crate::native::enter_key_events(Keycode::Return, mods, repeat);
    let _ = render(&mut app, enter(Mod::LSHIFTMOD, false));
    let prompt = format!("{prompt}\n");
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if task.draft.prompt == prompt));
    let _ = render(&mut app, enter(Mod::NOMOD, true));
    assert!(app.settings.pending.is_empty(), "Shift+Enter and orphaned auto-repeat must not submit");
    let _ = render(&mut app, enter(Mod::NOMOD, false));
    let [request] = app.settings.pending.as_slice() else { panic!("Expected one queued intent") };
    let body = match request.path.as_str() {
        "/v1/tasks/submit" => &request.body,
        "/v1/tasks/submit-with-model" => &request.body["submission"],
        path => panic!("Unexpected intent endpoint {path}"),
    };
    assert_eq!(body["task"]["prompt"].as_str(), Some(prompt.as_str()));
    assert_eq!(body["draft"], false);
}

fn manual_command_receipt(previous: &RunnerCommand, prompt: &str) -> RunnerCommand {
    let mut command = previous.clone();
    command.id = CommandId::new();
    command.created_unix_ms = previous.created_unix_ms + 1;
    command.state = CommandState::Pending;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.manual_turn = true;
    spec.continuation = Some(SessionContinuation { root_command_id: previous.session_root(), previous_command_id: previous.id });
    spec.prompt = prompt.into();
    command
}

#[test]
fn intent_never_offers_user_takeover_or_handoff() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(MANUAL_SESSION_CAPABILITY.into());
    snapshot.questions.clear();
    let cmd = &mut snapshot.commands[0];
    let root = cmd.id;
    cmd.state = CommandState::Accepted;
    cmd.agent_spec.as_mut().unwrap().defer_publication = true;
    snapshot.tickets[0].execution_command = Some(root);
    snapshot.tickets[0].status = TicketState::InProgress;
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let action_id = egui::Id::new(("test-manual-session-action", root));
    let draw = |app: &mut App, events| {
        let _ = ctx.run(egui::RawInput {
            events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 750.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
    };
    let action = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(action_id));
    let open_menu = |app: &mut App| {
        let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        draw(app, click_events(button.center()));
        draw(app, vec![]);
    };
    for _ in 0..3 { draw(&mut app, vec![]); }
    assert!(app.session_prompts.contains_key(&root), "Factory turns keep the composer visible");
    open_menu(&mut app);
    assert!(action().is_none());
    assert!(app.settings.pending.is_empty());

    let cmd = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0];
    cmd.state = CommandState::Succeeded;
    let mut agent = cmd.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nWorktree snapshot ready.");
    cmd.result = Some(CommandOutput::Agent { agent });
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ManualHeld;
    for _ in 0..3 { draw(&mut app, vec![]); }
    assert!(app.session_prompts.contains_key(&root));
    assert!(action().is_none(), "Even a legacy ManualHeld snapshot must not reintroduce manual mode");
    assert!(app.settings.pending.is_empty());
    assert!(!app.snapshot.as_ref().unwrap().manual_sessions.contains(&root));
}

#[test]
fn factory_session_prompt_stays_visible_when_takeover_is_unavailable() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for (status, read_only) in [
            (TicketState::Validating, false), (TicketState::ReworkQueued, false),
            (TicketState::Done, false), (TicketState::Validating, true),
        ] {
            let mut app = fixture();
            app.online = true;
            let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
            s.server_capabilities.push(SESSION_CHAT_CAPABILITY.into());
            s.questions.clear();
            s.commands[0].state = CommandState::Succeeded;
            s.commands[0].agent_spec.as_mut().unwrap().read_only = read_only;
            if read_only {
                s.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
            }
            s.commands[0].agent_spec.as_mut().unwrap().defer_publication = false;
            s.commands[0].workspace_spec = None;
            let root = s.commands[0].id;
            let project = s.tickets[0].project_id;
            s.tickets[0].execution_command = Some(root);
            s.tickets[0].status = status;
            assert!(!can_take_over_session(s, project, root));
            app.open_session(project, root);
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| {
                ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events, ..Default::default()
                }, |ctx| app.draw_shell(ctx))
            };
            for _ in 0..3 { let _ = draw(&mut app, vec![]); }
            if read_only {
                // Factory agents use the informational footer, not a disabled
                // implementer composer that suggests they can be steered.
                assert!(!app.session_prompts.contains_key(&root));
                assert!(ctx.data(|d| d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-session-prompt-submit", root)))).is_none());
                assert!(app.settings.pending.is_empty());
                continue;
            }
            app.session_prompts.get_mut(&root).expect("A blocked session must retain its prompt editor")
                .draft.prompt = "Mein Entwurf bleibt erreichbar.".into();
            let _ = draw(&mut app, vec![]);
            let panel = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-session-prompt-panel", root)))).unwrap();
            let submit = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
            assert!(panel.height() > 80.0 && panel.bottom() <= size.y);
            assert!(panel.contains_rect(submit));
            assert!(!ctx.data(|d| d.get_temp::<bool>(
                egui::Id::new(("test-session-prompt-enabled", root)))).unwrap());
            let editor = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-prompt"))).unwrap();
            let _ = draw(&mut app, click_events(editor.center()));
            let _ = draw(&mut app, vec![egui::Event::Text(" Weiter bearbeiten.".into())]);
            let _ = draw(&mut app, click_events(submit.center()));
            assert!(app.settings.pending.is_empty(), "Visibility must not bypass send authorization");
            assert_eq!(app.session_prompts[&root].draft.prompt, "Mein Entwurf bleibt erreichbar. Weiter bearbeiten.",
                "A phase lock disables sending, not editing the draft");
        }
    }
}

#[test]
fn review_blocked_continuation_keeps_chat_without_loading_the_root() {
    for (size, state, language) in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)]
        .into_iter().flat_map(|size| [TicketState::ValidationBlocked, TicketState::ValidationExhausted]
            .into_iter().flat_map(move |state| [crate::i18n::Language::German, crate::i18n::Language::English]
                .into_iter().map(move |language| (size, state, language))))
    {
        let mut app = fixture();
        crate::i18n::set_language(language);
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([MANUAL_SESSION_CAPABILITY.into(), SESSION_CHAT_CAPABILITY.into()]);
        s.questions.clear();
        let current = &mut s.commands[0];
        let root = CommandId::new();
        current.state = CommandState::Succeeded;
        let spec = current.agent_spec.as_mut().unwrap();
        spec.defer_publication = true;
        spec.continuation = Some(SessionContinuation {
            root_command_id: root, previous_command_id: root,
        });
        let current = current.clone();
        s.tickets[0].execution_command = Some(current.id);
        s.tickets[0].status = state;
        s.tickets[0].routing_note = "Reviewer meldet nach drei Nacharbeiten weiterhin ein konkretes Problem.".into();
        s.session_closures.push(SessionClosure {
            request_id: RequestId::new(),
            root_command_id: root,
            last_command_id: current.id,
            session_id: current.session_id(),
            reason: "The session succeeded and recorded the agreed companion behavior.".into(),
            closed_unix_ms: current.created_unix_ms + 1,
        });
        let project = app.settings.project.unwrap();
        assert!(can_take_over_session(s, project, root));
        s.session_closures.last_mut().unwrap().reason = DISCARDED_SESSION_REASON.into();
        assert!(!can_take_over_session(s, project, root), "Discarded sessions stay protected");
        s.session_closures.last_mut().unwrap().reason = "The session succeeded.".into();
        app.open_session(project, root);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| app.draw_shell(ctx))
        };
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        app.session_prompts.get_mut(&root).expect("Blocked review must not hide chat")
            .draft.prompt = "Weiter mit dem Interview.".into();
        let _ = draw(&mut app, vec![]);
        let submit = ctx.data(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        assert!(ctx.data(|d| d.get_temp::<bool>(
            egui::Id::new(("test-session-prompt-enabled", root)))).unwrap());
        let _ = draw(&mut app, click_events(submit.center()));
        let [request] = app.settings.pending.as_slice() else { panic!("Expected one chat prompt"); };
        assert_eq!(request.path, format!("/v1/commands/{root}/manual-prompt"));
        assert_eq!(request.body["prompt"], "Weiter mit dem Interview.");
        assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].status, state,
            "Sending chat must not invent ManualHeld before the API receipt");
    }
    crate::i18n::set_language(crate::i18n::Language::German);
}

#[test]
fn completed_factory_session_does_not_require_a_user_handoff() {
    for (state, ready) in [(TicketState::InProgress, true), (TicketState::ValidationExhausted, true),
        (TicketState::ValidationBlocked, true), (TicketState::Validating, false)] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([MANUAL_SESSION_CAPABILITY.into(), SESSION_CHAT_CAPABILITY.into()]);
        s.questions.clear();
        s.manual_sessions.clear();
        let command = &mut s.commands[0];
        command.state = CommandState::Succeeded;
        command.agent_spec.as_mut().unwrap().defer_publication = true;
        let mut agent = command.agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot saved");
        command.result = Some(CommandOutput::Agent { agent });
        let root = command.id;
        s.tickets[0].execution_command = Some(root);
        s.tickets[0].status = state;
        assert_eq!(can_offer_handoff(s, root), ready);
        app.open_session(app.settings.project.unwrap(), root);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 760.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let action = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-manual-session-action", root))));
        assert!(action.is_none(), "Automatic implementation has no user takeover or handoff action");
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn sending_followup_keeps_automatic_ownership_and_the_prompt_box_position() {
    for (from_intent, size) in [(true, egui::vec2(820.0, 560.0)), (false, egui::vec2(1360.0, 900.0))] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        // Exercise the deferred manual-prompt fallback and its receipt, not the native queue.
        s.server_capabilities.extend([MANUAL_SESSION_CAPABILITY.into(), SESSION_CHAT_CAPABILITY.into()]);
        s.questions.clear();
        let first = &mut s.commands[0];
        first.state = CommandState::Accepted;
        first.agent_spec.as_mut().unwrap().defer_publication = true;
        first.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        let first = first.clone();
        let root = first.id;
        s.tickets[0].execution_command = Some(root);
        s.tickets[0].status = TicketState::InProgress;
        let ticket = s.tickets[0].id;
        if from_intent { app.view_intent(ticket); } else { app.open_session(app.settings.project.unwrap(), root); }

        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let output = ctx.run(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default() }, |ctx| app.draw_shell(ctx));
            let mut text = Vec::new();
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let submit = || ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        let enabled = || ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))).unwrap();
        let geometry = || ctx.data(|d| (
            d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root))).unwrap(),
            d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll")).unwrap().1,
        ));
        for _ in 0..3 { draw(&mut app, vec![]); }
        let initial_geometry = geometry();
        assert!(enabled());
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Bitte berücksichtige auch Umlaute.".into();
        draw(&mut app, vec![]);
        assert!(app.settings.pending.is_empty(), "Typing alone must not take over");
        draw(&mut app, click_events(submit().center()));
        let [request] = app.settings.pending.as_slice() else { panic!("Expected one chat request"); };
        assert_eq!(request.path, format!("/v1/commands/{root}/manual-prompt"));
        assert_eq!(request.body["prompt"], "Bitte berücksichtige auch Umlaute.");
        let mut turn = manual_command_receipt(&first, "Bitte berücksichtige auch Umlaute.");
        app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(ManualPromptReceipt {
            command: turn.clone(), waiting_for_previous: true,
        }))));
        app.receive();
        for _ in 0..3 {
            let text = draw(&mut app, vec![]);
            assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")));
            assert_eq!(geometry(), initial_geometry);
        }
        assert!(!enabled(), "Only one chat prompt can wait behind a running turn");
        assert!(!app.snapshot.as_ref().unwrap().manual_sessions.contains(&root));
        assert_eq!(app.submitted_session_prompts(0).len(), 1, "Show the queued prompt exactly once");

        // A follow-up never creates a manual workflow action.
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        draw(&mut app, click_events(more.center()));
        let text = draw(&mut app, vec![]);
        assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")));
        assert_eq!(geometry(), initial_geometry);

        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.deferred_manual_turns.clear();
        s.commands[0].state = CommandState::Succeeded;
        turn.state = CommandState::Succeeded;
        let mut agent = first.agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nWorktree snapshot ready.");
        turn.result = Some(CommandOutput::Agent { agent });
        s.tickets[0].execution_command = Some(turn.id);
        s.tickets[0].status = TicketState::InProgress;
        s.commands.push(turn);
        draw(&mut app, vec![]);
        assert!(enabled());
        // Completion also keeps the workflow automatic.
        draw(&mut app, vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None,
            pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
        let text = draw(&mut app, vec![]);
        assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")));
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Noch eine Änderung.".into();
        draw(&mut app, vec![]);
        let text = draw(&mut app, click_events(submit().center()));
        assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")),
            "Sending the next prompt hides handoff in the same frame");
        let text = draw(&mut app, vec![]);
        assert!(!text.iter().any(|label| label == crate::tr!("An Factory übergeben")),
            "A pending prompt must not offer handoff of the previous result");
        let request = app.settings.pending[0].id;
        app.backend.emit_for_test(crate::backend::Event::Request(request, Err(crate::backend::Failure {
            message: "Prompt rejected".into(), uncertain: false,
        })));
        app.receive();
        draw(&mut app, vec![]);
        assert!(app.settings.pending.is_empty());
        assert_eq!(app.session_prompts[&root].draft.prompt, "Noch eine Änderung.");
    }
}

#[test]
fn discussion_decision_footer_has_secondary_exits_without_replacing_send() {
    use crate::i18n::{set_language,Language};
    for language in [Language::German,Language::English] {
        set_language(language);
        for size in [egui::vec2(820.0,560.0),egui::vec2(1360.0,900.0)] {
            for implement in [true,false] {
                let mut app=fixture();
                set_language(language);
                let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
                s.server_capabilities.extend([DISCUSSION_CAPABILITY.into(),MANUAL_SESSION_CAPABILITY.into()]);
                s.questions.clear();
                let root=s.commands[0].id;
                let command=&mut s.commands[0];
                command.state=CommandState::Succeeded;
                command.agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
                // A question mark in prose cannot revoke a typed decision.
                command.agent_progress.as_mut().unwrap().summary="The agreed requirements are complete. Ready?".into();
                command.agent_spec.as_mut().unwrap().discussion=true;
                s.manual_sessions.push(root);
                s.tickets[0].execution_command=Some(root);
                s.tickets[0].status=TicketState::DiscussionNeedsDecision;
                s.tickets[0].routing_note=DISCUSSION_OPEN_NOTE.into();
                let ticket=s.tickets[0].id;
                app.view_intent(ticket);
                let ctx=app.backend.context().clone();
                let draw=|app:&mut App,events|ctx.run(egui::RawInput {
                    events,screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                    ..Default::default()
                },|ctx|app.draw_shell(ctx));
                for _ in 0..3 {let _=draw(&mut app,vec![]);}
                let output=draw(&mut app,vec![]);
                let control=|action|ctx.data(|d|d.get_temp::<(egui::Rect,bool)>(
                    egui::Id::new(("test-discussion-footer-action",root,action)))).unwrap();
                let submit=ctx.data(|d|d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-session-prompt-submit",root)))).unwrap();
                let panel=ctx.data(|d|d.get_temp::<egui::Rect>(
                    egui::Id::new(("test-session-prompt-panel",root)))).unwrap();
                let (apply,close)=(control(true),control(false));
                assert!(apply.1 && close.1);
                for rect in [apply.0,close.0,submit] {assert!(panel.contains_rect(rect));}
                assert!(apply.0.right()<close.0.left() && close.0.right()<submit.left());
                assert!(apply.0.y_range().intersects(submit.y_range()) && close.0.y_range().intersects(submit.y_range()));
                for (rect,primary) in [(apply.0,false),(close.0,false),(submit,true)] {
                    let accented=output.shapes.iter().any(|shape|matches!(&shape.shape,
                        egui::Shape::Rect(r) if r.fill==crate::app::BLUE.gamma_multiply(0.7)
                            && r.rect.expand(1.0).contains_rect(rect)));
                    assert_eq!(accented,primary,"Only Send is the primary action");
                }
                assert!(app.settings.pending.is_empty(),"A completed discussion never approves itself");
                let _=draw(&mut app,click_events(control(implement).0.center()));
                let [request]=app.settings.pending.as_slice() else {panic!("Expected one explicit decision")};
                assert_eq!(request.path,format!("/v1/tasks/{ticket}/discussion"));
                assert_eq!(request.body["action"],if implement {"implement"} else {"close"});
                let _=draw(&mut app,vec![]);
                assert!(!control(true).1 && !control(false).1);
                assert!(!ctx.data(|d|d.get_temp::<bool>(
                    egui::Id::new(("test-session-prompt-enabled",root)))).unwrap());
                let _=draw(&mut app,click_events(control(implement).0.center()));
                assert_eq!(app.settings.pending.len(),1,"No duplicate decision while pending");
            }
        }
    }
    set_language(Language::German);
}

#[test]
fn discussion_footer_exits_require_a_finished_turn_without_questions_and_preserve_drafts() {
    for case in ["running","native-question","plain-question","unknown","empty-summary","draft"] {
        let mut app=fixture();
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.extend([DISCUSSION_CAPABILITY.into(),MANUAL_SESSION_CAPABILITY.into()]);
        if case!="native-question" {s.questions.clear();}
        let root=s.commands[0].id;
        let c=&mut s.commands[0];
        c.state=CommandState::Succeeded;
        c.agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
        c.agent_progress.as_mut().unwrap().summary="Requirements agreed.".into();
        c.agent_spec.as_mut().unwrap().discussion=true;
        match case {
            "running"=>{c.state=CommandState::Accepted;c.agent_progress.as_mut().unwrap().phase=AgentPhase::Running;},
            "unknown"=>{c.state=CommandState::Accepted;c.agent_progress.as_mut().unwrap().phase=AgentPhase::Unknown;},
            "plain-question"=>c.agent_progress.as_mut().unwrap().summary="Welche Variante möchtest du?".into(),
            "empty-summary"=>c.agent_progress.as_mut().unwrap().summary.clear(),
            _=>{},
        }
        s.manual_sessions.push(root);
        s.tickets[0].execution_command=Some(root);
        s.tickets[0].routing_note=DISCUSSION_OPEN_NOTE.into();
        s.tickets[0].status = match case {
            "draft" => TicketState::DiscussionNeedsDecision,
            "running" => TicketState::DiscussionRunning,
            "unknown" | "empty-summary" => TicketState::DiscussionWaitingRunner,
            _ => TicketState::DiscussionNeedsReply,
        };
        let ticket=s.tickets[0].id;
        app.view_intent(ticket);
        let ctx=app.backend.context().clone();
        let draw=|app:&mut App,events|ctx.run(egui::RawInput {
            events,screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(820.0,560.0))),
            ..Default::default()
        },|ctx|app.draw_shell(ctx));
        for _ in 0..3 {let _=draw(&mut app,vec![]);}
        if case=="draft" {app.session_prompts.get_mut(&root).unwrap().draft.prompt="Noch nicht gesendeter Entwurf".into();}
        let output=draw(&mut app,vec![]);
        if case=="draft" {
            for implement in [true,false] {
                let (rect,enabled)=ctx.data(|d|d.get_temp::<(egui::Rect,bool)>(
                    egui::Id::new(("test-discussion-footer-action",root,implement)))).unwrap();
                assert!(!enabled);
                let reason=crate::tr!("Sende deinen Entwurf zuerst oder leere das Eingabefeld.");
                assert_hover_tooltip(&ctx,rect.center(),reason,|events|draw(&mut app,events));
                let _=draw(&mut app,click_events(rect.center()));
                assert!(app.settings.pending.is_empty());
            }
            if case=="draft" {
                assert_eq!(app.session_prompts[&root].draft.prompt,"Noch nicht gesendeter Entwurf");
            }
        } else {
            let mut labels=vec![];
            for shape in output.shapes {shape_text(&shape.shape,&mut labels);}
            assert!(!labels.iter().any(|label|label==crate::tr!("Umsetzen") || label==crate::tr!("Abschließen")),"{case}");
            assert!(app.settings.pending.is_empty());
        }
    }
}

#[test]
fn discussion_footer_offline_actions_explain_the_disabled_state() {
    let app=fixture();
    let ctx=app.backend.context().clone();
    let root=app.snapshot.as_ref().unwrap().commands[0].id;
    let blocked=crate::design::offline(false);
    let draw=|events|ctx.run(egui::RawInput {events,
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(820.0,560.0))),
        ..Default::default()
    },|ctx| {
        egui::CentralPanel::default().show(ctx,|ui| {
            let mut footer=crate::dialogs::SessionPromptFooter::default();
            footer.discussion=Some((root,blocked));
            let (_,submit)=crate::dialogs::session_prompt_bar(ui,root,&mut footer,blocked,|ui|ui.label("Draft"));
            assert!(!submit.enabled());
            assert!(footer.discussion_action.is_none());
            footer.paint(false);
        });
    });
    for _ in 0..3 {let _=draw(vec![]);}
    for implement in [true,false] {
        let (rect,enabled)=ctx.data(|d|d.get_temp::<(egui::Rect,bool)>(
            egui::Id::new(("test-discussion-footer-action",root,implement)))).unwrap();
        assert!(!enabled);
        assert_hover_tooltip(&ctx,rect.center(),blocked.unwrap(),draw);
        let _=draw(click_events(rect.center()));
    }
}

#[test]
fn completed_discussion_needs_a_decision_and_keeps_explicit_menu_actions() {
    for (main, action, size) in [
        (true, "implement", egui::vec2(1360.0, 900.0)),
        (false, "close", egui::vec2(820.0, 560.0)),
    ] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.projects[0].key = "PARITY".into();
        snapshot.server_capabilities.push(DISCUSSION_CAPABILITY.into());
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        snapshot.commands[0].agent_spec.as_mut().unwrap().discussion = true;
        snapshot.commands[0].state = CommandState::Accepted;
        snapshot.manual_sessions.push(root);
        let ticket = &mut snapshot.tickets[0];
        ticket.execution_command = Some(root);
        ticket.status = TicketState::DiscussionRunning;
        ticket.routing_note = DISCUSSION_OPEN_NOTE.into();
        let ticket = ticket.id;
        app.view_intent(ticket);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let control = |main| ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-discussion-action", main)))).unwrap();
        let texts = |output: &egui::FullOutput| {
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let _ = draw(&mut app, vec![]);
        let before_menu = texts(&draw(&mut app, vec![]));
        for label in [crate::tr!("Umsetzung starten"), crate::tr!("Umsetzung einreihen"), crate::tr!("Ohne Umsetzung abschließen")] {
            assert!(!before_menu.iter().any(|text| text == label), "Unexpected {label}");
        }
        assert!(before_menu.iter().any(|text| text == crate::tr!("Diskussion")),
            "The discussion phase remains available above the transcript");
        assert!(!before_menu.iter().any(|text| text.contains(crate::tr!("OpenCode · schreibgeschützt"))));
        assert!(before_menu.iter().any(|label| label == "PARITY"));
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        assert!(!control(true).1 && !control(false).1);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::DiscussionNeedsDecision;
        for _ in 0..2 { let _ = draw(&mut app, vec![]); }
        let completed_turn = draw(&mut app, vec![]);
        let text = texts(&completed_turn);
        assert!(!text.iter().any(|label| label == crate::tr!("Umsetzung starten")));
        assert!(!text.iter().any(|label| label == crate::tr!("Diskussion: Umsetzung einreihen")));
        assert!(text.iter().any(|label| label == crate::model::intent_status_label(TicketState::DiscussionNeedsDecision)));
        let panel = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root)))).unwrap();
        let title = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-title"))).unwrap();
        let pill = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-title-pill"))).unwrap();
        assert!(title.right() < pill.left() && pill.right() < more.left());
        assert!(title.y_range().intersects(more.y_range()));
        assert!(pill.height() < more.height(), "The status pill must not stretch to the height of the header controls: {pill:?}");
        assert!((pill.center().y - title.center().y).abs() <= 1.0, "The status pill must be vertically centered on the title: {pill:?} vs {title:?}");
        assert!(control(true).1 && control(false).1, "Completed discussion must offer both exits");
        {
            let (_, transcript) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
            let submit = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
            let editor = completed_turn.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Vec(shapes) => match shapes.as_slice() {
                    [egui::Shape::Rect(surface), egui::Shape::Rect(accent)]
                        if panel.contains_rect(surface.rect) && accent.rect.width() == 6.0 => Some(surface.rect),
                    _ => None,
                },
                _ => None,
            }).expect("The prompt field must be visible in the tab");
            let (indicator, active) = opencode_indicator(&ctx);
            assert!(!active);
            assert!(panel.contains_rect(submit) && editor.bottom() <= submit.top());
            assert!((editor.right() - submit.right()).abs() <= 1.0, "{editor:?} vs {submit:?}");
            assert!((indicator.left() - editor.left()).abs() <= 1.0 && editor.bottom() <= indicator.top());
            assert!(indicator.y_range().intersects(submit.y_range()));
            assert!(text.iter().any(|label| label == crate::tr!("Senden")));
            assert!(completed_turn.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.fill == crate::app::BLUE.gamma_multiply(0.7)
                    && rect.rect.expand(1.0).contains_rect(submit))));
            let phase = ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-session-role", "Discussion")))).unwrap();
            assert!((transcript.top() - phase.bottom()).abs() <= 1.0,
                "No extra strip between phase tabs and transcript: {transcript:?} vs {phase:?}");
            assert!(completed_turn.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Rect(rect) if rect.fill == egui::Color32::BLACK
                    && rect.rect.expand(1.0).contains_rect(transcript)
                    && rect.rect.expand(1.0).contains_rect(panel))));
        }
        assert_eq!(text.iter().filter(|label| *label == crate::tr!("Umsetzung einreihen")).count(), 1);
        assert_eq!(text.iter().filter(|label| *label == crate::tr!("Ohne Umsetzung abschließen")).count(), 1);
        assert!(!text.iter().any(|label| matches!(label.as_str(), "Diskussion abschließen" | "Close discussion")
            || label.starts_with(crate::tr!("Jetzt implementieren"))));
        let _ = draw(&mut app, click_events(control(main).0.center()));
        let [request] = app.settings.pending.as_slice() else { panic!("Expected one discussion request") };
        assert_eq!(request.path, format!("/v1/tasks/{ticket}/discussion"));
        assert_eq!(request.body["action"], action);
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        assert!(!control(true).1 && !control(false).1);
    }
}

#[test]
fn discussion_options_without_a_native_form_accept_a_reply_not_implementation() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.extend([DISCUSSION_CAPABILITY.into(), MANUAL_SESSION_CAPABILITY.into()]);
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        let command = &mut snapshot.commands[0];
        command.state = CommandState::Succeeded;
        command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        command.agent_progress.as_mut().unwrap().summary =
            "Drei Möglichkeiten. Welche Variante möchtest du?".into();
        let spec = command.agent_spec.as_mut().unwrap();
        spec.discussion = true;
        spec.read_only = true;
        spec.prompt = "Was für Möglichkeiten siehst du?".into();
        spec.user_prompt = Some(spec.prompt.clone());
        snapshot.manual_sessions.push(root);
        snapshot.tickets[0].execution_command = Some(root);
        snapshot.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
        snapshot.tickets[0].status = TicketState::DiscussionNeedsReply;
        let ticket = snapshot.tickets[0].id;
        app.view_intent(ticket);
        app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
            sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: json!({"id":"msg_options","type":"assistant","finish":"stop",
                "text":"Drei Möglichkeiten: beim Scrollen nachladen, serverseitig suchen oder nach Datum filtern. Welche Variante möchtest du?"}),
        })]);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|label| label == crate::model::intent_status_label(TicketState::DiscussionNeedsReply)));
        assert!(!text.iter().any(|label| label == crate::tr!("Umsetzung starten")
            || label == crate::tr!("Diskussion: Umsetzung einreihen")
            || label == crate::tr!("Umsetzen") || label == crate::tr!("Abschließen")));
        assert!(app.settings.pending.is_empty(), "A proposal must not trigger implementation");
        let reply = "Bitte die Vor- und Nachteile der drei Varianten zuerst erklären.";
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = reply.into();
        let _ = draw(&mut app, vec![]);
        let send = ctx.data(|data| data.get_temp::<egui::Rect>(
            egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        let _ = draw(&mut app, click_events(send.center()));
        let [request] = app.settings.pending.as_slice() else { panic!("Expected exactly one discussion reply"); };
        assert_eq!(request.path, format!("/v1/commands/{root}/manual-prompt"));
        assert_eq!(request.body["prompt"], reply);
        assert!(request.body.get("action").is_none());
    }
}

#[test]
fn discussion_implementation_automatically_opens_the_delayed_run_and_renders_its_history() {
    use crate::backend::{ArchiveRead, Event};

    for (size, _wraps) in [(egui::vec2(640.0, 560.0), true), (egui::vec2(1360.0, 900.0), false)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(DISCUSSION_CAPABILITY.into());
        snapshot.questions.clear();
        let discussion = &mut snapshot.commands[0];
        let discussion_root = discussion.id;
        discussion.state = CommandState::Succeeded;
        discussion.agent_spec.as_mut().unwrap().discussion = true;
        snapshot.manual_sessions.push(discussion_root);
        snapshot.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
        snapshot.tickets[0].status = TicketState::DiscussionNeedsDecision;
        let intent_prompt = "Prompt der Umsetzung ".repeat(5).trim_end().to_owned();
        snapshot.tickets[0].prompt = Some(intent_prompt.clone());
        let stale = snapshot.clone();
        let mut receipt = stale.tickets[0].clone();
        let ticket = receipt.id;

        app.view_intent(ticket);
        let discussion_history="Bisherige Diskussion mit allen Fragen und Antworten.";
        app.tabs[0].archives.insert(discussion_root,vec![Arc::new(ArchivedMessage {
            sequence:10,sample_revision:1,captured_unix_ms:1,
            message:json!({"id":"discussion-answer","type":"assistant","text":discussion_history}),
        })]);
        app.tabs[0].initialized.insert(discussion_root);
        app.tabs[0].statuses.insert(discussion_root,ArchiveStatus {session_id:agent_session_id(discussion_root),
            revision:1,captured_unix_ms:1,final_scan_complete:true});
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| {
            ctx.run(egui::RawInput {
                events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| app.update(ctx))
        };
        let draw = |app: &mut App, events| {
            let mut text = vec![];
            for shape in render(app, events).shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let displayed_root = |app: &App| {
            assert!(app.dialog.is_none());
            app.tabs[app.active_tab - 1].root
        };
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, vec![]);
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let (button, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(
            egui::Id::new(("test-discussion-action", true)))).unwrap();
        assert!(enabled);
        let _ = draw(&mut app, click_events(button.center()));
        let request = app.settings.pending[0].id;
        assert_eq!(displayed_root(&app), discussion_root, "Wait for the server to confirm");

        receipt.revision.0 += 1;
        receipt.status = TicketState::ImplementationQueued;
        receipt.execution_command = None;
        receipt.routing_note = IMPLEMENT_DISCUSSION.into();
        app.backend.emit_for_test(Event::Request(request, Ok(json!(receipt))));
        let _ = draw(&mut app, vec![]);
        let waiting_root = displayed_root(&app);
        assert_eq!(waiting_root, discussion_root,"Keep the native discussion while implementation is prepared");
        app.set_page(Page::Overview);
        app.view_intent(ticket);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(displayed_root(&app), waiting_root);
        let waiting = render(&mut app, vec![]);
        let (_prompt, viewport) = waiting.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == discussion_history => Some((text, shape.clip_rect)),
            _ => None,
        }).expect("The existing discussion must remain visible while waiting");
        assert!(!waiting.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text)
            if text.galley.job.text==intent_prompt)),"Do not replace the conversation with the original prompt");
        let (indicator, active) = opencode_indicator(&ctx);
        assert!(active && indicator.top() >= viewport.bottom());
        let submit_id = egui::Id::new(("test-session-prompt-submit", waiting_root));
        let submit = ctx.data(|d| d.get_temp::<egui::Rect>(submit_id)).unwrap();
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", waiting_root)))), Some(false));
        let _ = draw(&mut app, click_events(submit.center()));
        assert!(app.settings.pending.is_empty());

        app.backend.emit_for_test(Event::Snapshot(Ok(stale.clone())));
        let _ = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app), waiting_root, "An old snapshot must not reopen the discussion");

        let mut updated = stale;
        let mut stream = updated.streams[0].clone();
        stream.id = StreamId::new();
        updated.streams[0].ticket_ids.clear();
        updated.streams.push(stream.clone());
        updated.manual_sessions.clear();
        updated.tickets[0] = receipt;
        updated.tickets[0].revision.0 += 1;
        let mut preparation = updated.commands[0].clone();
        preparation.id = CommandId::new();
        preparation.stream_id = stream.id;
        preparation.kind = CommandKind::PrepareWorkspace;
        preparation.agent_spec = None;
        preparation.agent_progress = None;
        updated.tickets[0].execution_command = Some(preparation.id);
        updated.commands.push(preparation);
        app.backend.emit_for_test(Event::Snapshot(Ok(updated.clone())));
        let _ = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app), waiting_root, "Workspace preparation is not an OpenCode run");
        assert!(app.tabs.iter().find(|tab| tab.root == waiting_root).unwrap().loading.is_empty());

        let mut implementer = updated.commands[0].clone();
        let implementation_root = CommandId::new();
        implementer.id = implementation_root;
        implementer.stream_id = stream.id;
        implementer.state = CommandState::Pending;
        implementer.agent_spec.as_mut().unwrap().discussion = false;
        implementer.agent_progress = None;
        updated.tickets[0].revision.0 += 1;
        updated.tickets[0].status = TicketState::InProgress;
        updated.tickets[0].execution_command = Some(implementation_root);
        updated.commands.push(implementer);
        app.backend.emit_for_test(Event::Snapshot(Ok(updated.clone())));
        let _ = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app), waiting_root);

        updated.commands.last_mut().unwrap().state = CommandState::Accepted;
        app.tabs[0].next_poll=std::time::Instant::now();
        app.backend.emit_for_test(Event::Snapshot(Ok(updated)));
        let _ = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app), discussion_root,"Acceptance alone is not native output");
        assert_eq!(app.tabs.len(), 1);
        let tab = &app.tabs[0];
        let (archive_request, mode) = tab.loading[&implementation_root];
        assert_eq!(mode, ArchiveRead::Latest);
        app.backend.emit_for_test(Event::Archive(implementation_root,archive_request,mode,Ok(Box::new(ArchiveWindow {
            status:None,entries:vec![],next_after:0,next_before:None,latest_sequence:0,
            more_newer:false,positions:Default::default(),order_pending:false,
        }))));
        let text=draw(&mut app,vec![]);
        assert_eq!(displayed_root(&app),discussion_root,"An empty initial archive is not a reason to clear history");
        assert!(text.iter().any(|text|text==discussion_history));
        app.tabs[0].next_poll=std::time::Instant::now();
        let _=draw(&mut app,vec![]);
        let (archive_request,mode)=app.tabs[0].loading[&implementation_root];
        assert_eq!(mode,ArchiveRead::Newer(0));
        let history = "Implementer prüft die vorhandene Projektstruktur.";
        app.backend.emit_for_test(Event::Archive(implementation_root, archive_request, mode, Ok(Box::new(ArchiveWindow {
            status: None,
            entries: vec![
                ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 9,
                    message: json!({"id":"first-prompt", "type":"user", "text":intent_prompt}) },
                ArchivedMessage { sequence: 2, sample_revision: 1, captured_unix_ms: 10,
                    message: json!({"id":"first-reply", "type":"assistant", "text":history, "finish":"stop"}) },
            ],
            next_after: 2, next_before: None, latest_sequence: 2, more_newer: false, positions: Default::default(),order_pending:false,
        }))));
        let _ = draw(&mut app, vec![]);
        let text = draw(&mut app, vec![]);
        assert_eq!(displayed_root(&app),implementation_root);
        assert_eq!(app.tabs[0].selected_execution,Some(implementation_root));
        assert!(text.iter().any(|text| text == history), "{text:?}");
        assert!(!text.iter().any(|text|text==discussion_history),"Different native phases are not silently mixed");
        assert_eq!(text.iter().filter(|text| *text == &intent_prompt).count(), 1, "Show only the archived prompt after assignment");
        let phase=ctx.data(|data|data.get_temp::<egui::Rect>(
            egui::Id::new(("test-session-role","Discussion")))).expect("Discussion remains a reachable phase");
        let _=draw(&mut app,click_events(phase.center()));
        assert_eq!(displayed_root(&app),discussion_root);
        let text=draw(&mut app,vec![]);
        assert!(text.iter().any(|text|text==discussion_history),"Returning to discussion preserves loaded messages");
        assert!(app.settings.pending.is_empty(), "Switching views must not submit another write");
    }
}

#[test]
fn open_session_prompt_uses_the_task_editor_and_submits_a_manual_turn() {
    use sdl3::keyboard::{Keycode, Mod};
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.manual_sessions.push(root);
    snapshot.commands[0].state = CommandState::Succeeded;
    let snapshot = app.snapshot.clone().unwrap();
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = render(&mut app, vec![]);
    let output = render(&mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|t| t == crate::tr!("Reinrufen")));
    assert!(!text.iter().any(|t| t == "Implementer-Modell" || t == "MCPs" || t == "Zuordnung"));
    assert!(text.iter().any(|t| t == egui_phosphor::regular::PAPERCLIP));
    assert!(!text.iter().any(|t| t == egui_phosphor::regular::CLIPBOARD));
    let target = app.clipboard_image_target().unwrap();
    assert_eq!(target, app.session_prompts[&root].id);
    let editor_id = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
    let tab_index = app.active_tab - 1;
    let prompt = format!("Bitte direkt hier fortsetzen\n{}Letzte Anforderung.", "Details: ä, ö, ü.\n".repeat(3_000));
    app.session_prompts.get_mut(&root).unwrap().draft.prompt = prompt.clone();
    let file = PromptFile::from_bytes("notes.txt".into(), b"Session attachment").unwrap();
    app.backend.emit_for_test(crate::backend::Event::Attachment(target, Ok(crate::backend::InputAttachment::File(file.clone()))));
    app.receive();
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    assert!(ctx.memory(|m| m.has_focus(editor_id)));
    assert_eq!(app.session_prompts[&root].draft.files, vec![file.clone()]);
    assert_eq!(app.settings.session_prompts.len(), 1);
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_ne!(restored.id, target, "A restored draft without an outstanding send gets a fresh request identity");
    assert_eq!(restored.draft.files, vec![file.clone()]);
    let submit: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
    let panel: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-session-prompt-panel", root)))).unwrap();
    assert!(panel.contains_rect(submit));
    assert!((900.0 - panel.bottom()).abs() < 32.0);
    let editor: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-task-prompt"))).unwrap();
    let visible_editor = editor.intersect(panel);
    assert!(visible_editor.is_positive());
    let _ = render(&mut app, click_events(visible_editor.center()));
    let _ = render(&mut app, enter_events(egui::Modifiers::SHIFT));
    assert!(app.settings.pending.is_empty());
    let prompt_with_newline = app.session_prompts[&root].draft.prompt.clone();
    assert_eq!(prompt_with_newline.len(), prompt.len() + 1);
    assert_eq!(prompt_with_newline.matches('\n').count(), prompt.matches('\n').count() + 1);
    let _ = render(&mut app, crate::native::enter_key_events(Keycode::KpEnter, Mod::NUMMOD, false));
    assert_eq!(app.settings.pending.len(), 1, "One Enter press must submit the prompt");
    assert!(opencode_indicator(&ctx).1, "Start working before the prompt receipt");
    let _ = render(&mut app, enter_events(egui::Modifiers::NONE));
    assert_eq!(app.settings.pending.len(), 1, "Enter must not submit again while waiting");
    let pending = app.settings.pending[0].clone();
    assert_eq!(pending.path, format!("/v1/commands/{root}/manual-prompt"));
    let body: PromptSession = serde_json::from_value(pending.body.clone()).unwrap();
    assert_eq!(body.request_id, target);
    assert_eq!(body.files, vec![file]);
    assert_eq!(body.prompt, prompt_with_newline);
    assert_eq!(app.clipboard_image_target(), None);
    // A restored outbox entry has no live request after restarting the GUI.
    app.in_flight.clear();
    let output = render(&mut app, vec![]);
    let mut restored_text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut restored_text); }
    assert!(!restored_text.iter().any(|t| t == "Zustellung prüfen"));
    assert_eq!(app.settings.pending.len(), 1);
    // An ambiguous network failure must retain the same outbox entry and draft.
    app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Err(crate::backend::Failure {
        message: "HTTP detail for diagnosis".into(), uncertain: true,
    })));
    app.receive();
    let _ = render(&mut app, vec![]);
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.session_prompts[&root].id, target);
    assert_eq!(app.session_prompts[&root].draft.prompt, body.prompt);
    let turn = manual_command_receipt(&snapshot.commands[0], &body.prompt);
    let execution = turn.id;
    app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(turn))));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.queued_session_entries(tab_index).len(), 1, "Keep the row while waiting for the next snapshot");
    let composer = app.session_prompts.remove(&root).unwrap();
    composer.persist(&mut app);
    assert!(app.settings.session_prompts.is_empty(), "Closing before the next render must not restore an acknowledged draft");
    app.session_prompts.insert(root, composer);
    let _ = render(&mut app, vec![]);
    assert!(app.session_prompts[&root].draft.prompt.is_empty());
    assert!(app.session_prompts[&root].draft.files.is_empty());
    assert_ne!(app.session_prompts[&root].id, target);
    assert!(app.settings.session_prompts.is_empty());
    assert!(!app.notices.iter().any(|notice| notice.0 == "Prompt in die Session eingereiht."));
    assert_eq!(app.snapshot.as_ref().unwrap().tickets.len(), snapshot.tickets.len());
    app.tabs[tab_index].archives.insert(execution, vec![std::sync::Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id": agent_message_id(execution), "type":"user", "text":prompt}),
    })]);
    assert!(app.queued_session_entries(tab_index).is_empty(), "The OpenCode message replaces the queued copy");
}

#[test]
fn concrete_execution_action_is_also_used_in_the_session_header() {
    let app=fixture();
    let mut snapshot=(*app.snapshot.unwrap()).clone();
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::WaitingInput;
    for state in [TicketState::ExecutionReconnecting,TicketState::ExecutionRestoringSession,
        TicketState::ExecutionDeliveringPrompt,TicketState::ExecutionDeliveringFollowup,
        TicketState::ExecutionModelMissing,TicketState::ExecutionModelMismatch,
        TicketState::ExecutionWaitingSession,TicketState::ExecutionWaitingPromptReceipt,
        TicketState::ExecutionWaitingRuntime] {
        snapshot.tickets[0].status=state;
        assert!(!command_waits_for_answer(&snapshot,&snapshot.commands[0]));
        assert_eq!(session_status(&snapshot,&snapshot.commands[0]),state.label_de());
        assert_eq!(task_display_status(&snapshot,&snapshot.tickets[0]),state.label_de());
    }
}

#[test]
fn factory_handoff_control_never_asks_the_user_for_an_answer_or_a_second_click() {
    let app=fixture();
    let mut snapshot=(*app.snapshot.unwrap()).clone();
    let mut question=snapshot.questions[0].clone();
    question.external.kind=QuestionKind::Permission;
    question.external.payload=json!({"action":FACTORY_HANDOFF_ACTION,"resources":["call_native"],
        "source":{"id":"call_native","type":"tool"},"metadata":{"factory_handoff":{}}});
    for (state, decision, note) in [
        (QuestionState::Pending, None, ""),
        (QuestionState::AnswerQueued, Some("once"), "Runner sichert nach Turn-Ende den Review-Snapshot."),
        (QuestionState::Answered, Some("once"), "Runner sichert nach Turn-Ende den Review-Snapshot."),
        (QuestionState::Rejected, Some("once"), "Runner sichert nach Turn-Ende den Review-Snapshot."),
        (QuestionState::Unknown, Some("once"), "Runner sichert nach Turn-Ende den Review-Snapshot."),
        (QuestionState::Answered, Some("reject"), "Session ist nicht mehr aktuell."),
    ] {
        question.state=state;
        question.answer=decision.map(|decision| json!({"decision":decision}));
        question.orchestration_note=note.into();
        snapshot.questions=vec![question.clone()];
        let command=snapshot.commands.iter_mut().find(|c|c.id==question.command_id).unwrap();
        command.agent_progress.as_mut().unwrap().phase=AgentPhase::WaitingInput;
        assert!(question.is_factory_handoff());
        assert!(!needs_answer(&question));
        assert!(!visible_question(&question));
        assert!(!question_blocks_prompt(&question));
        let command=snapshot.commands.iter().find(|c|c.id==question.command_id).unwrap();
        assert!(!command_waits_for_answer(&snapshot,command));
        assert!(!session_status(&snapshot,command).contains("Antwort"));
        let ctx=egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let render=|events|ctx.run(egui::RawInput { events, ..Default::default() },|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|crate::conversation::question(ui,&question,None));
        });
        let output=render(vec![]);
        assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Vec(shapes) if matches!(
            shapes.as_slice(), [egui::Shape::Rect(background), egui::Shape::Rect(marker)]
            if marker.fill == crate::app::PETROL && marker.rect.right_top() == background.rect.right_top()
                && marker.rect.bottom() == background.rect.bottom()
        ))));
        let transcript_text=|frame: &egui::FullOutput|frame.shapes.iter().filter_map(|s|match &s.shape {
            egui::Shape::Text(t)=>Some(t.galley.job.text.as_str()),_=>None,
        }).collect::<Vec<_>>().join("\n");
        let text=transcript_text(&output);
        assert!(text.contains(factory_handoff_status(&question)));
        if !note.is_empty() { assert!(text.contains(note)); }
        assert!(!text.contains("call_native"));
        assert!(!text.contains("decision:"));
        assert!(!text.contains("Berechtigung"));
        assert!(!text.contains("Antwort gespeichert"));

        assert!(!text.contains(crate::tr!("OpenCode-Details")));
        assert!(!text.contains("action: factory_handoff"));
        assert!(!text.contains(crate::tr!("OpenCode-Anfrage")));
        assert!(!text.contains(crate::tr!("Factory-Entscheidung")));
    }
}

#[test]
fn factory_handoff_receipt_names_the_next_role_only_after_command_completion() {
    let app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let question = &snapshot.questions[0];
    let mut command = snapshot.commands.iter().find(|c| c.id == question.command_id).unwrap().clone();
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    let mut question = question.clone();
    question.answer = Some(json!({"decision":"once"}));
    for (state, expected) in [
        (CommandState::Accepted, format!("{} Reviewer · {}", crate::tr!("Übergabe an"), crate::tr!("wird vorbereitet"))),
        (CommandState::Failed, format!("{} Reviewer · {}", crate::tr!("Übergabe an"), crate::tr!("Agent-Ausführung fehlgeschlagen"))),
        (CommandState::Succeeded, format!("{} Reviewer", crate::tr!("Übergeben an"))),
    ] {
        command.state = state;
        assert_eq!(factory_handoff_receipt(&question,Some(&command),state==CommandState::Succeeded),expected);
    }
    assert_eq!(factory_handoff_receipt(&question,Some(&command),false),
        format!("{} Reviewer · {}",crate::tr!("Übergabe an"),crate::tr!("wird vorbereitet")));
    question.answer = Some(json!({"decision":"reject"}));
    assert_eq!(factory_handoff_receipt(&question,Some(&command),true),factory_handoff_status(&question));
}

#[test]
fn running_session_accepts_multiple_native_followups_without_creating_intents() {
    session_accepts_multiple_native_followups(CommandState::Accepted, Some(AgentPhase::Running));
}

#[test]
fn starting_session_accepts_multiple_native_followups_without_waiting_for_runner() {
    for state in [CommandState::Pending, CommandState::Accepted] {
        for phase in [None, Some(AgentPhase::Starting)] {
            session_accepts_multiple_native_followups(state, phase);
        }
    }
}

fn session_accepts_multiple_native_followups(state: CommandState, phase: Option<AgentPhase>) {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project=snapshot.projects[0].id;
    let command = &mut snapshot.commands[0];
    command.workspace_spec=Some(WorkspaceSpec {project_id:project,branch:"factory/test".into(),
        base_branch:"main".into(),target_git:None,checkpoint:None,setup:Some(ProjectSetup {
            repository_source:"factory:managed".into(),repository_path:String::new(),
            runner_id:command.runner_id,service_registration:String::new(),harness:None,
        })});
    let root = command.session_root();
    command.agent_spec.as_mut().unwrap().manual_turn = false;
    command.agent_spec.as_mut().unwrap().factory_handoff = true;
    command.state = state;
    if let Some(phase) = phase { command.agent_progress.as_mut().unwrap().phase = phase; }
    else { command.agent_progress = None; }
    snapshot.questions.clear();
    snapshot.server_capabilities.extend([SESSION_CHAT_CAPABILITY.into(), SESSION_PROMPT_QUEUE_CAPABILITY.into(), SESSION_PROMPT_STEERING_CAPABILITY.into()]);
    snapshot.runners[0].capabilities.extend([SESSION_PROMPT_QUEUE_CAPABILITY.into(), SESSION_PROMPT_STEERING_CAPABILITY.into()]);
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let mut messages = Vec::new();
    let mut requests = Vec::new();
    let tab = app.active_tab - 1;
    for (index,text) in ["First follow-up", "Second follow-up"].into_iter().enumerate() {
        if index==1 {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status=TicketState::HandoffPending;
        }
        let _ = draw(&mut app, vec![]);
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = text.into();
        let _ = draw(&mut app, vec![]);
        let editor:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new("test-task-prompt"))).unwrap();
        let panel:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new(("test-session-prompt-panel",root)))).unwrap();
        let _=draw(&mut app,click_events(editor.intersect(panel).center()));
        let _=draw(&mut app,enter_events(egui::Modifiers::NONE));
        let pending = app.settings.pending.last().unwrap().clone();
        assert_eq!(pending.path, format!("/v1/commands/{root}/queued-prompt"));
        assert_eq!(pending.body["prompt"], text);
        let request_id = serde_json::from_value(pending.body["request_id"].clone()).unwrap();
        messages.push(queued_prompt_message_id(request_id));
        requests.push(request_id);
        let receipt = QueuedPromptReceipt { request_id, root, command_id: root, continuation: false };
        app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(receipt))));
        app.receive();
        assert!(app.settings.pending.is_empty());
        let _ = draw(&mut app, vec![]);
    }
    assert_eq!(app.submitted_session_prompts(tab).len(), 2);
    let output = draw(&mut app, vec![]);
    assert!(!output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text=="Sofort")));
    assert!(app.settings.pending.is_empty(),"Sending needs no second click or steering request");
    app.tabs[tab].message_positions.insert(messages[0].clone(), 1);
    assert_eq!(app.submitted_session_prompts(tab).len(), 2,
        "Knowing a native message's position is not the same as loading its archive row");
    app.tabs[tab].archives.insert(root, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":messages[0],"type":"user","text":"First follow-up"}),
    })]);
    let remaining = app.submitted_session_prompts(tab);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining.values().next().unwrap().0.native_message_id.as_ref(), Some(&messages[1]));
    assert_eq!(app.snapshot.as_ref().unwrap().tickets.len(), 1);
}

#[test]
fn queued_session_prompt_continuation_is_replaced_by_the_next_turns_archived_message() {
    let mut app = fixture();
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    app.open_session(app.settings.project.unwrap(), root);
    let request_id = RequestId::new();
    let prompt = "Follow-up while OpenCode is finishing";
    let request = app.write("Session prompten", "POST", format!("/v1/commands/{root}/queued-prompt"),
        json!({"request_id": request_id, "prompt": prompt, "allow_continuation": true}));
    let command_id = CommandId::new();
    app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(QueuedPromptReceipt {
        request_id, command_id, root, continuation: true,
    }))));
    app.receive();
    assert!(app.settings.pending.is_empty());
    let submitted = app.submitted_session_prompts(0);
    let (entry, marker) = &submitted[&request];
    assert_eq!(*marker, crate::conversation::PENDING_PROMPT_MARKER);
    assert!(entry.steering.is_none());
    app.tabs[0].archives.insert(command_id, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id": agent_message_id(command_id), "type": "user", "text": prompt}),
    })]);
    assert!(app.submitted_session_prompts(0).is_empty());
}

#[test]
fn intent_prompt_delivery_sends_attachments_once_at_the_next_model_step() {
    let mut app=fixture();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project=snapshot.projects[0].id;
    let command=&mut snapshot.commands[0];
    command.workspace_spec=Some(WorkspaceSpec {project_id:project,branch:"factory/test".into(),base_branch:"main".into(),
        target_git:None,checkpoint:None,setup:Some(ProjectSetup {repository_source:"factory:managed".into(),
        repository_path:String::new(),runner_id:command.runner_id,service_registration:String::new(),harness:None})});
    let root=command.session_root();
    command.agent_spec.as_mut().unwrap().factory_handoff=true;
    command.agent_progress.as_mut().unwrap().phase=AgentPhase::Running;
    snapshot.questions.clear();
    snapshot.server_capabilities.extend([SESSION_CHAT_CAPABILITY.into(),SESSION_PROMPT_QUEUE_CAPABILITY.into(),SESSION_PROMPT_DELIVERY_CAPABILITY.into()]);
    snapshot.runners[0].capabilities.extend([SESSION_PROMPT_QUEUE_CAPABILITY.into(),SESSION_PROMPT_DELIVERY_CAPABILITY.into()]);
    app.open_session(project,root);
    let ctx=app.backend.context().clone();
    let draw=|app:&mut App,events|ctx.run(egui::RawInput {
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.,900.))),events,..Default::default()
    },|ctx|app.draw_shell(ctx));
    for (index,expected) in ["steer","interrupt","steer","steer","steer","interrupt","steer"].into_iter().enumerate() {
        let _=draw(&mut app,vec![]);
        let composer=app.session_prompts.get_mut(&root).unwrap();
        composer.draft.prompt=format!("Follow-up {index}");
        composer.draft.files=vec![PromptFile::from_bytes("notes.txt".into(),b"attached text").unwrap()];
        let mut png=std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2,2).write_to(&mut png,image::ImageFormat::Png).unwrap();
        composer.draft.images=vec![PromptImage::from_bytes("screenshot.png".into(),png.get_ref()).unwrap()];
        let _=draw(&mut app,vec![]);
        let editor:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new("test-task-prompt"))).unwrap();
        let panel:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new(("test-session-prompt-panel",root)))).unwrap();
        let _=draw(&mut app,click_events(editor.intersect(panel).center()));
        if matches!(index,3|5|7) {
            let menu:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new("test-session-delivery-menu"))).unwrap();
            let _=draw(&mut app,click_events(menu.center()));
            let _=draw(&mut app,vec![]);
            let mode=match expected {"steer"=>PromptDelivery::Steer,"interrupt"=>PromptDelivery::Interrupt,_=>PromptDelivery::Queue};
            let choice:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new(("test-session-delivery-choice",mode as u8)))).unwrap();
            let _=draw(&mut app,click_events(choice.center()));
        }else if matches!(index,0|1) {
            let _=draw(&mut app,enter_events(if index==0 {egui::Modifiers::CTRL}else{egui::Modifiers::CTRL|egui::Modifiers::ALT}));
        }else{
            let send:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new(("test-session-prompt-submit",root)))).unwrap();
            let _=draw(&mut app,click_events(send.center()));
        }
        assert_eq!(app.settings.pending.len(),1,"One action must create exactly one submission");
        let request=app.settings.pending[0].clone();
        assert_eq!(request.body["delivery"],expected);
        assert_eq!(request.body["files"][0]["name"],"notes.txt");
        assert_eq!(request.body["images"][0]["name"],"screenshot.png");
        assert_eq!(request.body["prompt"],format!("Follow-up {index}"));
        let request_id=serde_json::from_value(request.body["request_id"].clone()).unwrap();
        app.backend.emit_for_test(crate::backend::Event::Request(request.id,Ok(json!(QueuedPromptReceipt {
            request_id,root,command_id:root,continuation:false,
        }))));
        app.receive();
        assert!(!app.snapshot.as_ref().unwrap().manual_sessions.contains(&root),
            "A native follow-up must not transfer the Intent to manual ownership");
        let _=draw(&mut app,vec![]);
        assert!(app.settings.pending.is_empty());
    }
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state=CommandState::Succeeded;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
    snapshot.manual_sessions.push(root);
    let _=draw(&mut app,vec![]);
    app.session_prompts.get_mut(&root).unwrap().draft.prompt="Idle follow-up".into();
    let _=draw(&mut app,vec![]);
    let editor:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new("test-task-prompt"))).unwrap();
    let panel:egui::Rect=ctx.data(|d|d.get_temp(egui::Id::new(("test-session-prompt-panel",root)))).unwrap();
    let _=draw(&mut app,click_events(editor.intersect(panel).center()));
    let _=draw(&mut app,enter_events(egui::Modifiers::CTRL|egui::Modifiers::ALT));
    assert!(app.settings.pending.is_empty(),
        "Delivery actions are only offered for the running implementer");
    assert_eq!(app.session_prompts[&root].draft.prompt,"Idle follow-up");
}

#[test]
fn terminal_prompt_deliveries_never_reappear_as_pending_after_history_window_changes() {
    let mut app=fixture();
    let root=app.snapshot.as_ref().unwrap().commands[0].session_root();
    app.open_session(app.settings.project.unwrap(),root);
    let requests: Vec<_>=(0..3).map(|_|RequestId::new()).collect();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries=requests.iter().enumerate()
        .map(|(index,&request_id)|PromptDeliveryState {
            sequence:index as u64+1,prompt:"weiter".into(),attachments:vec![],
            command_id:root,prompt_request_id:request_id,operation_id:request_id,
            requested:PromptDelivery::Queue,actual:"queue".into(),pending:false,
            error:None,interrupt_dispatched:false,
        }).collect();
    assert_eq!(app.submitted_session_prompts(0).len(),3,"Restore genuinely queued input after restart");
    for state in &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries {
        state.actual="delivered".into();
    }
    assert!(app.submitted_session_prompts(0).is_empty(),
        "Native consumption ends provisional inbox display even before history arrives");
    let native: Vec<_>=requests.iter().enumerate().map(|(index,&request)|Arc::new(ArchivedMessage {
        sequence:index as u64+1,sample_revision:1,captured_unix_ms:1,
        message:json!({"id":queued_prompt_message_id(request),"type":"user","text":"weiter"}),
    })).collect();
    app.tabs[0].archives.insert(root,native.clone());
    assert!(app.submitted_session_prompts(0).is_empty());
    assert_eq!(app.tabs[0].archives[&root].len(),3);
    assert!(app.tabs[0].archives[&root].iter().zip(&native).all(|(a,b)|Arc::ptr_eq(a,b)),
        "Keep all real messages unchanged, including identical prompt texts");
    app.tabs[0].archives.clear();
    assert!(app.submitted_session_prompts(0).is_empty(),
        "Selecting a newer history window must not resurrect consumed input");
    app.tabs.clear();
    app.open_session(app.settings.project.unwrap(),root);
    assert!(app.submitted_session_prompts(0).is_empty(),"Reopening must use delivery facts, not a local tombstone");
}

#[test]
fn terminal_prompt_delivery_retires_local_receipts_and_unacknowledged_requests() {
    for actual in ["delivered","cancelled"] {
        let mut app=fixture();
        let root=app.snapshot.as_ref().unwrap().commands[0].session_root();
        app.open_session(app.settings.project.unwrap(),root);
        let request_id=RequestId::new();
        let request=app.write("Session prompten","POST",format!("/v1/commands/{root}/queued-prompt"),
            json!({"request_id":request_id,"prompt":"weiter"}));
        assert_eq!(app.submitted_session_prompts(0).len(),1);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries=vec![PromptDeliveryState {
            sequence:1,prompt:"weiter".into(),attachments:vec![],command_id:root,
            prompt_request_id:request_id,operation_id:RequestId::new(),requested:PromptDelivery::Cancel,
            actual:actual.into(),pending:true,error:Some("Action receipt delayed".into()),interrupt_dispatched:false,
        }];
        assert!(app.submitted_session_prompts(0).is_empty(),"A delayed HTTP receipt cannot undo {actual}");
        assert_eq!(app.settings.pending.len(),1,"Rendering must not mutate the request outbox");
        app.backend.emit_for_test(crate::backend::Event::Request(request,Ok(json!(QueuedPromptReceipt {
            request_id,root,command_id:root,continuation:false,
        }))));
        app.receive();
        assert!(app.submitted_session_prompts(0).is_empty(),"A late receipt must not recreate consumed input");
        assert!(app.queued_session_prompts.is_empty(),"Retire the optimistic receipt as well as restored entries");
    }
}

#[test]
fn prompt_delivery_restarts_restore_waiting_input_and_withdrawal_never_removes_history() {
    let mut app=fixture();
    let root=app.snapshot.as_ref().unwrap().commands[0].session_root();
    let request_id=RequestId::new();
    let id=queued_prompt_message_id(request_id);
    let state=PromptDeliveryState {
        sequence:7,prompt:"durable follow-up".into(),attachments:vec!["notes.txt".into()],
        command_id:root,prompt_request_id:request_id,operation_id:RequestId::new(),requested:PromptDelivery::Steer,
        actual:"steer".into(),pending:false,error:None,interrupt_dispatched:false,
    };
    Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries=vec![state];
    app.open_session(app.settings.project.unwrap(),root);
    assert!(app.queued_session_prompts.is_empty(),"No client-local request cache is needed after restart");
    let restored=app.submitted_session_prompts(0);
    assert_eq!(restored.len(),1);
    let prompt=&restored.values().next().unwrap().0;
    assert_eq!(prompt.native_message_id.as_deref(),Some(id.as_str()));
    assert_eq!(prompt.steering,Some((root,request_id)));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries[0].actual="cancelled".into();
    assert!(app.submitted_session_prompts(0).is_empty());
    app.tabs[0].archives.insert(root,vec![Arc::new(ArchivedMessage {
        sequence:1,sample_revision:1,captured_unix_ms:1,message:json!({"id":id,"type":"user","text":"durable follow-up"}),
    })]);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).prompt_deliveries[0].actual="delivered".into();
    assert!(app.submitted_session_prompts(0).is_empty());
    assert_eq!(app.tabs[0].archives[&root].len(),1,"Consumed messages remain visible in native history");
}

#[test]
fn queued_session_prompt_is_rendered_in_the_transcript_before_archive_arrives() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
    app.online = true;
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let prompt = "Direkter Eintrag im Verlauf";
    app.write("Session prompten", "POST", format!("/v1/commands/{root}/prompt"), json!(PromptSession {
        request_id: RequestId::new(), prompt: prompt.into(), images: vec![], files: vec![],
    }));
    let ctx = app.backend.context().clone();
    let mut drawn = Vec::new();
    for _ in 0..3 {
        let out = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        drawn.clear();
        for shape in out.shapes { shape_text(&shape.shape, &mut drawn); }
    }
    assert_eq!(drawn.iter().filter(|text| text.as_str() == prompt).count(), 1);
}

#[test]
fn session_prompt_appears_on_submit_and_is_replaced_by_its_archived_message() {
    use crate::{app::BLUE, backend::{ArchiveRead, Event}};
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.manual_sessions.push(root);
    snapshot.commands[0].state = CommandState::Succeeded;
    let snapshot = app.snapshot.clone().unwrap();
    let project = app.settings.project.unwrap();
    app.open_intent_execution(project, root, root);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        let mut markers = vec![];
        let composer = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root)))).unwrap();
        for shape in output.shapes {
            shape_text(&shape.shape, &mut text);
            if let egui::Shape::Vec(shapes) = shape.shape {
                if let [egui::Shape::Rect(background), egui::Shape::Rect(marker)] = shapes.as_slice() {
                    if marker.rect.width() == 6.0 && marker.rect.left_top() == background.rect.left_top()
                        && marker.rect.height() == background.rect.height() && !composer.contains(marker.rect.center()) {
                        markers.push(marker.fill);
                    }
                }
            }
        }
        (text, markers)
    };
    let _ = render(&mut app, vec![]);
    let prompt = "Bitte sofort im Verlauf anzeigen.";
    app.session_prompts.get_mut(&root).unwrap().draft.prompt = prompt.into();
    app.session_prompts.get_mut(&root).unwrap().draft.files =
        vec![PromptFile::from_bytes("note.txt".into(),b"keep this attachment").unwrap()];
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let editor_id = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
    ctx.memory_mut(|m| m.request_focus(editor_id));
    let (text, markers) = render(&mut app, enter_events(egui::Modifiers::NONE));
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(markers, [crate::conversation::PENDING_PROMPT_MARKER]);
    assert!(!text.iter().any(|line| line == crate::tr!("Wird gesendet …")));
    assert!(text.iter().any(|line| line == prompt), "{text:?}");
    assert!(app.tabs[0].selected_execution.is_none());

    let turn = manual_command_receipt(&snapshot.commands[0], prompt);
    let command = turn.id;
    let request = app.settings.pending[0].id;
    let original_body=app.settings.pending[0].body.clone();
    let notices = app.notices.len();
    app.backend.emit_for_test(Event::Request(request, Err(crate::backend::Failure {
        message: "Network timeout".into(), uncertain: true,
    })));
    app.receive();
    let (text, markers) = render(&mut app, vec![]);
    assert_eq!(markers, [crate::conversation::PENDING_PROMPT_MARKER]);
    assert!(!text.iter().any(|line| line == crate::tr!("Die App gleicht die Zustellung automatisch ab.")));
    assert_eq!(app.notices.len(), notices, "Automatic delivery recovery must not show an error toast");
    assert!(app.gui_log.iter().any(|(_, severity, message)|
        *severity == crate::diagnostics::Severity::Warn && message == "Network timeout"));
    assert!(app.delivery_waiting(request));
    assert_eq!(app.settings.pending[0].id, request);
    assert_eq!(app.settings.pending[0].body,original_body);
    assert_eq!(app.session_prompts[&root].draft.prompt,prompt);
    assert_eq!(app.session_prompts[&root].draft.files[0].name,"note.txt");
    app.backend.emit_for_test(Event::Request(request, Err(crate::backend::Failure {
        message: "Network timeout again".into(), uncertain: true,
    })));
    app.receive();
    assert_eq!(app.session_prompts[&root].request, Some(request));
    assert_eq!(app.notices.len(), notices, "Delivery retries must remain silent");
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].id, request);
    assert_eq!(app.settings.pending[0].body, original_body);
    assert!(app.delivery_waiting(request));
    app.backend.emit_for_test(Event::Request(request, Ok(json!(turn))));
    app.receive();
    let (text, markers) = render(&mut app, vec![]);
    assert_eq!(markers, [crate::conversation::PENDING_PROMPT_MARKER]);
    assert!(text.iter().any(|line| line == prompt), "{text:?}");
    assert!(app.session_prompts[&root].draft.prompt.is_empty());
    assert_eq!(app.notices.len(), notices);
    assert!(!app.delivery_waiting(request));

    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.iter_mut()
        .find(|cmd| cmd.id == command).unwrap().state = CommandState::Succeeded;
    app.tabs[0].loading.insert(command, (999, ArchiveRead::Latest));
    app.backend.emit_for_test(Event::Archive(command, 999, ArchiveRead::Latest, Ok(Box::new(ArchiveWindow {
        status: None, next_after: 1, next_before: None, latest_sequence: 1, more_newer: false, positions: Default::default(),order_pending:false,
        entries: vec![ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: json!({"id":agent_message_id(command),"type":"user","text":prompt}),
        }],
    }))));
    app.receive();
    let (text, markers) = render(&mut app, vec![]);
    assert_eq!(markers, [BLUE]);
    assert_eq!(text.iter().filter(|line| line.as_str() == prompt).count(), 1, "{text:?}");
    assert!(app.queued_session_prompts.is_empty());

    app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Nicht angenommener Prompt".into();
    let _ = render(&mut app, vec![]);
    let button: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
    let _ = render(&mut app, click_events(button.center()));
    let request = app.settings.pending[0].id;
    app.backend.emit_for_test(Event::Request(request, Err(crate::backend::Failure {
        message: "Request rejected".into(), uncertain: false,
    })));
    app.receive();
    assert!(app.session_prompts[&root].request.is_none());
    assert_eq!(app.session_prompts[&root].draft.prompt, "Nicht angenommener Prompt");
    app.responses.remove(&request);
    let (text, markers) = render(&mut app, vec![]);
    assert!(app.submitted_session_prompts(0).is_empty());
    assert_eq!(markers, [BLUE]);
    assert!(!text.iter().any(|line| line == crate::tr!("Fehlgeschlagen")));
    assert_eq!(app.notices.len(), notices + 1, "Only a definitive rejection produces an error toast");
    assert_eq!(app.notices.last().unwrap().2, crate::app::ToastKind::Error);
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Session-Prompt nicht gesendet: {}", "Request rejected"));
    assert!(app.action_errors.last().unwrap().1.contains("Request rejected"));
    assert_eq!(app.session_prompts[&root].draft.prompt, "Nicht angenommener Prompt");
}

#[test]
fn settled_manual_prompts_remain_in_history_after_later_turns_and_gui_restart() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        let root = s.commands[0].id;
        s.commands[0].state = CommandState::Succeeded;
        let mut failed = manual_command_receipt(&s.commands[0], "los");
        failed.created_unix_ms = 20;
        failed.state = CommandState::Failed;
        let mut completed = manual_command_receipt(&failed, "los");
        completed.created_unix_ms = 30;
        completed.state = CommandState::Succeeded;
        completed.agent_progress = None;
        completed.agent_spec.as_mut().unwrap().factory_handoff = true;
        s.tickets[0].execution_command = Some(completed.id);
        s.commands.extend([failed.clone(), completed.clone()]);
        let answer = Arc::new(ArchivedMessage {
            sequence: 20, sample_revision: 1, captured_unix_ms: 40,
            message: json!({"id":"msg_answer","type":"assistant","text":"Erledigt","finish":"stop","time":{"created":40}}),
        });
        // A newly opened GUI has no optimistic submission map. The latest
        // archive window can contain only the answer, not the older user row.
        let mut entries = vec![(completed.id, answer.clone())];
        crate::conversation::restore_manual_prompt_history(&mut entries, s, root);
        assert_eq!(entries.iter().map(|(command, _)| *command).collect::<Vec<_>>(),
            [failed.id, completed.id, completed.id]);
        assert_eq!(entries.iter().filter(|(_, row)| row.message["text"] == "los").count(), 2);
        assert_eq!(entries[0].1.message["factory_prompt_state"], "failed");
        crate::conversation::restore_manual_prompt_history(&mut entries, s, root);
        assert_eq!(entries.len(), 3, "Restoration must be idempotent");

        let native = Arc::new(ArchivedMessage {
            sequence: 10, sample_revision: 1, captured_unix_ms: 30,
            message: json!({"id":agent_message_id(completed.id),"type":"user",
                "text":format!("los\n{}", embedded_prompt!("implementer/factory-handoff.md")),"time":{"created":30}}),
        });
        entries.retain(|(_, row)| row.message["id"] != agent_message_id(completed.id));
        entries.push((completed.id, native.clone()));
        crate::conversation::restore_manual_prompt_history(&mut entries, s, root);
        let loaded: Vec<_> = entries.iter().filter(|(_, row)|
            row.message["id"] == agent_message_id(completed.id)).collect();
        assert_eq!(loaded.len(), 1);
        assert!(loaded[0].1.message["factory_prompt_fallback"].is_null(),
            "The actual native message must replace, not duplicate, the saved request");

        let snapshot = app.snapshot.clone();
        for native_loaded in [false, true] {
            let mut reopened = fixture();
            reopened.snapshot = snapshot.clone();
            let project = reopened.snapshot.as_ref().unwrap().projects[0].id;
            reopened.settings.project = Some(project);
            reopened.open_session(project, root);
            let mut archive = vec![answer.clone()];
            if native_loaded { archive.push(native.clone()); }
            reopened.tabs[0].archives.insert(completed.id, archive);
            let ctx = reopened.backend.context().clone();
            let mut text = vec![];
            for _ in 0..3 {
                let output = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| reopened.draw_shell(ctx));
                text.clear();
                for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            }
            let mut rows=crate::conversation::ordered_messages(reopened.tabs[0].archives.iter()
                .flat_map(|(id,entries)|entries.iter().map(move |entry|(*id,entry.clone()))),false,None);
            crate::conversation::restore_manual_prompt_history(&mut rows,reopened.snapshot.as_ref().unwrap(),root);
            assert_eq!(rows.iter().filter(|(_,entry)|
                entry.message["text"].as_str().is_some_and(|text|text=="los"||text.starts_with("los\n"))).count(),2,
                "Both actual requests remain reachable, without stripping the native wrapper");
            assert!(text.iter().any(|line|line=="los"||line.starts_with("los\n")),"{text:?}");
            assert!(reopened.queued_session_prompts.is_empty());
        }
    }
}

#[test]
fn session_prompt_runner_failure_shows_one_toast_without_replaying_history() {
    use crate::backend::Event;
    for (summary, expected) in [
        (factory_protocol::releases::CONTINUATION_NOT_SENT, crate::tr!(
            "Der Folgeprompt wurde nicht gesendet.")),
        (WORKSPACE_IDENTITY_FAILURE, crate::tr!(
            "Worktree konnte nicht verifiziert werden. Der Prompt wurde nicht gesendet. Runner-Zuordnung und Worktree prüfen.")),
        ("Technical error with HTTP details", crate::tr!("Session-Prompt fehlgeschlagen. Details stehen im Log.")),
    ] {
        let mut app = fixture();
        let mut snapshot = app.snapshot.as_deref().unwrap().clone();
        snapshot.questions.clear();
        let mut turn = manual_command_receipt(&snapshot.commands[0], "los");
        turn.state = CommandState::Accepted;
        let id = turn.id;
        snapshot.commands.push(turn);
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        let notices = app.notices.len();
        let turn = snapshot.commands.iter_mut().find(|c| c.id == id).unwrap();
        turn.state = CommandState::Failed;
        let progress = AgentProgress {
            phase: AgentPhase::Failed, summary: summary.into(),
            session_id: String::new(), message_id: String::new(),
        };
        turn.agent_progress = Some(progress.clone());
        turn.result = Some(CommandOutput::Agent { agent: progress });
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert_eq!(app.notices.len(), notices + 1);
        assert_eq!(app.notices.last().unwrap().0, expected);
        assert!(app.action_errors.last().unwrap().1.contains(summary));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert_eq!(app.notices.len(), notices + 1, "Repeated snapshots must not repeat the toast");

        let mut historical = fixture();
        historical.snapshot = None;
        let before = historical.notices.len();
        historical.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
        historical.receive();
        assert_eq!(historical.notices.len(), before, "Connecting must not replay old failures");
    }
}

#[test]
fn restored_chat_drafts_only_reuse_the_identity_of_their_exact_pending_submission() {
    let mut app = fixture();
    let project = app.snapshot.as_ref().unwrap().projects[0].id;
    let root = CommandId::new();
    let mut composer = crate::dialogs::TaskDialog::session(&app, project, root);
    composer.draft.prompt = "New requirements after the previous tool call".into();
    let old_id = composer.id;
    composer.persist(&mut app);
    let body = json!({"request_id": old_id, "prompt": composer.draft.prompt, "images": [], "files": []});
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_ne!(restored.id, old_id, "A stored draft must not reuse a completed request ID");
    assert_eq!(restored.draft.prompt, composer.draft.prompt);
    assert!(restored.request.is_none());

    let request = app.write("prompt", "POST", format!("/v1/directs/{root}/prompt"), body);
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_eq!(restored.id, old_id, "An immutable outstanding send retains its retry identity");
    assert_eq!(restored.request, Some(request));

    app.settings.session_prompts[0].draft.prompt.push_str(" with further edits");
    let restored = crate::dialogs::TaskDialog::session(&app, project, root);
    assert_ne!(restored.id, old_id, "Changed input cannot use the outstanding request's identity");
    assert!(restored.request.is_none());
    assert_eq!(app.settings.pending[0].body["request_id"], json!(old_id));
    assert_eq!(app.settings.pending[0].body["prompt"], composer.draft.prompt);
}

#[test]
fn direct_composer_accepts_interjections_before_receipts_and_preserves_the_next_draft() {
    use crate::backend::Event;
    use factory_protocol::directs::{Direct, DirectSelection, DirectState, CAPABILITY, PROMPT_QUEUE_CAPABILITY};
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.server_capabilities.extend([CAPABILITY.into(), PROMPT_QUEUE_CAPABILITY.into()]);
    let command = &mut s.commands[0];
    command.state = CommandState::Accepted;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let direct = Direct { queue_wait: None, decision_pending: false, id: CommandId::new(),
        reference: None, project_id: s.projects[0].id, state: DirectState::Open,
        created_unix_ms: 1, release_agent: false, stream_id: Some(command.stream_id),
        selection: Some(DirectSelection { runner_id: command.runner_id, model: None, optional_mcps: None }),
        root_command_id: Some(command.session_root()), current_command_id: Some(command.id), preparation_failed: false };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 750.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    draw(&mut app, vec![]);
    for prompt in ["First follow-up", "Second follow-up"] {
        let editor = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
        ctx.memory_mut(|mem| mem.request_focus(editor));
        draw(&mut app, vec![egui::Event::Text(prompt.into())]);
        assert_eq!(app.session_prompts[&direct.id].draft.prompt, prompt);
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", direct.id)))), Some(true));
        let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))).unwrap();
        draw(&mut app, click_events(button.center()));
        let request = app.settings.pending.last().expect("Expected a queued prompt");
        assert_eq!(request.body["prompt"], prompt);
        assert!(app.session_prompts[&direct.id].request.is_none(),
            "The durable request must not lock the next draft while waiting for its receipt");
        draw(&mut app, vec![]);
        assert!(app.session_prompts[&direct.id].draft.prompt.is_empty());
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", direct.id)))), Some(true));
    }
    assert_eq!(app.settings.pending.len(), 2);
    assert_ne!(app.settings.pending[0].body["request_id"], app.settings.pending[1].body["request_id"]);
    let editor = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
    ctx.memory_mut(|mem| mem.request_focus(editor));
    draw(&mut app, vec![egui::Event::Text("Second follow-up".into())]);
    let requests = app.settings.pending.clone();
    for request in requests.into_iter().rev() {
        app.backend.emit_for_test(Event::Request(request.id, Ok(json!(direct))));
        app.receive();
        draw(&mut app, vec![]);
        assert_eq!(app.session_prompts[&direct.id].draft.prompt, "Second follow-up",
            "A late receipt must not erase a new draft, even if its text equals the submitted prompt");
    }
    assert!(app.settings.pending.is_empty());
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
    app.session_prompts.get_mut(&direct.id).unwrap().request = Some(u64::MAX);
    draw(&mut app, vec![]);
    assert!(app.session_prompts[&direct.id].request.is_none(),
        "A stale composer request must not lock a ready chat after its journal entry has settled");
    assert_eq!(app.session_prompts[&direct.id].draft.prompt, "Second follow-up");
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", direct.id)))), Some(true));
}

#[test]
fn session_prompt_receipts_and_rejections_preserve_newer_draft_edits() {
    let mut app = fixture();
    let project = app.snapshot.as_ref().unwrap().projects[0].id;
    let root = CommandId::new();
    let mut composer = crate::dialogs::TaskDialog::session(&app, project, root);
    composer.draft.prompt = "Submitted prompt".into();
    let id = app.write("prompt", "POST", format!("/v1/directs/{root}/prompt"),
        json!({"request_id":composer.id,"prompt":composer.draft.prompt,"images":[],"files":[]}));
    let request = app.settings.pending.iter().find(|r| r.id == id).unwrap().clone();
    composer.request = Some(id);
    composer.draft.prompt = "New draft typed before the receipt".into();
    assert!(composer.complete_session_prompt(&request, &Ok(json!({}))));
    assert_eq!(composer.draft.prompt, "New draft typed before the receipt");
    composer.restore_rejected_session_prompt(&request);
    assert_eq!(composer.draft.prompt, "New draft typed before the receipt");
    composer.draft.prompt.clear();
    composer.restore_rejected_session_prompt(&request);
    assert_eq!(composer.draft.prompt, "Submitted prompt");
}

#[test]
fn direct_composer_can_send_while_workspace_is_preparing() {
    use factory_protocol::directs::{Direct, DirectSelection, DirectState, CAPABILITY, PROMPT_QUEUE_CAPABILITY};
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.server_capabilities.extend([CAPABILITY.into(), PROMPT_QUEUE_CAPABILITY.into()]);
    let prepare = &mut s.commands[0];
    prepare.kind = CommandKind::PrepareWorkspace;
    prepare.state = CommandState::Accepted;
    prepare.agent_spec = None;
    let direct = Direct { queue_wait: None, decision_pending: false, id: CommandId::new(), reference: None, project_id: s.projects[0].id,
        state: DirectState::Open, created_unix_ms: 1, release_agent: false, stream_id: Some(prepare.stream_id),
        selection: Some(DirectSelection { runner_id: prepare.runner_id, model: None, optional_mcps: None }),
        root_command_id: None, current_command_id: Some(prepare.id), preparation_failed: false };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 750.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    draw(&mut app, vec![]);
    let editor = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
    ctx.memory_mut(|mem| mem.request_focus(editor));
    draw(&mut app, vec![egui::Event::Text("A prompt during preparation".into())]);
    let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))).unwrap();
    draw(&mut app, click_events(button.center()));
    let [request] = app.settings.pending.as_slice() else { panic!("Expected one queued Direct prompt"); };
    assert_eq!(request.path, format!("/v1/directs/{}/prompt", direct.id));
    assert_eq!(request.body["prompt"], "A prompt during preparation");
    assert!(request.body["selection"].is_null());
}

#[test]
fn direct_dropdown_fits_single_runner() {
    use factory_protocol::directs::{Direct, DirectState, CAPABILITY};
    let mut app = fixture();
    app.online = true;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.runners[0].capabilities.push(CAPABILITY.into());
    let direct = Direct { queue_wait: None, decision_pending: false, reference: None,
        id: CommandId::new(), project_id: s.projects[0].id, release_agent: false,
        state: DirectState::Open, created_unix_ms: 1, stream_id: None, selection: None,
        root_command_id: None, current_command_id: None, preparation_failed: false };
    s.directs.push(direct.clone());
    app.open_direct(&direct);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 750.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    draw(&mut app, vec![]);
    let (id, button) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-direct-runner"))).unwrap();
    draw(&mut app, click_events(button.center()));
    for _ in 0..3 {
        draw(&mut app, vec![]);
        let (scrolling, content) = ctx.data(|d| d.get_temp::<(bool, egui::Rect)>(
            egui::Id::new(("test-row-dropdown", id)))).unwrap();
        assert!(!scrolling);
        assert!((content.height() - design::LIST_ROW_HEIGHT).abs() <= 0.5, "{content:?}");
    }
}

#[test]
fn row_dropdowns_scroll_only_when_the_current_viewport_needs_it() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let app = fixture();
        let ctx = app.backend.context().clone();
        ctx.set_pixels_per_point(scale);
        let mut selected = None;
        // Reuse the same popup: cached small geometry must not limit later frames.
        for (height, count) in [(420.0, 1), (900.0, 8), (420.0, 30), (900.0, 8), (420.0, 1)] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, height));
            let width = if count == 1 { 180.0 } else { 240.0 };
            let mut draw = |events, open| {
                let mut rows = vec![];
                let mut id = egui::Id::NULL;
                let _ = ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(height / 2.0);
                        let response = design::row_dropdown(ui, "adaptive-picker",
                            "Eine sehr lange Auswahl, die nur gekürzt in das Dropdown passt", width, count, |ui| {
                            for index in 0..count {
                                let row = design::navigation_row(ui, &format!("Option {index}"), selected == Some(index), None);
                                rows.push((row.rect, ui.clip_rect()));
                                if row.clicked() { selected = Some(index); ui.close(); }
                            }
                        });
                        assert!(response.rect.width() <= width + 0.5, "{:?}", response.rect);
                        id = response.id;
                        if open { egui::Popup::open_id(ctx, id.with("popup")); }
                    });
                });
                (id, rows)
            };
            draw(vec![], true);
            for _ in 0..3 { draw(vec![], false); }
            let (id, rows) = draw(vec![], false);
            let (scrolling, _) = ctx.data(|d| d.get_temp::<(bool, egui::Rect)>(
                egui::Id::new(("test-row-dropdown", id)))).unwrap();
            let popup = ctx.memory(|m| m.area_rect(id.with("popup"))).unwrap();
            assert!(screen.contains_rect(popup), "{popup:?} {screen:?}");
            assert!((popup.width() - width).abs() <= 1.0, "{popup:?}, width={width}");
            assert_eq!(scrolling, count == 30, "height={height}, count={count}");
            if scrolling {
                assert!(!rows.last().unwrap().1.contains_rect(rows.last().unwrap().0));
                draw(vec![
                    egui::Event::PointerMoved(popup.center()),
                    egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -180.0), modifiers: egui::Modifiers::NONE },
                ], false);
                let (_, after) = draw(vec![], false);
                assert!(after[0].0.top() < rows[0].0.top());
            } else {
                for (row, clip) in &rows { assert!(clip.contains_rect(*row), "{row:?} {clip:?}"); }
                draw(vec![
                    egui::Event::PointerMoved(popup.center()),
                    egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -180.0), modifiers: egui::Modifiers::NONE },
                ], false);
                let (_, after) = draw(vec![], false);
                assert_eq!(after[0].0, rows[0].0, "Fitting options must not scroll");
                draw(click_events(after.last().unwrap().0.center()), false);
                assert!(!egui::Popup::is_id_open(&ctx, id.with("popup")));
            }
            drop(draw);
            if !scrolling { assert_eq!(selected, Some(count - 1)); }
            egui::Popup::close_id(&ctx, id.with("popup"));
        }
    }
}

#[test]
fn new_direct_uses_its_indexed_view_and_sends_the_first_prompt() {
    use factory_protocol::{desktop_reads::ViewQuery, directs::{Direct, DirectState, CAPABILITY}};

    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.server_capabilities.push(CAPABILITY.into());
    let runner = &mut snapshot.runners[0];
    runner.capabilities.push(CAPABILITY.into());
    let runner = runner.id;
    let project = &mut snapshot.projects[0];
    project.runner_bindings.insert(runner, ProjectLocation {
        repository_path: "/repo/test".into(), service_registration: Default::default(),
    });
    let direct = Direct { queue_wait: None, decision_pending: false,
        reference: None, id: CommandId::new(), project_id: project.id, release_agent: false,
        state: DirectState::Open, created_unix_ms: 1, stream_id: None, selection: None,
        root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);

    let ctx = app.backend.context().clone();
    let draw_at = |app: &mut App, width, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 750.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let draw = |app: &mut App, events| draw_at(app, 1100.0, events);
    let hint = crate::tr!("Starte mit prompten ...");
    fn text_rect(shape: &egui::Shape, text: &str) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Text(glyphs) if glyphs.galley.text() == text =>
                Some(glyphs.galley.rect.translate(glyphs.pos.to_vec2())),
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_rect(shape, text)),
            _ => None,
        }
    }
    for (width, stacked) in [(1100.0, false), (600.0, true)] {
        let output = draw_at(&mut app, width, vec![]);
        let viewport = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap().1;
        let label = |text| output.shapes.iter().filter_map(|s| text_rect(&s.shape, text))
            .find(|rect| viewport.contains_rect(*rect)).unwrap_or_else(|| panic!("No {text} in {viewport:?}"));
        let hint_rect = label(hint);
        let control = |text| {
            let center = label(text).center();
            fn background(shape: &egui::Shape, center: egui::Pos2, viewport: egui::Rect) -> Option<egui::Rect> {
                match shape {
                    egui::Shape::Rect(r) if r.fill != egui::Color32::TRANSPARENT && r.rect.height() < 60.0
                        && viewport.contains_rect(r.rect) && r.rect.contains(center) => Some(r.rect),
                    egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| background(shape, center, viewport)),
                    _ => None,
                }
            }
            output.shapes.iter().find_map(|s| background(&s.shape, center, viewport))
                .unwrap_or_else(|| panic!("No visible control for {text} at {center:?} in {viewport:?}"))
        };
        let [runner, model, mcps] = ["Test-Runner", "Default", "MCPs"].map(control);
        let controls = runner.union(model).union(mcps);
        assert!((hint_rect.center().x - viewport.center().x).abs() <= 1.0);
        assert!((controls.center().x - viewport.center().x).abs() <= 1.0, "{controls:?} vs {viewport:?}");
        assert!((hint_rect.union(controls).center().y - viewport.center().y).abs() <= 1.0);
        assert!(hint_rect.bottom() < controls.top());
        for r in [model, mcps] { assert!((r.height() - runner.height()).abs() <= 1.0); }
        if stacked {
            assert!(runner.bottom() < model.top() && model.bottom() < mcps.top());
            for r in [runner, model, mcps] { assert!((r.center().x - viewport.center().x).abs() <= 1.0); }
        } else {
            assert!(runner.right() < model.left() && model.right() < mcps.left());
            for r in [model, mcps] { assert!((r.top() - runner.top()).abs() <= 1.0); }
        }
    }
    draw(&mut app, vec![]);
    assert!(app.backend.desktop_query_is_current(&ViewQuery {
        view: "intent".into(), direct: Some(direct.id), project: Some(direct.project_id),
        navigation_project: Some(direct.project_id), overview_project: Some(direct.project_id), ..Default::default()
    }));

    let enabled_id = egui::Id::new(("test-session-prompt-enabled", direct.id));
    let button = || ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))).unwrap();
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(true));

    let notices = app.notices.len();
    let submit = button();
    let output = draw(&mut app, click_events(submit.center()));
    let error = crate::tr!("Bitte Text oder Anhänge angeben.");
    assert!(app.settings.pending.is_empty(), "An empty prompt must not be sent");
    let [notice] = &app.notices[notices..] else { panic!("Expected one validation toast"); };
    assert_eq!(notice.0, error);
    assert_eq!(notice.2, crate::app::ToastKind::Error);
    assert!(output.shapes.iter().all(|shape| text_rect(&shape.shape, error).is_none()));
    draw(&mut app, vec![]);
    assert_eq!(app.notices.len(), notices + 1, "Redrawing must not repeat the toast");
    assert_eq!(button(), submit, "Validation must not move the prompt footer");

    let prompt = "Erster Prompt im Direct";
    let editor = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).unwrap();
    ctx.memory_mut(|mem| mem.request_focus(editor));
    draw(&mut app, vec![egui::Event::Text(prompt.into())]);
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(true));
    assert_eq!(app.clipboard_image_target(), Some(app.session_prompts[&direct.id].id));

    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs[0].state = DirectState::Archiving;
    ctx.data_mut(|d| {
        d.remove::<bool>(enabled_id);
        d.remove::<egui::Id>(egui::Id::new("test-task-prompt-id"));
    });
    draw(&mut app, vec![]);
    assert!(ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("test-task-prompt-id"))).is_some());
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(true));
    let output = draw(&mut app, click_events(button().center()));
    let [request] = app.settings.pending.as_slice() else { panic!("Expected one Direct prompt"); };
    assert_eq!(request.path, format!("/v1/directs/{}/prompt", direct.id));
    assert_eq!(request.body["prompt"], prompt);
    assert_eq!(request.body["selection"]["runner_id"], json!(runner));
    assert!(output.shapes.iter().all(|shape| text_rect(&shape.shape, hint).is_none()));
}

#[test]
fn engineer_result_follows_its_own_prompt_and_precedes_the_next_prompt_during_archive_delay() {
    use factory_protocol::directs::{Direct,DirectSelection,DirectState};
    for size in [egui::vec2(820.,720.),egui::vec2(1360.,900.)] {
        let mut app=fixture();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.server_capabilities.push(factory_protocol::directs::CAPABILITY.into());
        let command=&mut snapshot.commands[0];
        command.state=CommandState::Succeeded;
        command.agent_spec.as_mut().unwrap().role=factory_protocol::releases::AGENT_ROLE.into();
        let answer="Antwort zum aktuellen Prompt";
        command.result=Some(CommandOutput::Agent {agent:AgentProgress {
            session_id:command.session_id(),message_id:agent_message_id(command.id),
            phase:AgentPhase::Succeeded,summary:answer.into(),
        }});
        let command=command.clone();
        let direct=Direct {queue_wait:None,decision_pending:false,
            id:CommandId::new(),project_id:snapshot.projects[0].id,reference:None,release_agent:true,
            state:DirectState::Open,created_unix_ms:1,stream_id:Some(command.stream_id),
            selection:Some(DirectSelection {runner_id:command.runner_id,model:None,optional_mcps:None}),
            root_command_id:Some(command.session_root()),current_command_id:Some(command.id),preparation_failed:false,
        };
        snapshot.directs.push(direct.clone());
        app.open_direct(&direct);
        app.tabs[0].execution_details.insert(command.id,command.clone());
        let current="Aktueller Engineer-Auftrag";
        let later="Nächster Engineer-Auftrag";
        app.queued_session_prompts.insert((direct.id,1),(None,Some(command.id),
            crate::conversation::SubmittedPrompt::new(current,std::iter::empty())));
        app.queued_session_prompts.insert((direct.id,2),(None,Some(CommandId::new()),
            crate::conversation::SubmittedPrompt::new(later,std::iter::empty())));
        let ctx=app.backend.context().clone();
        let render=|app:&mut App| {
            let mut text=Vec::new();
            for _ in 0..3 {
                let output=ctx.run(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),..Default::default()
                },|ctx|app.draw_shell(ctx));
                text.clear();
                for shape in output.shapes {shape_text(&shape.shape,&mut text);}
            }
            text
        };
        let text=render(&mut app);
        let position=|needle:&str|text.iter().position(|line|line==needle)
            .unwrap_or_else(||panic!("Missing {needle}: {text:?}"));
        assert!(position(current)<position(answer),"{text:?}");
        assert!(position(answer)<position(later),"{text:?}");
        app.tabs[0].archives.insert(command.id,[
            json!({"id":agent_message_id(command.id),"type":"user","text":current}),
            json!({"id":"native-answer","type":"assistant","finish":"stop",
                "model":{"id":"gpt-6.1-sol"},"time":{"created":1000,"completed":2000},
                "content":[{"type":"text","text":answer}]}),
        ].into_iter().enumerate().map(|(index,message)|Arc::new(ArchivedMessage {
            sequence:index as u64+1,sample_revision:1,captured_unix_ms:1,message,
        })).collect());
        let text=render(&mut app);
        for needle in [current,answer,later,"gpt-6.1-sol · 1.0s"] {
            assert_eq!(text.iter().filter(|line|line.as_str()==needle).count(),1,"{text:?}");
        }
        assert_eq!(app.queued_session_prompts.len(),1,"Native history replaces only its own receipt");
    }
}

#[test]
fn engineer_transcript_keeps_instructions_after_their_prompt_despite_conflicting_clocks() {
    use factory_protocol::directs::{Direct, DirectSelection, DirectState};
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.server_capabilities.push(factory_protocol::directs::CAPABILITY.into());
    let command = snapshot.commands[0].clone();
    let project = snapshot.projects[0].id;
    let direct = Direct { queue_wait: None, decision_pending: false,
        id: CommandId::new(), project_id: project, reference: None, release_agent: true,
        state: DirectState::Open, created_unix_ms: 1, stream_id: Some(command.stream_id),
        selection: Some(DirectSelection { runner_id: command.runner_id, model: None, optional_mcps: None }),
        root_command_id: Some(command.session_root()), current_command_id: Some(command.id), preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    app.tabs[0].archives.insert(command.id, [
        json!({"id":"prompt","type":"user","text":"Skip Tests","time":{"created":30}}),
        json!({"id":"instruction","type":"synthetic","text":"Instructions from: AGENTS.md","time":{"created":10}}),
        json!({"id":"reply","type":"assistant","text":"Done","time":{"created":40}}),
    ].into_iter().enumerate().map(|(index, message)| Arc::new(ArchivedMessage {
        sequence: index as u64 + 1, sample_revision: 1, captured_unix_ms: 80, message,
    })).collect());
    let ctx = app.backend.context().clone();
    let mut text = Vec::new();
    for _ in 0..3 {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        text.clear();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    }
    let position = |needle: &str| text.iter().position(|line| line == needle)
        .unwrap_or_else(|| panic!("Missing {needle}: {text:?}"));
    assert!(position("Skip Tests") < position(&format!("+ {}", crate::tr!("1 Anweisung"))), "{text:?}");
    assert!(position(&format!("+ {}", crate::tr!("1 Anweisung"))) < position("Done"), "{text:?}");
}

#[test]
fn engineer_history_tab_reuses_the_direct_composer_while_busy() {
    use factory_protocol::{directs::{Direct, DirectSelection, DirectState}, releases};
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.server_capabilities.push(factory_protocol::directs::CAPABILITY.into());
    snapshot.server_capabilities.push(releases::ENGINEER_PROMPT_QUEUE_CAPABILITY.into());
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Accepted;
    command.agent_spec.as_mut().unwrap().role = releases::AGENT_ROLE.into();
    let root = command.session_root();
    let project = snapshot.projects[0].id;
    snapshot.session_titles.insert(agent_session_id(root), "Release Agent".into());
    let direct = Direct { queue_wait: None, decision_pending: false,
        id: CommandId::new(), project_id: project, reference: None, release_agent: true,
        state: DirectState::Open, created_unix_ms: 1, stream_id: Some(command.stream_id),
        selection: Some(DirectSelection { runner_id: command.runner_id, model: None, optional_mcps: None }),
        root_command_id: Some(root), current_command_id: Some(command.id), preparation_failed: false,
    };
    app.open_session(project, root);
    assert_eq!(app.tabs.len(), 1, "Historical Engineer sessions remain readable without opening a new Engineer");
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.push(direct.clone());
    app.open_direct(&direct);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].title, crate::tr!("Projekt-Engineer"));
    assert_eq!(app.tabs[0].direct_id, Some(direct.id));
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = render(&mut app, vec![]);
    app.session_prompts.get_mut(&direct.id).unwrap().draft.prompt = "Bitte später weiter prüfen.".into();
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))).unwrap();
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", direct.id)))), Some(true));
    let _ = render(&mut app, click_events(button.center()));
    let [request] = app.settings.pending.as_slice() else { panic!("Expected one Engineer prompt"); };
    assert_eq!(request.path, format!("/v1/directs/{}/prompt", direct.id));
}

#[test]
fn release_agent_prompt_stays_in_transcript_from_submit_through_preparation() {
    use crate::backend::{ArchiveRead, Event};
    use factory_protocol::{directs::{Direct, DirectSelection, DirectState, CAPABILITY}, releases};
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.server_capabilities.push(CAPABILITY.into());
    let command = snapshot.commands[0].clone();
    let mut direct = Direct { queue_wait: None, decision_pending: false,
        reference: None,
        id: CommandId::new(), project_id: snapshot.projects[0].id, release_agent: true,
        state: DirectState::Open, created_unix_ms: 1, stream_id: Some(command.stream_id),
        selection: Some(DirectSelection { runner_id: command.runner_id, model: None, optional_mcps: None }),
        root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let _ = render(&mut app, vec![]);
    let prompt = "Release-Script konfigurieren.";
    app.session_prompts.get_mut(&direct.id).unwrap().draft.prompt = prompt.into();
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let button = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", direct.id)))).unwrap();
    let text = render(&mut app, click_events(button.center()));
    assert!(!text.iter().any(|line| line == crate::tr!("Wird gesendet …")), "{text:?}");
    assert!(text.iter().any(|line| line == prompt), "{text:?}");

    direct.current_command_id = Some(CommandId::new()); // PrepareWorkspace, not an OpenCode turn.
    let request = app.settings.pending[0].id;
    app.backend.emit_for_test(Event::Request(request, Ok(json!(direct))));
    app.receive();
    let text = render(&mut app, vec![]);
    assert!(!text.iter().any(|line| line == crate::tr!("Eingereiht")), "{text:?}");
    assert_eq!(text.iter().filter(|line| line.as_str() == prompt).count(), 1, "{text:?}");

    let notices = app.notices.len();
    direct.preparation_failed = true;
    let mut failed = app.snapshot.as_deref().unwrap().clone();
    failed.directs[0] = direct.clone();
    app.backend.emit_for_test(Event::Snapshot(Ok(failed)));
    app.receive();
    assert_eq!(app.submitted_session_prompts(0).values().next().unwrap().1, crate::app::RED);
    assert_eq!(app.notices.len(), notices + 1);

    direct.preparation_failed = false;
    direct.root_command_id = Some(command.id);
    direct.current_command_id = Some(command.id);
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.directs[0] = direct;
    let spec = snapshot.commands[0].agent_spec.as_mut().unwrap();
    spec.role = releases::AGENT_ROLE.into();
    spec.prompt = format!("{}\n\n{prompt}", releases::AGENT_INSTRUCTIONS);
    let full_prompt = spec.prompt.clone(); // A legacy archive without user_prompt.
    snapshot.commands[0].state = CommandState::Accepted;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Starting;
    app.tabs[0].root = command.id;
    assert_eq!(app.submitted_session_prompts(0).values().map(|(_, color)| *color).collect::<Vec<_>>(),
        [crate::conversation::PENDING_PROMPT_MARKER]);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    assert!(app.tabs[0].archives.is_empty());
    assert_eq!(app.submitted_session_prompts(0).values().map(|(_, color)| *color).collect::<Vec<_>>(),
        [crate::app::BLUE]);
    app.tabs[0].loading.insert(command.id, (999, ArchiveRead::Latest));
    app.backend.emit_for_test(Event::Archive(command.id, 999, ArchiveRead::Latest, Ok(Box::new(ArchiveWindow {
        status: None, next_after: 1, next_before: None, latest_sequence: 1, more_newer: false, positions: Default::default(),order_pending:false,
        entries: vec![ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: json!({"id":agent_message_id(command.id),"type":"user","text":full_prompt}),
        }],
    }))));
    app.receive();
    let text = render(&mut app, vec![]);
    assert_eq!(text.iter().filter(|line| line.contains(prompt)).count(), 1, "{text:?}");
    assert!(text.iter().any(|line| line==crate::tr!("Factory Prompt")), "{text:?}");
    assert!(!text.iter().any(|line| line.contains("You are the project's Project Engineer")), "{text:?}");
    assert!(app.tabs[0].archives[&command.id][0].message["text"].as_str().unwrap()
        .contains("You are the project's Project Engineer"),"The raw native prompt remains unchanged");
    assert!(app.queued_session_prompts.is_empty());
}

#[test]
fn completed_intent_reopens_from_the_composer_and_follows_the_discussion() {
    completed_intent_follows_prompt(false);
}

#[test]
fn waiting_acceptance_requeues_implementation_from_the_composer() {
    completed_intent_follows_prompt(true);
}

fn completed_intent_follows_prompt(implementation: bool) {
    use crate::backend::Event;

    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.extend([DISCUSSION_CAPABILITY.into(), DISCUSSION_PROMPT_CAPABILITY.into(), IMPLEMENTATION_PROMPT_CAPABILITY.into()]);
        let mut question = snapshot.questions[0].clone();
        question.external.payload = json!({"fields":[{
            "key":"response", "title":"Choose an answer", "type":"string", "required":true,
            "options":[{"value":"first", "label":"First answer"}, {"value":"second", "label":"Second answer"}]
        }]});
        snapshot.questions.clear();
        snapshot.tickets[0].status = if implementation { TicketState::WaitingAcceptance } else { TicketState::DiscussionClosed };
        snapshot.commands[0].state = CommandState::Succeeded;
        let root = snapshot.commands[0].id;
        let snapshot = snapshot.clone();
        let mut receipt = snapshot.tickets[0].clone();
        let intent = receipt.id;
        app.view_intent(intent);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let output = ctx.run(egui::RawInput {
                events, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| app.update(ctx));
            let mut text = vec![];
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        assert!(app.settings.pending.is_empty());
        let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
        let _ = draw(&mut app, click_events(more.center()));
        let menu = draw(&mut app, vec![]);
        assert!(!menu.iter().any(|text| text == "Diskussion fortsetzen" || text == "Resume discussion"));
        let _ = draw(&mut app, click_events(more.center()));

        let prompt = "Können wir auch TSV besprechen?";
        app.session_prompts.get_mut(&root).unwrap().draft.prompt = prompt.into();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.push(question);
        let text = draw(&mut app, vec![]);
        assert!(text.iter().any(|text| text == "First answer"), "{text:?}");
        assert!(!text.iter().any(|text| text == prompt), "The radio controls take priority over the reopening prompt");
        assert!(app.clipboard_image_target().is_none());
        assert_eq!(app.session_prompts[&root].draft.prompt, prompt);
        assert!(app.settings.pending.is_empty());
        Arc::make_mut(app.snapshot.as_mut().unwrap()).questions.clear();
        if implementation {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ValidationStarting;
            let _ = draw(&mut app, vec![]);
            assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))), Some(false));
            assert!(app.clipboard_image_target().is_none());
            assert_eq!(app.session_prompts[&root].draft.prompt, prompt);
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::WaitingAcceptance;
        }
        let text = draw(&mut app, vec![]);
        assert!(text.iter().any(|text| text == egui_phosphor::regular::PAPERCLIP));
        let target = app.clipboard_image_target().expect("Editable follow-up accepts images");
        assert_eq!(target, app.session_prompts[&root].id);
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(2, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let image = PromptImage::from_bytes("screenshot.png".into(), png.get_ref()).unwrap();
        app.backend.emit_for_test(Event::Attachment(target, Ok(crate::backend::InputAttachment::Image(image.clone()))));
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        assert_eq!(app.session_prompts[&root].draft.images, [image.clone()]);
        let submit = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        let text = draw(&mut app, click_events(submit.center()));
        assert!(text.iter().any(|text| text == prompt), "{text:?}");
        assert_eq!(app.settings.pending.len(), 1);
        let request = &app.settings.pending[0];
        let action = if implementation { "implementation-prompt" } else { "discussion-prompt" };
        assert_eq!(request.path, format!("/v1/tasks/{intent}/{action}"));
        assert_eq!(request.body["prompt"], prompt);
        assert_eq!(request.body["images"], json!([image]));
        assert!(app.clipboard_image_target().is_none());

        receipt.revision.0 += 1;
        receipt.status = if implementation { TicketState::ImplementationQueued } else { TicketState::DiscussionQueued };
        receipt.execution_command = None;
        receipt.routing_note = if implementation { "Folgeprompt zur Umsetzung eingereiht." } else { DISCUSSION_OPEN_NOTE }.into();
        app.backend.emit_for_test(Event::Request(request.id, Ok(json!(receipt))));
        let _ = draw(&mut app, vec![]);
        assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].routing_note, receipt.routing_note);
        assert_eq!(app.tabs[0].root, root);
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))), Some(false));

        let mut updated = snapshot;
        if implementation {
            let mut waiting = updated.clone();
            waiting.tickets[0] = receipt.clone();
            waiting.tickets[0].revision.0 += 1;
            waiting.tickets[0].status = TicketState::WaitingRunner;
            waiting.tickets[0].routing_note = "Der gewählte Runner ist offline.".into();
            app.backend.emit_for_test(Event::Snapshot(Ok(waiting)));
            let text = draw(&mut app, vec![]);
            assert!(text.iter().any(|text| text == "Der gewählte Runner ist offline."), "{text:?}");
            assert_eq!(app.tabs[0].root, root);
        }
        let mut discussion = updated.commands[0].clone();
        discussion.id = CommandId::new();
        discussion.state = CommandState::Pending;
        discussion.agent_spec.as_mut().unwrap().discussion = !implementation;
        let new_root = discussion.id;
        updated.commands.push(discussion);
        if !implementation { updated.manual_sessions.push(new_root); }
        updated.tickets[0] = receipt;
        updated.tickets[0].revision.0 += 2;
        updated.tickets[0].status = if implementation { TicketState::ImplementationStarting } else { TicketState::DiscussionPreparing };
        updated.tickets[0].execution_command = Some(new_root);
        app.backend.emit_for_test(Event::Snapshot(Ok(updated)));
        let _ = draw(&mut app, vec![]);
        let text = draw(&mut app, vec![]);
        assert_eq!(app.tabs[0].root, new_root);
        assert_eq!(app.tabs[0].intent, Some(intent));
        assert!(app.dialog.is_none());
        assert_eq!(app.active_tab, 1);
        assert!(text.iter().any(|text| text == prompt), "{text:?}");
        assert!(app.tabs[0].archives.get(&new_root).is_none());
    }
}

#[test]
fn factory_and_read_only_sessions_do_not_offer_a_prompt_target() {
    for read_only in [true, false] {
        let mut app = fixture();
        let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
        let project = app.settings.project.unwrap();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        if read_only {
            snapshot.commands[0].agent_spec.as_mut().unwrap().read_only = true;
        } else {
            snapshot.session_closures.push(SessionClosure {
                request_id: RequestId::new(), root_command_id: root, last_command_id: root,
                session_id: agent_session_id(root), reason: "Closed".into(), closed_unix_ms: 1,
            });
        }
        app.open_session(project, root);
        let ctx = app.backend.context().clone();
        for _ in 0..3 { let _ = ctx.run(egui::RawInput::default(), |ctx| app.draw_shell(ctx)); }
        assert!(app.session_prompts.contains_key(&root), "Blocked sessions keep the composer visible");
        assert!(app.clipboard_image_target().is_none());
        assert!(app.settings.pending.is_empty(), "Opening the editor must not reactivate a session");
        assert_eq!(app.snapshot.as_ref().unwrap().session_closures.len(), usize::from(!read_only));
    }
}

#[test]
fn runner_start_failure_shows_concrete_cause_without_a_custom_message() {
    let mut app = fixture();
    let diagnostic = "Factory-OpenCode kann 127.0.0.1:44405 nicht öffnen: Address already in use (os error 98)";
    app.backend.emit_for_test(crate::backend::Event::LocalRunners(crate::local_runners::Report {
        runners: None,
        outcome: crate::local_runners::Outcome::Failed {
            diagnostic: diagnostic.into(), message: None,
        },
    }));
    app.receive();
    assert_eq!(app.notices.last().unwrap().0, diagnostic);
    assert_eq!(app.notices.last().unwrap().2, crate::app::ToastKind::Error);
    assert_eq!(app.action_errors.last().unwrap().1, diagnostic);
}

#[test]
fn runner_failures_remain_in_diagnostics_after_successful_factory_polls() {
    let mut app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    let error = "Lokaler Test-Runner wurde beendet.\nProtokoll: /private/factory-runner.log\n\nError: Konfiguration ungültig";
    let user_error = "Runner kann nicht gestartet werden: Serverversion inkompatibel.";
    app.local_runners_busy = true;
    app.backend.emit_for_test(crate::backend::Event::LocalRunners(crate::local_runners::Report {
        runners: None,
        outcome: crate::local_runners::Outcome::Failed { diagnostic: error.into(), message: Some(user_error.into()) },
    }));
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(!app.local_runners_busy);
    assert!(app.error.is_none());
    assert_eq!(app.action_errors.len(), 1);
    assert_eq!(app.action_errors[0].1, error);
    assert_eq!(app.notices.last().unwrap().0, user_error);
    assert_eq!(app.notices.last().unwrap().2, crate::app::ToastKind::Error);
    assert!(!app.notices.last().unwrap().0.contains("Konfiguration ungültig"));
    app.settings.page = Page::Diagnostics;
    app.query.clear();
    let ctx = app.backend.context().clone();
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 1000.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx)));
    }
    let mut text = vec![];
    for shape in output.unwrap().shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text.contains("Konfiguration ungültig")), "{text:?}");
    assert!(text.iter().any(|text| text.contains("/private/factory-runner.log")));
}

#[test]
fn local_runner_restore_runs_on_startup_and_after_each_factory_reconnection() {
    use crate::backend::Event;
    use std::time::Instant;

    let mut app = fixture();
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.backend.use_manual_snapshots_for_test();
    app.online = false;
    app.connect("http://127.0.0.1:9".into(), "test-runner-start-".repeat(3)).unwrap();
    assert!(app.restore_local_runners_at.is_some());
    assert!(!app.take_due_local_runner_restore(Instant::now()), "startup waits for the Factory");
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    assert!(app.take_due_local_runner_restore(Instant::now()), "startup restores saved local runners");
    assert!(!app.take_due_local_runner_restore(Instant::now()));

    for _ in 0..2 {
        app.backend.emit_for_test(Event::Snapshot(Err("Factory offline".into())));
        app.receive();
        assert!(!app.take_due_local_runner_restore(Instant::now()));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert!(app.take_due_local_runner_restore(Instant::now()), "reconnection restores runners again");
        assert!(!app.take_due_local_runner_restore(Instant::now()));
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
        assert!(!app.take_due_local_runner_restore(Instant::now()), "normal updates must not restart restoration");
    }

    app.local_runners_busy = true;
    app.backend.emit_for_test(Event::Snapshot(Err("Factory offline during restore".into())));
    app.receive();
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(!app.take_due_local_runner_restore(Instant::now()), "never run concurrent process operations");
    app.local_runners_busy = false;
    assert!(app.take_due_local_runner_restore(Instant::now()), "reconnection stays scheduled while busy");
}

#[test]
fn runner_start_waits_without_error_and_automatic_restore_retries_for_the_same_factory() {
    use crate::{app::ToastKind, backend::Event, local_runners::{Outcome, Report}};

    let mut app = fixture();
    app.backend.use_manual_snapshots_for_test();
    app.online = false;
    app.connect("http://127.0.0.1:9".into(), "test-runner-start-".repeat(3)).unwrap();
    app.restore_local_runners_at = None;
    app.local_runners_busy = true;
    let started = std::time::Instant::now();
    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None, outcome: Outcome::RetryRestore { server: app.server.clone() },
    }));
    app.receive();
    let retry = app.restore_local_runners_at.unwrap();
    assert!(retry >= started + std::time::Duration::from_secs(5));
    assert!(!app.local_runners_busy);
    assert!(app.notices.is_empty());
    assert!(app.action_errors.is_empty());
    assert!(!app.take_due_local_runner_restore(retry), "Offline restores must wait for a connection");
    app.online = true;
    assert!(!app.take_due_local_runner_restore(started), "A restore must use the retry delay");
    assert!(app.take_due_local_runner_restore(retry));
    assert!(!app.take_due_local_runner_restore(retry), "A scheduled restore must run only once");

    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None, outcome: Outcome::RetryRestore { server: "https://previous.invalid".into() },
    }));
    app.receive();
    assert!(app.restore_local_runners_at.is_none());
    assert!(app.notices.is_empty());

    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None, outcome: Outcome::Waiting("Der Runner wartet auf OpenCode.".into()),
    }));
    app.receive();
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].2, ToastKind::Info);
    assert!(app.action_errors.is_empty());
    app.backend.emit_for_test(Event::LocalRunners(Report {
        runners: None, outcome: Outcome::ClaudeConsentSaved("Freigabe gespeichert.".into()),
    }));
    app.receive();
    assert!(app.restore_local_runners_at.is_some(), "saving consent automatically schedules activation");
    assert!(app.take_due_local_runner_restore(std::time::Instant::now()));
    assert!(app.action_errors.is_empty());
}

#[test]
fn healthy_local_factory_stays_accessible_when_its_runner_fails() {
    use crate::backend::Event;

    let mut app = fixture();
    let mut snapshot = app.snapshot.as_deref().unwrap().clone();
    snapshot.runners[0].connection = ConnectionState::Unreachable;
    app.backend.use_manual_snapshots_for_test();
    app.online = false;
    app.dialog = Some(Dialog::LocalFactory);
    let diagnostic = "Factory-Modellzugang nicht verfügbar: HTTP 401 Unauthorized";
    app.backend.emit_for_test(Event::Local(Ok(crate::persistence::LocalConnection {
        runner_ready: false,
        server: "http://127.0.0.1:9".into(),
        token: "isolated-local-factory-test-token-".repeat(2),
        credential_file: std::path::PathBuf::from("fixture-local-token"),
        runner_error: Some(diagnostic.into()),
    })));
    app.receive();
    assert!(app.connection_active(), "A worker failure must not cancel the connection attempt");
    assert!(!app.online, "The connection still needs a successful snapshot");
    assert!(app.dialog.is_none(), "Settings must remain reachable for access repair");

    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(app.online && app.connection_active(), "A healthy Factory remains accessible with an offline Runner");
    assert!(app.error.is_none());
    assert_eq!(app.snapshot.as_ref().unwrap().runners[0].connection, ConnectionState::Unreachable);
    assert!(app.action_errors.iter().any(|(_, error)| error == diagnostic));
    let message = &app.notices.last().unwrap().0;
    assert!(message.contains("Lokale Factory läuft"));
    assert!(!message.contains("401") && !message.contains("Unauthorized"));
}

#[test]
fn startup_only_shows_the_factory_choice_without_a_saved_or_explicit_address() {
    for server in ["", crate::persistence::LOCAL_FACTORY_URL, "https://factory.example"] {
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, server.into(), None, None);
        assert_eq!(matches!(app.dialog, Some(Dialog::Onboarding)), server.is_empty(), "{server}");
        if !server.is_empty() { assert!(matches!(app.dialog, Some(Dialog::Connection { .. }))); }
        assert!(!app.connection_active());
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            assert_eq!(matches!(app.dialog, Some(Dialog::Onboarding)), server.is_empty(), "{server}");
        }
    }
}

#[test]
fn onboarding_tiles_fit_and_open_the_selected_flow() {
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 900.0)] {
        for local in [false, true] {
            let mut app = fixture();
            app.online = false;
            app.dialog = Some(Dialog::Onboarding);
            let ctx = app.backend.context().clone();
            let render = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            for _ in 0..2 {
                let _ = render(&mut app, vec![]);
                let left: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-onboarding-local"))).unwrap();
                let right: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-onboarding-connect"))).unwrap();
                assert!(left.right() < right.left());
                assert_eq!(left.size(), right.size());
                for rect in [left, right] {
                    assert!(rect.left() >= 32.0 && rect.right() <= size.x - 32.0, "{rect:?}");
                    assert!(rect.top() >= 32.0 && rect.bottom() <= size.y - 32.0, "{rect:?}");
                }
            }
            let key = if local { "test-onboarding-local" } else { "test-onboarding-connect" };
            let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(key))).unwrap();
            let pos = rect.center();
            let _ = render(&mut app, vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
            ]);
            if local {
                assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
                assert_eq!(ctx.data_mut(|d| d.get_temp::<bool>(egui::Id::new("test-local-factory-started"))), Some(true));
            } else {
                assert!(matches!(app.dialog, Some(Dialog::Connection { .. })));
                let _ = render(&mut app, vec![]);
                let _ = render(&mut app, vec![egui::Event::Key {
                    key: egui::Key::Escape, physical_key: None, pressed: true,
                    repeat: false, modifiers: egui::Modifiers::NONE,
                }]);
                assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
            }
        }
    }
}

#[test]
fn onboarding_survives_offline_shell_after_startup_and_disconnect() {
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, String::new(), None, None);
    for disconnected in [false, true] {
        if disconnected { app.disconnect(); }
        for index in 0..3 {
            let frame = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
            // egui's first Area sizing pass does not paint its contents.
            if index == 0 { continue; }
            let mut text = vec![];
            for entry in &frame.shapes { shape_text(&entry.shape, &mut text); }
            assert!(text.iter().any(|text| text == "Lokale Factory starten"), "{text:?}");
            assert!(text.iter().any(|text| text == "Mit laufender Factory verbinden"), "{text:?}");
        }
    }
}

#[test]
fn onboarding_cannot_be_dismissed_and_disconnected_header_opens_the_tiles() {
    let mut app = fixture();
    app.online = false;
    app.dialog = None;
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0))),
        events, ..Default::default()
    }, |ctx| {
        app.draw_shell(ctx);
        app.draw_dialog(ctx);
    });
    for _ in 0..2 { let _ = render(&mut app, vec![]); }
    let header: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-header-connect"))).unwrap();
    let _ = render(&mut app, click_events(header.center()));
    assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
    for _ in 0..2 { let _ = render(&mut app, vec![]); }
    assert!(ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect"))).is_none());
    for events in [
        vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true,
            repeat: false, modifiers: egui::Modifiers::NONE,
        }],
        click_events(egui::pos2(5.0, 5.0)),
    ] {
        let _ = render(&mut app, events);
        assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
        let _ = render(&mut app, vec![]);
        assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
    }
}

#[test]
fn local_factory_progress_follows_worker_events_and_waits_for_the_snapshot() {
    use crate::{backend::Event, local_startup::Step};
    let mut app = fixture();
    app.online = false;
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    app.backend.use_manual_snapshots_for_test();
    app.start_local_factory();
    assert_eq!(app.local_startup.as_ref().unwrap().current, Step::Environment);
    for step in [Step::Server, Step::Access, Step::Runner] {
        app.backend.emit_for_test(Event::LocalProgress(step));
        app.receive();
        assert_eq!(app.local_startup.as_ref().unwrap().current, step);
        assert!(app.local_startup.as_ref().unwrap().connected_at.is_none());
    }
    app.backend.emit_for_test(Event::Local(Ok(crate::persistence::LocalConnection {
        server: crate::persistence::LOCAL_FACTORY_URL.into(),
        token: "x".repeat(32),
        credential_file: "local-test.token".into(),
        runner_ready: true,
        runner_error: None,
    })));
    app.receive();
    assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
    assert_eq!(app.local_startup.as_ref().unwrap().current, Step::Connection);
    assert!(app.local_startup.as_ref().unwrap().connected_at.is_none());
    assert!(!app.online);
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.receive();
    assert!(app.online);
    assert!(app.local_startup.as_ref().unwrap().connected_at.is_some());
}

#[test]
fn local_factory_progress_renders_real_checks_failure_and_retry_without_services() {
    use crate::{backend::Event, local_startup::Step};
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 900.0)] {
        let mut app = fixture();
        app.online = false;
        app.start_local_factory();
        app.backend.emit_for_test(Event::LocalProgress(Step::Access));
        app.backend.emit_for_test(Event::Local(Err("HTTP 401: local access rejected".into())));
        app.receive();
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        for _ in 0..3 { let _ = render(&mut app, vec![]); }
        let output = render(&mut app, vec![]);
        let mut text = vec![];
        for entry in output.shapes { shape_text(&entry.shape, &mut text); }
        for expected in ["HTTP 401: local access rejected", "Erneut versuchen"] {
            assert!(text.iter().any(|text| text == expected), "{expected}: {text:?}");
        }
        if size.y >= 700.0 {
            for expected in ["Lokale Umgebung vorbereitet", "Factory gestartet"] {
                assert!(text.iter().any(|text| text == expected), "{expected}: {text:?}");
            }
        }
        assert!(!text.iter().any(|text| text == "Lokaler Runner bereit" || text == "Mit Factory verbunden"));
        let modal = ctx.memory(|m| m.area_rect(egui::Id::new("factory-dialog"))).unwrap();
        assert!(egui::Rect::from_min_size(egui::Pos2::ZERO, size).shrink(30.0).contains_rect(modal), "{modal:?}");
        let retry: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-local-startup-retry"))).unwrap();
        assert!(modal.contains_rect(retry));
        let _ = render(&mut app, click_events(retry.center()));
        let progress = app.local_startup.as_ref().unwrap();
        assert_eq!(progress.current, Step::Environment);
        assert!(progress.error.is_none());
        assert!(progress.runner_warning.is_none());
    }
}

#[test]
fn local_factory_success_closes_automatically_but_runner_failures_require_acknowledgement() {
    use crate::local_startup::{Progress, Step};
    for warning in [None, Some("Runtime path must be owned by this user and private: local".to_owned())] {
        let mut app = fixture();
        app.local_startup = Some(Progress {
            current: Step::Connection,
            connected_at: Some(std::time::Instant::now() - std::time::Duration::from_secs(60)),
            runner_warning: warning.clone(),
            ..Default::default()
        });
        app.dialog = Some(Dialog::LocalFactory);
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        let mut output = egui::FullOutput::default();
        for _ in 0..4 {
            output = render(&mut app, vec![]);
            if warning.is_none() {
                assert!(app.dialog.is_none());
            } else {
                assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
            }
        }
        if warning.is_none() { continue; }
        if let Some(warning) = warning {
            let mut text = vec![];
            for entry in output.shapes { shape_text(&entry.shape, &mut text); }
            assert!(text.iter().any(|text| text == &warning), "{text:?}");
            assert!(text.iter().any(|text| text == "Lokaler Runner noch nicht bereit"));
            assert!(!text.iter().any(|text| text == "Lokaler Runner bereit"));
        }
        let _ = render(&mut app, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
        let _ = render(&mut app, click_events(egui::pos2(5.0, 5.0)));
        assert!(matches!(app.dialog, Some(Dialog::LocalFactory)));
        let open: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-local-startup-open"))).unwrap();
        let _ = render(&mut app, click_events(open.center()));
        assert!(app.dialog.is_none());
    }
}

#[test]
fn local_factory_result_footer_stays_close_to_the_list_on_every_frame() {
    use crate::local_startup::{Progress, Step};
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
        let mut app = fixture();
        app.local_startup = Some(Progress {
            current: Step::Connection,
            connected_at: Some(std::time::Instant::now()),
            runner_warning: Some("Runner failed to start".into()),
            ..Default::default()
        });
        app.dialog = Some(Dialog::LocalFactory);
        let ctx = app.backend.context().clone();
        for _ in 0..4 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            let modal = ctx.memory(|memory| memory.area_rect(egui::Id::new("factory-dialog"))).unwrap();
            let (body, open) = ctx.data_mut(|data| (
                data.get_temp::<egui::Rect>(egui::Id::new("test-local-startup-body")).unwrap(),
                data.get_temp::<egui::Rect>(egui::Id::new("test-local-startup-open")).unwrap(),
            ));
            assert!(modal.contains_rect(open), "{modal:?}: {open:?}");
            let gap = open.top() - body.bottom();
            assert!((12.0..=40.0).contains(&gap), "List/button gap {gap}: {body:?}, {open:?}");
            assert!(modal.bottom() - open.bottom() <= 32.0, "{modal:?}: {open:?}");
            // The compact artwork header adds at most 72 pt.
            assert!(modal.height() <= 572.0, "{modal:?}");
        }
    }
}

#[test]
fn factory_dialogs_keep_the_selected_tile_artwork_in_the_header() {
    use crate::local_startup::{Progress, Step};
    for size in [egui::vec2(640.0, 480.0), egui::vec2(1280.0, 1000.0)] {
        for local in [true, false] {
            let mut app = fixture();
            if local {
                app.local_startup = Some(Progress {
                    current: Step::Connection,
                    connected_at: Some(std::time::Instant::now()),
                    ..Default::default()
                });
                app.dialog = Some(Dialog::LocalFactory);
            } else {
                app.online = false;
                app.dialog = Some(Dialog::connection("https://factory.example".into()));
            }
            let ctx = app.backend.context().clone();
            for _ in 0..3 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| {
                    app.draw_shell(ctx);
                    app.draw_dialog(ctx);
                });
                let (shown_local, artwork) = ctx.data_mut(|data| data.get_temp::<(bool, egui::Rect)>(
                    egui::Id::new("test-factory-dialog-artwork"))).unwrap();
                assert_eq!(shown_local, local);
                let modal = ctx.memory(|memory| memory.area_rect(egui::Id::new("factory-dialog"))).unwrap();
                assert!(modal.contains_rect(artwork), "{modal:?}: {artwork:?}");
                assert!(artwork.width() <= 128.0 && artwork.height() <= 72.0);
                if local {
                    let body: egui::Rect = ctx.data_mut(|data| data.get_temp(
                        egui::Id::new("test-local-startup-body"))).unwrap();
                    assert!(artwork.bottom() < body.top());
                }
            }
        }
    }
}

#[test]
fn local_copy_waiting_is_not_an_error_and_recovery_clears_only_its_own_toast() {
    use crate::{app::ToastKind, backend::Event};
    use factory_protocol::project_sync::{TargetPhase, TargetReport};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let other = ProjectId::new();
    let report = |phase| TargetReport {auto_submit_at_ms:None,
        name: "Desktop".into(), path: "/local/copy".into(),
        commit: (phase == TargetPhase::Current).then(|| "a".repeat(40)), phase,
    };
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Waiting)));
    app.receive();
    assert!(app.notices.is_empty());
    app.notice_error("Unrelated error");
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Unavailable)));
    app.backend.emit_for_test(Event::LocalTarget(other, report(TargetPhase::Unavailable)));
    app.receive();
    assert_eq!(app.notices.iter().filter(|toast| toast.2 == ToastKind::Error).count(), 3);
    // Retry updates must not repeat the same failure on every background pass.
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Syncing)));
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Unavailable)));
    app.receive();
    assert_eq!(app.notices.len(), 3);
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Current)));
    app.receive();
    assert_eq!(app.notices.len(), 2);
    assert!(app.notices.iter().any(|toast| toast.0 == "Unrelated error"));
    app.backend.emit_for_test(Event::LocalTarget(other, report(TargetPhase::Current)));
    app.receive();
    assert_eq!(app.notices.len(), 1);
    assert_eq!(app.notices[0].0, "Unrelated error");
    // A later new failure is reported again after recovery.
    app.backend.emit_for_test(Event::LocalTarget(project, report(TargetPhase::Unavailable)));
    app.receive();
    assert_eq!(app.notices.len(), 2);
}

#[test]
fn local_copy_failure_shows_the_concrete_blocker_without_a_second_generic_toast() {
    use crate::{app::ToastKind,backend::Event};
    use factory_protocol::project_sync::{TargetPhase,TargetReport};
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    app.backend.emit_for_test(Event::LocalSyncFailure(project,"Native Dateisystemüberwachung: permission denied".into()));
    app.backend.emit_for_test(Event::LocalTarget(project,TargetReport {auto_submit_at_ms:None,
        name:"Desktop".into(),path:"/checkout".into(),commit:None,phase:TargetPhase::Unavailable,
    }));
    app.receive();
    assert_eq!(app.notices.len(),1);
    assert_eq!(app.notices[0].0,"Native Dateisystemüberwachung: permission denied");
    assert_eq!(app.notices[0].2,ToastKind::Error);
    app.backend.emit_for_test(Event::LocalTarget(project,TargetReport {auto_submit_at_ms:None,
        name:"Desktop".into(),path:"/checkout".into(),commit:Some("a".repeat(40)),phase:TargetPhase::Current,
    }));
    app.receive();
    assert!(app.notices.is_empty());
}

#[test]
fn connection_overview_disconnects_directly_and_keeps_cached_data() {
    let mut app = fixture();
    app.online = true;
    let cached = app.snapshot.clone().unwrap();
    let settings = serde_json::to_value(&app.settings).unwrap();
    let generation = app.backend.generation;
    assert!(app.connect("http://127.0.0.1:1".into(), String::new()).is_err());
    assert_eq!(app.backend.generation, generation);
    // This response was queued before the explicit disconnect.
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok((*cached).clone())));

    let mut dialog = Dialog::ConnectionInfo;
    let ctx = app.backend.context().clone();
    let mut render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
        events,
        ..Default::default()
    }, |ctx| { dialog.show(ctx, app); });
    let _ = render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    let mut text = vec![];
    for shape in frame.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == "Trennen"));
    assert!(!text.iter().any(|text| text == "Verbinden…" || text == "Lokale Factory" || text == "Zugangstoken"));
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-connection-disconnect"))).unwrap();
    let pos = button.center();
    let _ = render(&mut app, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    app.receive();
    assert!(!app.online);
    assert!(!app.connection_active());
    assert!(matches!(app.dialog, Some(Dialog::Onboarding)));
    assert_eq!(app.backend.generation, generation + 1);
    assert!(Arc::ptr_eq(app.snapshot.as_ref().unwrap(), &cached));
    assert_eq!(serde_json::to_value(&app.settings).unwrap(), settings);
    assert_eq!(app.notices.last().unwrap().0, "Verbindung zur Factory getrennt.");
    let _ = render(&mut app, vec![]);
    let frame = render(&mut app, vec![]);
    let mut text = vec![];
    for shape in frame.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == "Lokale Factory starten"));
    assert!(text.iter().any(|text| text == "Mit laufender Factory verbinden"));
    assert!(!text.iter().any(|text| text == "Trennen"));
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-onboarding-connect"))).unwrap();
    let pos = button.center();
    let _ = render(&mut app, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    assert!(matches!(app.dialog, Some(Dialog::Connection { .. })));
    let mut connect = app.dialog.take().unwrap();
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
        ..Default::default()
    };
    let _ = ctx.run(input(), |ctx| { connect.show(ctx, &mut app); });
    let frame = ctx.run(input(), |ctx| { connect.show(ctx, &mut app); });
    let mut text = vec![];
    for shape in frame.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == "Serveradresse (HTTPS oder Loopback)"));
    assert!(text.iter().any(|text| text == "Zugangstoken"));
    assert!(text.iter().any(|text| text == "Verbinden"));
    assert!(!text.iter().any(|text| text.contains("Einladung") || text == "Lokale Factory" || text == "Trennen"));
}

#[test]
fn connection_changes_stay_quiet_and_preserve_cached_data() {
    use crate::backend::Event;
    use std::time::{Duration, Instant};

    let mut app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    let runner_id = snapshot.runners[0].id;
    let command = snapshot.commands[0].id;
    app.instances.push(OpenCodeInstance {
        id: "cached-instance".into(),
        runner_id,
        commands: vec![command],
        observed_unix_ms: 1,
    });
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    assert!(app.online);
    assert!(app.notices.is_empty(), "A normal startup should be quiet");

    for error in ["Serverfehler eins", "Serverfehler zwei"] {
        app.backend.emit_for_test(Event::Snapshot(Err(error.into())));
        app.receive();
    }
    assert!(!app.online);
    assert!(app.snapshot.is_some());
    assert_eq!(app.instances.len(), 1);
    assert!(app.notices.is_empty(), "Automatic reconnects do not need a toast");
    assert_eq!(app.error.as_deref(), Some("Serverfehler zwei"));

    let ctx = app.backend.context().clone();
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 750.0))),
        ..Default::default()
    };
    app.client_error = Some("Client-Diagnosedetail".into());
    app.instance_error = Some("Instanz-Diagnosedetail".into());
    for page in [Page::Overview, Page::Infrastructure, Page::Sessions] {
        app.settings.page = page;
        let frame = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        for shape in frame.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|s| s == "Nicht verbunden"));
        assert!(!text.iter().any(|s| s.contains("Serverfehler")
            || s.contains("Diagnosedetail")
            || s.contains("letzter Stand")
            || s.contains("Offline —")
            || s.contains("Präsenz nicht verfügbar")), "{page:?}: {text:?}");
    }

    for _ in 0..2 {
        app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
        app.receive();
    }
    assert!(app.online);
    assert!(app.notices.is_empty(), "Automatic recovery stays quiet");
    assert!(app.error.is_none());

    app.updated = Some(Instant::now() - Duration::from_secs(11));
    let _ = ctx.run(input(), |ctx| app.update(ctx));
    assert!(app.online, "A slow snapshot must not force the GUI offline");
    app.backend.emit_for_test(Event::Snapshot(Err("Verbindungsversuch fehlgeschlagen".into())));
    app.receive();
    assert!(!app.online);
    assert!(app.notices.is_empty(), "Connection status belongs in the header, not a toast");
}

#[test]
fn task_history_dialog_opens_the_associated_opencode_tab() {
    let mut app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let root = snapshot.commands[0].session_root();
    let execution = snapshot.commands[0].id;
    let ticket = snapshot.tickets[0].id;
    app.view_task(ticket);
    let mut dialog = app.dialog.take().unwrap();
    let Dialog::Task(task) = &dialog else { panic!("expected task dialog"); };
    let button_id = egui::Id::new(("test-task-dialog-opencode", task.id));
    let ctx = app.backend.context().clone();
    let mut closed = false;
    let mut render = |events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0))),
        events,
        ..Default::default()
    }, |ctx| { closed = dialog.show(ctx, &mut app); });
    let _ = render(vec![]);
    let _ = render(vec![]);
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(button_id)).unwrap();
    let pos = button.center();
    let _ = render(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    assert!(closed);
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(execution));
}

#[test]
fn intent_history_opens_the_exact_routing_run() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets[0].prompt = Some("Kurzer Test-Intent".into());
    let ticket = snapshot.tickets[0].id;
    let execution = snapshot.commands[0].id;
    let execution_created = 1795510043691;
    snapshot.commands[0].created_unix_ms = execution_created;
    let mut routing = snapshot.commands[0].clone();
    routing.id = CommandId::new();
    let spec = routing.agent_spec.as_mut().unwrap();
    spec.role = "orchestrator".into();
    spec.read_only = true;
    let run = routing.id;
    let root = routing.session_root();
    snapshot.commands.push(routing);
    let mut memory = snapshot.commands[0].clone();
    memory.id = CommandId::new();
    memory.agent_spec.as_mut().unwrap().role = "memorizer".into();
    memory.state = CommandState::Succeeded;
    let mut result = memory.agent_progress.clone().unwrap();
    result.phase = AgentPhase::Succeeded;
    let takeaway = "GUI-Lokalisierung über Übersetzungsschlüssel gemerkt.";
    result.summary = json!({"memory":"Ausführliche Beobachtung", "summary":takeaway}).to_string();
    memory.result = Some(CommandOutput::Agent { agent: result });
    let memory_run = memory.id;
    snapshot.commands.push(memory);
    app.view_task(ticket);
    let mut dialog = app.dialog.take().unwrap();
    let Dialog::Task(task) = &mut dialog else { panic!("expected intent dialog"); };
    task.receive_history(None, Ok(TaskHistoryPage {
        next_before: None,
        entries: vec![TaskHistoryEntry {
            sequence: 2,
            created_unix_ms: execution_created + 2000,
            message: "Memorizer hat Wissen für den Branch gespeichert".into(),
            level: TaskHistoryLevel::Success,
            command_id: Some(memory_run),
            factory_order: None, log: None,
        }, TaskHistoryEntry {
            sequence: 1,
            created_unix_ms: execution_created + 1000,
            message: "Orchestrator-Lauf abgeschlossen".into(),
            level: TaskHistoryLevel::Success,
            command_id: Some(run),
            factory_order: None, log: None,
        }],
    }));
    let ctx = app.backend.context().clone();
    let mut closed = false;
    let mut render = |events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 900.0))),
        events,
        ..Default::default()
    }, |ctx| { closed = dialog.show(ctx, &mut app); });
    for _ in 0..2 { let _ = render(vec![]); }
    let output = render(vec![]);
    let texts: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::epaint::Shape::Text(text) => Some(&text.galley.job),
        _ => None,
    }).collect();
    assert!(texts.iter().any(|job| job.text == takeaway
        && job.sections[0].format.color == crate::app::GREEN));
    assert!(!texts.iter().any(|job| job.text == crate::tr!("Verwaltung …")
        || job.text == "Ausführliche Beobachtung"));
    for (id, at) in [(execution, execution_created), (memory_run, execution_created + 2000),
                     (run, execution_created + 1000)] {
        let link = ctx.data_mut(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("test-intent-run-open", id)),
        )).unwrap();
        assert!(output.shapes.iter().any(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) => text.galley.job.text == timestamp(at)
                && text.pos.x < link.left() && (text.pos.y - link.top()).abs() < 4.0
                && text.galley.job.sections[0].format.color == crate::app::MUTED,
            _ => false,
        }), "Missing log timestamp before link for {id}");
    }
    let button_id = egui::Id::new(("test-intent-run-open", run));
    let pos = ctx.data_mut(|d| d.get_temp::<egui::Rect>(button_id)).unwrap().center();
    let _ = render(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
    ]);
    let _ = render(vec![
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    assert!(closed);
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(run));
}

#[test]
fn intent_history_only_calls_a_confirmed_merge_successful() {
    let app = fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    command.state = CommandState::Succeeded;
    let mut agent = command.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nGit: private technical details");
    command.result = Some(CommandOutput::Agent { agent: agent.clone() });
    assert_eq!(intent_run_summary(&command, None), (
        crate::tr!("Merge erfolgreich durchgeführt.").into(), Some(TaskHistoryLevel::Success),
    ));
    agent.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\nGit: conflict");
    command.result = Some(CommandOutput::Agent { agent });
    assert_eq!(intent_run_summary(&command, None).0, crate::tr!("Übernahme blockiert"));
    command.agent_spec.as_mut().unwrap().role.clear();
    assert_eq!(intent_run_summary(&command, None), (
        crate::tr!("Arbeitsstand erhalten · Git-Schritt nicht abgeschlossen").into(), Some(TaskHistoryLevel::Warning),
    ));
}

#[test]
fn task_history_is_colored_and_rendered_below_the_prompt() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let runner = snapshot.runners.iter_mut().find(|runner| runner.id == snapshot.commands[0].runner_id).unwrap();
    runner.name = format!("{} {}", "Test Runner", "mit langem Namen ".repeat(20));
    let profile = &mut snapshot.commands[0].agent_spec.as_mut().unwrap().profile;
    profile.model_id = "test-model".into();
    profile.provider_id = "test-provider".into();
    let ticket = &mut snapshot.tickets[0];
    ticket.prompt = Some("Kurze Aufgabe".into());
    let ticket = ticket.id;
    app.view_task(ticket);
    let Some(Dialog::Task(task)) = &mut app.dialog else { unreachable!() };
    let dialog_id = task.id;
    let message = "Orchestrator wartet: Im Ausführungsprofil fehlt ein Modell";
    app.backend.emit_for_test(crate::backend::Event::TaskHistory(dialog_id, None, Ok(TaskHistoryPage {
        next_before: None,
        entries: vec![
            TaskHistoryEntry {
                sequence: 1,
                created_unix_ms: 1795510043691,
                message: message.into(),
                level: task_routing_level(message),
                command_id: None,
                factory_order: None, log: None,
            },
            TaskHistoryEntry {
                sequence: 2,
                created_unix_ms: 1795510043692,
                message: DISCUSSION_OPEN_NOTE.into(),
                level: TaskHistoryLevel::Info,
                command_id: None,
                factory_order: None, log: None,
            },
        ],
    })));
    app.receive();
    let mut dialog = app.dialog.take().unwrap();
    let ctx = app.backend.context().clone();
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| { dialog.show(ctx, &mut app); }));
    }
    let output = output.unwrap();
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::epaint::Shape::Text(text) if text.galley.job.text == DISCUSSION_OPEN_NOTE)));
    let message = crate::i18n::label(message);
    let text = |wanted: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::epaint::Shape::Text(text) if text.galley.job.text == wanted => Some(text),
        _ => None,
    }).unwrap_or_else(|| panic!("Missing text: {wanted}"));
    let prompt = ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-prompt"))).unwrap();
    let model = text(&crate::tr!("Modell: {}", "test-model / test-provider"));
    let runner = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::epaint::Shape::Text(text) if text.galley.job.text.starts_with("Zuordnung: Test Runner") => Some(text),
        _ => None,
    }).expect("runner assignment below prompt");
    assert!(runner.galley.elided);
    assert!(prompt.bottom() <= model.pos.y && model.pos.y < runner.pos.y);
    assert!(runner.pos.y < text("Verlauf").pos.y);
    assert!(text("Verlauf").pos.y < text(message).pos.y);
    assert_eq!(text(message).galley.job.sections[0].format.color, crate::app::RED);
    assert!((text(&timestamp(1795510043691)).pos.y - text(message).pos.y).abs() < 2.0);
}

#[test]
fn draft_editor_hides_history_and_reports_revision_conflicts_without_a_comparison() {
    for size in [egui::vec2(938.0, 470.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        app.online = true;
        app.settings.task_as_draft = true;
        let mut reserved = app.snapshot.as_ref().unwrap().tickets[0].clone();
        reserved.draft = true;
        reserved.revision.0 += 1;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0] = reserved.clone();
        let mut dialog = Dialog::task(app.server.clone(), reserved.project_id, Some(&reserved));
        let Dialog::Task(task) = &mut dialog else { unreachable!() };
        task.draft.edit_token = Some(RequestId::new());
        task.draft.prompt = "Mein ungespeicherter Entwurf".into();
        let id = task.id;
        let ctx = app.backend.context().clone();
        let draw = |dialog: &mut Dialog, app: &mut App, events| {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            }, |ctx| { dialog.show(ctx, app); });
            let mut text = Vec::new();
            for shape in output.shapes {
                shape_text(&shape.shape, &mut text);
            }
            text
        };
        let loading = crate::tr!("Verlauf wird geladen …");
        let history = crate::tr!("Verlauf");
        let compare = "Serverstand vergleichen";
        for _ in 0..4 {
            let text = draw(&mut dialog, &mut app, vec![]);
            assert!(!text.iter().any(|t| t == history || t == loading || t == compare));
        }
        let (viewport, content) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Vec2)>(
            egui::Id::new(("factory-task", id)).with("test-body-scroll"),
        )).unwrap();
        assert!(content.y <= viewport.height() + 1.0, "Short draft must fit at {size:?}");

        let Dialog::Task(task) = &mut dialog else { unreachable!() };
        task.receive_history(None, Ok(TaskHistoryPage {
            next_before: None,
            entries: vec![TaskHistoryEntry {
                sequence: 1,
                created_unix_ms: 1795510043691,
                message: "Vorhandener Verlaufseintrag".into(),
                level: TaskHistoryLevel::Info,
                command_id: None,
                factory_order: None, log: None,
            }],
        }));
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.event_cursor += 1;
        snapshot.tickets[0].revision.0 = reserved.revision.0 + 1;
        let text = draw(&mut dialog, &mut app, vec![]);
        assert!(!text.iter().any(|t| t == "Vorhandener Verlaufseintrag"));
        assert!(!text.iter().any(|t| t == history || t == loading || t == compare));
        assert!(app.notices.is_empty(), "A revision change must be silent until submit");
        let submit = ctx.data_mut(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("test-task-action", id, false)),
        )).unwrap();
        draw(&mut dialog, &mut app, click_events(submit.center()));
        let text = draw(&mut dialog, &mut app, vec![]);
        assert!(!text.iter().any(|t| t == compare || t == "Compare server state"));
        assert_eq!(app.notices.last().unwrap().0, crate::tr!(
            "Der Intent wurde inzwischen geändert. Dein Entwurf bleibt erhalten. Übernimm deine Änderungen bei Bedarf in einen neuen Intent."
        ));
        assert!(app.settings.pending.is_empty(), "Do not overwrite a different revision");
        let Dialog::Task(task) = &dialog else { unreachable!() };
        assert_eq!(task.draft.prompt, "Mein ungespeicherter Entwurf");
        assert_eq!(task.draft.revision, reserved.revision);
    }
}

#[test]
fn intent_history_colors_queued_mergers_and_runner_warnings_yellow() {
    use crate::app::AMBER;

    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let ticket = s.tickets[0].id;
    s.tickets[0].prompt = Some("Kurzer Test-Intent".into());
    let command = &mut s.commands[0];
    command.state = CommandState::Pending;
    command.agent_progress = None;
    command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    let command_id = command.id;
    let runner = command.runner_id;
    s.tickets[0].execution_command = Some(command_id);

    app.view_task(ticket);
    let mut dialog = app.dialog.take().unwrap();
    let Dialog::Task(task) = &mut dialog else { unreachable!() };
    task.receive_history(None, Ok(TaskHistoryPage {
        next_before: None,
        entries: vec![TaskHistoryEntry {
            sequence: 1,
            created_unix_ms: 1795510043691,
            message: "Merger eingereiht".into(),
            level: TaskHistoryLevel::Info,
            command_id: Some(command_id),
            factory_order: None, log: None,
        }],
    }));

    let ctx = app.backend.context().clone();
    let mut check_color = |app: &mut App, label: &str, expected| {
        let mut render = || ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| { dialog.show(ctx, app); });
        render();
        let output = render();
        let color = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text == label => {
                Some(text.galley.job.sections[0].format.color)
            }
            _ => None,
        });
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert_eq!(color, Some(expected), "{label}: {text:?}");
    };

    check_color(&mut app, crate::tr!("Runner unterstützt Merger nicht"), AMBER);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).runners.iter_mut()
        .find(|r| r.id == runner).unwrap().capabilities.push(MERGER_CAPABILITY.into());
    check_color(&mut app, crate::tr!("Merger eingereiht"), AMBER);

    // The history event still uses the queue color after its command is gone.
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.clear();
    check_color(&mut app, crate::tr!("Merger eingereiht"), AMBER);
}

#[test]
fn overview_navigation_requires_a_project_and_sits_below_intents() {
    let mut app = fixture();
    let project = app.settings.project.take();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));

    draw(&mut app, vec![]);
    let row = |page| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", page)))).unwrap();
    let overview = row(Page::Overview);
    assert!(row(Page::Sessions).bottom() <= row(Page::Tasks).top());
    assert!(row(Page::Tasks).bottom() <= overview.top());
    assert_hover_tooltip(&ctx, overview.center(), crate::tr!("Wähle zuerst ein Projekt aus."),
        |events| draw(&mut app, events));
    draw(&mut app, click_events(overview.center()));
    assert_ne!(app.page(), Page::Overview);
    app.settings.page = Page::Overview; // A saved destination can be restored before project selection.
    let output = draw(&mut app, vec![]);
    let mut labels = vec![];
    for shape in &output.shapes { shape_text(&shape.shape, &mut labels); }
    assert!(labels.iter().any(|label| label == crate::tr!("Projekt auswählen")));
    assert!(app.backend.desktop_query_is_current(&factory_protocol::desktop_reads::ViewQuery {
        view: "metadata".into(), ..Default::default()
    }));

    app.settings.page = Page::Tasks;
    app.settings.project = project;
    draw(&mut app, vec![]);
    draw(&mut app, click_events(row(Page::Overview).center()));
    assert_eq!(app.page(), Page::Overview);
}

#[test]
fn overview_navigation_gear_rotates_only_during_work_and_waiting_clock_stays_quiet() {
    let mut app = fixture();
    // The canonical Intent state, not a stale native progress phase, drives the menu.
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, time| {
        let output = ctx.run(egui::RawInput {
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 1000.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let row: egui::Rect = ctx.data_mut(|d| d.get_temp(
            egui::Id::new(("test-project-navigation", Page::Overview)),
        )).unwrap();
        let gear = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::GEAR_SIX
                && row.contains(t.pos) => {
                let center = t.pos + egui::emath::Rot2::from_angle(t.angle) * t.galley.mesh_bounds.center().to_vec2();
                assert!((center.x - (row.right() - 26.0)).abs() < 0.1);
                assert!((center.y - row.center().y).abs() < 0.1);
                Some((t.angle, t.fallback_color))
            }
            egui::epaint::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::CLOCK
                && row.contains(t.pos) => Some((t.angle, t.galley.job.sections[0].format.color)),
            _ => None,
        });
        (row, gear)
    };
    let _ = draw(&mut app, 0.0);
    let (idle_row, idle) = draw(&mut app, 0.1);
    assert_eq!(idle, None); // Waiting for answers is not work.
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut other_project = s.projects[0].clone();
    other_project.id = ProjectId::new();
    s.streams[0].project_id = other_project.id;
    s.projects.push(other_project);
    s.questions.clear();
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].status = TicketState::InProgress;

    let (working_row, first_angle) = draw(&mut app, 0.2);
    let (_, second_angle) = draw(&mut app, 0.4);
    assert_eq!(working_row, idle_row);
    assert!(second_angle.unwrap().0 > first_angle.unwrap().0);
    assert_eq!(first_angle.unwrap().1, crate::app::BLUE);
    assert_eq!(second_angle.unwrap().1, crate::app::BLUE);
    app.factory_flow.motion = false;
    assert_eq!(draw(&mut app, 0.6).1, Some((0.0, crate::app::BLUE)));
    app.factory_flow.motion = true;
    app.online = false;
    assert_eq!(draw(&mut app, 0.8).1, None);
    app.online = true;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Pending;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationQueued;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].state_changed_unix_ms = crate::overview::now_ms();
    assert_eq!(draw(&mut app, 0.9).1.unwrap().1, crate::app::BLUE);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].state_changed_unix_ms = 1;
    let (waiting_row, waiting) = draw(&mut app, 1.0);
    let (_, waiting_later) = draw(&mut app, 1.1);
    assert_eq!(waiting_row, idle_row);
    assert_eq!(waiting.unwrap().1, crate::app::AMBER);
    assert_eq!(waiting_later.unwrap().1, crate::app::AMBER);
    assert_eq!(waiting.unwrap().0, 0.0);
    assert_eq!(waiting_later.unwrap().0, 0.0);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::TargetMainConfirmed;
    assert_eq!(draw(&mut app, 1.2).1, None);
}

#[test]
fn overview_navigation_distinguishes_questions_from_waiting_and_blocked_intents() {
    use crate::app::{AMBER, PURPLE, RED};
    use egui_phosphor::regular::{GEAR_SIX, CLOCK, QUESTION, WARNING_CIRCLE};

    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1360.0, 1000.0),
            )),
            events,
            ..Default::default()
        }, |ctx| app.draw_shell(ctx))
    };
    let overview_row = || -> egui::Rect {
        ctx.data(|d| d.get_temp(
            egui::Id::new(("test-project-navigation", Page::Overview)),
        )).unwrap()
    };
    let status_icons = |output: egui::FullOutput| {
        let row = overview_row();
        output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text)
                if matches!(text.galley.job.text.as_str(), GEAR_SIX | CLOCK | QUESTION | WARNING_CIRCLE)
                    && row.contains(text.pos) =>
            {
                let color = if text.galley.job.text == GEAR_SIX { text.fallback_color }
                    else { text.galley.job.sections[0].format.color };
                Some((text.galley.job.text.clone(), color))
            }
            _ => None,
        }).collect::<Vec<_>>()
    };

    assert_eq!(status_icons(draw(&mut app, vec![])), [(QUESTION.to_owned(), PURPLE)]);

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut other = s.tickets[0].clone();
    other.id = TicketId::new();
    other.execution_command = None;
    other.status = TicketState::Backlog;
    s.tickets.push(other);
    assert_eq!(status_icons(draw(&mut app, vec![])), [(QUESTION.to_owned(), PURPLE)]);

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[1].status = TicketState::HandoffBlocked;
    assert_eq!(status_icons(draw(&mut app, vec![])), [(WARNING_CIRCLE.to_owned(), RED)]);

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets.pop();
    for question in &mut s.questions {
        question.state = QuestionState::Answered;
    }
    s.tickets[0].status = TicketState::ImplementationQueued;
    s.commands[0].state = CommandState::Pending;
    assert_eq!(status_icons(draw(&mut app, vec![])), [(CLOCK.to_owned(), AMBER)]);

    // A finished proposal still awaits the user's explicit decision.
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
    s.tickets[0].status = TicketState::DiscussionNeedsDecision;
    let spec = s.commands[0].agent_spec.as_mut().unwrap();
    spec.discussion = true;
    spec.read_only = true;
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    app.settings.page = Page::Overview;
    let output = draw(&mut app, vec![]);
    let mut labels = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut labels);
    }
    assert!(!labels.iter().any(|label| label == crate::tr!("Diskussion: Umsetzung einreihen")));
    assert!(labels.iter().any(|label| label == crate::model::intent_status_label(TicketState::DiscussionNeedsDecision)));
    assert_eq!(status_icons(output), [(QUESTION.to_owned(), PURPLE)]);
    let row = overview_row();
    assert_hover_tooltip(&ctx, egui::pos2(row.right() - 26.0, row.center().y),
        crate::tr!("Antwort oder Entscheidung erforderlich"), |events| draw(&mut app, events));

    // Another queued intent must not turn a visible request for a reply into a gear.
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut queued = s.tickets[0].clone();
    queued.id = TicketId::new();
    queued.execution_command = None;
    queued.status = TicketState::Backlog;
    queued.routing_note.clear();
    s.tickets.push(queued);
    assert_eq!(status_icons(draw(&mut app, vec![])), [(QUESTION.to_owned(), PURPLE)]);

    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[1].status = TicketState::HandoffBlocked;
    assert_eq!(status_icons(draw(&mut app, vec![])), [(WARNING_CIRCLE.to_owned(), RED)]);

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets.pop();
    let command = &mut s.commands[0];
    command.state = CommandState::Pending;
    command.agent_progress = None;
    s.tickets[0].status = TicketState::DiscussionQueued;
    assert_eq!(status_icons(draw(&mut app, vec![])), [(CLOCK.to_owned(), AMBER)]);
}

#[test]
fn indexed_navigation_totals_do_not_depend_on_the_visible_page_or_search() {
    use crate::app::{BLUE,MUTED};
    use factory_protocol::desktop_reads::DirectsAttention;
    for size in [egui::vec2(820.0,560.0),egui::vec2(1360.0,900.0)] {
        let mut app=fixture();
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
        let project=app.settings.project.unwrap();
        app.navigation_counts=Some(factory_protocol::desktop_reads::NavigationCounts {
            overview_attention: Some(factory_protocol::desktop_reads::OverviewAttention::Blocked),
            overview_waiting_acceptance: false,
            overview_wait_yellow_at_ms: None,
            project_id:project,intents:123,drafts:4,
            sync_attention:true,working_sessions:9,activity_working:2,activity_open:1,working_agents:Some(5),
            directs_attention:Some(DirectsAttention::NeedsInput),directs_open:Some(42),
        });
        let ctx=app.backend.context().clone();
        for (page,search) in [(Page::Overview,""),(Page::Tasks,"unmatched"),
            (Page::Sessions,""),(Page::ProjectActivity,"")] {
            app.set_page(page);
            app.query=search.into();
            let attention = match page {
                Page::Overview => DirectsAttention::Idle,
                Page::Tasks => DirectsAttention::WorkingNeedsInput,
                Page::Sessions => DirectsAttention::Working,
                _ => DirectsAttention::NeedsInput,
            };
            let working = matches!(attention, DirectsAttention::Working | DirectsAttention::WorkingNeedsInput);
            let needs_input = matches!(attention, DirectsAttention::NeedsInput | DirectsAttention::WorkingNeedsInput);
            app.navigation_counts.as_mut().unwrap().directs_attention = Some(attention);
            let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
            // Deliberately unrelated list pages, including an empty search.
            if page!=Page::Overview {s.tickets.clear();s.commands.clear();s.questions.clear();}
            let draw = |app: &mut App, time| ctx.run(egui::RawInput {
                    screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,size)),
                    time: Some(time),
                    ..Default::default()
                },|ctx|app.draw_shell(ctx));
            for _ in 0..2 { let _ = draw(&mut app, 0.7); }
            let output = draw(&mut app, 0.7);
            let badges=|page|ctx.data(|d|d.get_temp::<Vec<(usize,egui::Color32)>>(
                egui::Id::new(("test-project-navigation-badges",page)))).unwrap();
            assert_eq!(badges(Page::Tasks),vec![(4,MUTED)]);
            assert_eq!(badges(Page::Sessions), if attention == DirectsAttention::Idle {
                vec![(42,MUTED)]
            } else { vec![] });
            let (row, plus) = ctx.data(|d| (
                d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", Page::Sessions))).unwrap(),
                d.get_temp::<egui::Rect>(egui::Id::new(("test-navigation-action", crate::tr!("+ Chat")))).unwrap(),
            ));
            let glyph = if attention == DirectsAttention::NeedsInput { egui_phosphor::regular::QUESTION } else { egui_phosphor::regular::GEAR_SIX };
            let color = if needs_input { crate::app::PURPLE } else { BLUE };
            let indicator_angle = |output: &egui::FullOutput| output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.job.text == glyph && row.contains_rect(text.visual_bounding_rect())
                        && text.visual_bounding_rect().right() < plus.left() => Some(text.angle),
                _ => None,
            });
            assert_eq!(indicator_angle(&output).is_some(), attention != DirectsAttention::Idle);
            if attention == DirectsAttention::Idle {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                    if text.galley.job.text == "42"
                        && row.contains_rect(text.visual_bounding_rect())
                        && text.visual_bounding_rect().right() < plus.left())));
            }
            if attention != DirectsAttention::Idle {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.text == glyph && (text.angle != 0.0) == working
                    && text.galley.job.sections.iter().all(|section| section.format.color == color)
                    && row.contains_rect(text.visual_bounding_rect())
                    && text.visual_bounding_rect().right() < plus.left())));
            }
            if working {
                let later = draw(&mut app, 0.9);
                assert_ne!(indicator_angle(&output), indicator_angle(&later),
                    "Working chat navigation gears must rotate between frames");
            }
            assert!(badges(Page::ProjectActivity).is_empty(),
                "Agent navigation uses per-agent actions instead of a numeric badge");
            assert_eq!(ctx.data(|d| d.get_temp::<Option<crate::overview::FactoryAttention>>(
                egui::Id::new("test-overview-navigation-attention"))).flatten(),
                Some(crate::overview::FactoryAttention::Blocked),
                "The Overview warning must survive unrelated and empty pages");
            if page==Page::Overview {
                assert!(app.backend.desktop_query_is_current(&factory_protocol::desktop_reads::ViewQuery {
                    view:"overview".into(),project:Some(project),navigation_project:Some(project),
                    overview_project:Some(project),..Default::default()
                }));
            }
        }
    }
}

#[test]
fn overview_attention_uses_the_requested_project_even_on_an_empty_indexed_page() {
    use crate::overview::FactoryAttention;
    use factory_protocol::desktop_reads::{OverviewAttention, ProjectPickerEntry};
    let mut app = fixture();
    let current = app.settings.project.unwrap();
    let other = ProjectId::new();
    let empty = ProjectId::new();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets.clear();
    snapshot.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
    app.project_picker = [
        (current, ProjectPickerEntry { overview_attention: Some(OverviewAttention::Working), ..Default::default() }),
        (other, ProjectPickerEntry { overview_attention: Some(OverviewAttention::Questions), overview_waiting_acceptance: true, has_logo: true, ..Default::default() }),
        (empty, ProjectPickerEntry::default()),
    ].into();
    assert_eq!(app.project_overview_attention(app.snapshot.as_deref(), current), Some(FactoryAttention::Working));
    assert_eq!(app.project_overview_attention(app.snapshot.as_deref(), other), Some(FactoryAttention::WaitingAcceptance));
    assert_eq!(app.project_overview_attention(app.snapshot.as_deref(), empty), None);
    app.online = false;
    assert_eq!(app.project_overview_attention(app.snapshot.as_deref(), other), None);
}

#[test]
fn sidebar_shows_only_intent_drafts_and_working_agents() {

    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project = s.projects[0].id;
    let worker = s.commands[0].clone();
    let mut add_run = |role: &str, state, phase| {
        let mut command = worker.clone();
        command.id = CommandId::new();
        command.state = state;
        command.agent_progress.as_mut().unwrap().phase = phase;
        let spec = command.agent_spec.as_mut().unwrap();
        spec.read_only = !role.is_empty();
        spec.role = role.into();
        let id = command.id;
        s.commands.push(command);
        id
    };
    let running = add_run("", CommandState::Accepted, AgentPhase::Running);
    add_run("", CommandState::Failed, AgentPhase::Failed);
    let answered = add_run("", CommandState::Succeeded, AgentPhase::Succeeded);
    for role in ["orchestrator", "supervisor", "memorizer"] {
        add_run(role, CommandState::Accepted, AgentPhase::Running);
        add_run(role, CommandState::Pending, AgentPhase::Starting);
        add_run(role, CommandState::Failed, AgentPhase::Failed); // archived
    }
    let mut preparation = worker.clone();
    preparation.id = CommandId::new();
    preparation.kind = CommandKind::PrepareWorkspace;
    preparation.state = CommandState::Failed;
    preparation.agent_progress = None;
    preparation.agent_spec = None;
    s.command_failed_unix_ms.insert(preparation.id, crate::overview::now_ms());
    s.streams[0].goal = "Orchestrator".into();
    s.commands.push(preparation);

    let mut question = s.questions[0].clone();
    question.id = QuestionId::new();
    question.state = QuestionState::Answered;
    s.questions.push(question.clone()); // partially answered group
    question.id = QuestionId::new();
    question.command_id = answered;
    s.questions.push(question.clone()); // archived group
    question.id = QuestionId::new();
    question.command_id = s.commands.iter().find(|c|
        c.agent_spec.as_ref().is_some_and(|spec| spec.role == "supervisor")
            && c.state == CommandState::Pending).unwrap().id;
    question.state = QuestionState::AnswerQueued; // open, even though no action is needed
    s.questions.push(question);

    s.tickets[0].execution_command = Some(running);
    let mut waiting = s.tickets[0].clone();
    waiting.id = TicketId::new();
    waiting.status = TicketState::Backlog;
    waiting.execution_command = None;
    waiting.routing_note = "Wartet auf erfolgreichen Abschluss der ausgewaehlten Session".into();
    s.tickets.push(waiting.clone());
    s.tickets.push(Ticket { id: TicketId::new(), status: TicketState::HandoffBlocked, ..waiting.clone() });
    s.tickets.push(Ticket { id: TicketId::new(), status: TicketState::Validating, ..waiting.clone() });
    for (draft, status, project_id) in [
        (true, TicketState::Draft, project),
        (false, TicketState::Cancelled, project),
        (false, TicketState::Validating, ProjectId::new()),
        (true, TicketState::Draft, ProjectId::new()),
    ] {
        s.tickets.push(Ticket { id: TicketId::new(), draft, status, project_id, ..waiting.clone() });
    }

    app.task_filter = TaskBucket::Archive.index();
    app.query = "does not match any current item".into();
    app.settings.page = Page::Overview;
    let ctx = app.backend.context().clone();
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 1200.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx)));
    }
    let output = output.unwrap();
    let mut width = None;
    for (page, expected) in [
        (Page::Tasks, &[(1, egui::Color32::WHITE)][..]),
        (Page::Sessions, &[][..]),
        (Page::ProjectActivity, &[][..]),
    ] {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-project-navigation", page)))).unwrap();
        assert_eq!(*width.get_or_insert(rect.width()), rect.width());
        let mut badges: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(t) if rect.contains(t.pos) => t.galley.job.text.parse::<usize>().ok()
                .map(|n| (t.pos.x, (n, t.galley.job.sections[0].format.color))),
            _ => None,
        }).collect();
        badges.sort_by(|(x, _), (other, _)| x.total_cmp(other));
        if page == Page::Tasks {
            let action = |label| ctx.data(|d| d.get_temp::<egui::Rect>(
                egui::Id::new(("test-navigation-action", label)),
            )).unwrap();
            let plus = action(crate::tr!("+ Intent"));
            assert!(rect.contains_rect(plus));
            assert_eq!(plus.x_range(), action(crate::tr!("+ Chat")).x_range());
            for (label, icon) in [
                (crate::tr!("+ Intent"), egui_phosphor::regular::PLUS),
                (crate::tr!("+ Chat"), egui_phosphor::regular::CHAT_CIRCLE),
            ] {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                    if text.galley.text() == icon && action(label).contains_rect(text.visual_bounding_rect()))));
            }
            for shape in &output.shapes {
                if let egui::Shape::Text(text) = &shape.shape {
                    if rect.contains(text.pos) && text.galley.text().parse::<usize>().is_ok() {
                        assert!(text.pos.x + text.galley.size().x <= plus.left());
                    }
                }
            }
            let page_before = app.page();
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 1200.0))),
                events: click_events(plus.center()), ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            assert!(matches!(app.dialog, Some(Dialog::Task(_))));
            assert_eq!(app.page(), page_before, "the add action must not navigate");
        }
        assert_eq!(badges.into_iter().map(|(_, badge)| badge).collect::<Vec<_>>(), expected, "{page:?}");
    }
    let project_rows = [Page::Sessions, Page::Tasks, Page::Overview, Page::ProjectActivity].map(|page| {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("test-project-navigation", page)),
        )).unwrap()
    });
    assert!(project_rows.windows(2).all(|rows| rows[0].bottom() < rows[1].top()));
    for page in [
        Page::Orchestrator,
        Page::Reviewer,
        Page::Merger,
        Page::Supervisor,
        Page::Memorizer,
    ] {
        assert!(ctx.data_mut(|d| d.get_temp::<egui::Rect>(
            egui::Id::new(("test-project-navigation", page)),
        )).is_none(), "{page:?} must not appear in the sidebar");
    }
}

#[test]
fn agents_dashboard_shows_all_roles_and_assigned_intent_counts() {
    let mut app = fixture();
    let ticket = &app.snapshot.as_ref().unwrap().tickets[0];
    let assignment = factory_protocol::project_agents::Assignment {
        id: ticket.id, title: "Assigned intent".into(), key: "TEST-42".into(), working: true,
    };
    let legacy = serde_json::from_value(serde_json::json!({"id": TicketId::new(), "title": "Legacy assignment"})).unwrap();
    crate::project_agents::set_test_data(&mut app, factory_protocol::project_agents::ProjectAgents {
        implementer: vec![assignment, legacy], ..Default::default()
    });
    app.set_page(Page::ProjectActivity);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360., 900.))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = draw(&mut app, vec![]);
    let mut text = Vec::new();
    let output = draw(&mut app, vec![]);
    for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
    use egui_phosphor::regular as icons;
    let card = |role: &'static str| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-agent-card", role)))).unwrap();
    for (role, icon) in [("Orchestrator", icons::FUNNEL_SIMPLE), ("Implementer", icons::PENCIL_SIMPLE),
        ("Reviewer", icons::SHIELD_CHECK), ("Integrator", icons::PLUGS_CONNECTED), ("Memorizer", icons::TRAY),
        ("Supervisor", icons::PULSE), ("Chats", icons::TERMINAL_WINDOW)] {
        assert!(text.iter().any(|label| label == role), "missing tile: {role}");
        assert!(text.iter().any(|label| label == icon), "missing icon: {role}");
    }
    assert!(text.iter().any(|label| label == "2 aktiv · im Rahmen eines Intents"));
    assert!(text.iter().any(|label| label == "0 aktiv · im Rahmen eines Intents"));
    let first = card("orchestrator");
    let second = card("implementer");
    let third = card("reviewer");
    for (rect, color) in [(first, design::SEPARATOR_COLOR), (second, crate::app::BLUE), (third, design::IDLE_AGENT_BORDER)] {
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(r) if r.rect == rect && r.stroke.color == color)),
            "missing border {color:?} at {rect:?}");
    }
    assert_eq!(first.top(), second.top());
    assert_eq!(second.top(), third.top());
    assert!((first.width() - second.width()).abs() < 1.0);
    assert!((second.left() - first.right() - design::FLOW_COLUMN_GAP).abs() < 1.0);
    assert!((third.left() - second.right() - design::FLOW_COLUMN_GAP).abs() < 1.0);
    assert!(card("merger").top() > first.bottom().max(second.bottom()).max(third.bottom()));

    let _ = draw(&mut app, click_events(second.left_center() + egui::vec2(6.0, 0.0)));
    let mut text = Vec::new();
    for shape in draw(&mut app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|label| label == "TEST-42: Assigned intent"));
    assert!(text.iter().any(|label| label == "Legacy assignment"));
}

#[test]
fn agent_navigation_activity_tracks_each_role_and_ignores_waiting_sessions() {
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let roles = ["merger", "orchestrator", "memorizer", "supervisor"];
    for (state, expected) in [("accepted", true), ("finalizing", true),
        ("pending", false), ("waiting_input", false), ("succeeded", false), ("failed", false)] {
        for role in roles {
            let root = CommandId::new();
            crate::project_agents::set_test_data(&mut app, ProjectAgents {
                sessions: vec![AgentSession { role: role.into(), root, latest: root,
                    state: state.into(), created_unix_ms: 1 }], ..Default::default()
            });
            assert_eq!(roles.map(|r| crate::project_agents::navigation_role_working(&app, project, r)),
                roles.map(|r| expected && role == r));
        }
    }
    app.online = false;
    assert_eq!(roles.map(|r| crate::project_agents::navigation_role_working(&app, project, r)), [false; 4]);
}

#[test]
fn agent_navigation_has_no_role_shortcuts_and_keeps_agents_page_accessible() {
    use factory_protocol::directs::{Direct, DirectState};
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let direct = Direct { queue_wait: None, decision_pending: false, id: CommandId::new(), reference: None,
        project_id: project, release_agent: true, state: DirectState::Open, created_unix_ms: 1,
        stream_id: None, selection: None, root_command_id: Some(root),
        current_command_id: Some(root), preparation_failed: false };
    Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.push(direct.clone());
    crate::project_agents::set_test_data(&mut app, ProjectAgents {
        sessions: vec![AgentSession { role: "engineer".into(), root, latest: root,
            state: "accepted".into(), created_unix_ms: 1 }], ..Default::default()
    });
    app.set_page(Page::Overview);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 750.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = draw(&mut app, vec![]);
    let agents: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-project-navigation", Page::ProjectActivity)))).unwrap();
    let sync: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-project-navigation", Page::Synchronization)))).unwrap();
    assert!(agents.top() > sync.bottom());
    for name in ["Integrator", "Orchestrator", "Memorizer", "Supervisor", "Engineer"] {
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-agent-navigation", name)))).is_none());
    }
    assert!(app.tabs.is_empty());
    let _ = draw(&mut app, click_events(agents.center()));
    assert_eq!(app.page(), Page::ProjectActivity);
}

#[test]
fn retired_engineer_is_absent_from_agent_cards_even_with_cached_sessions() {
    use factory_protocol::directs::{Direct, DirectState};
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let root=CommandId::new();
    let direct=Direct { queue_wait: None, decision_pending: false,id:CommandId::new(),reference:None,project_id:project,
        release_agent:true,state:DirectState::Open,created_unix_ms:1,stream_id:None,
        selection:None,root_command_id:Some(root),current_command_id:Some(root),preparation_failed:false};
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.push(direct.clone());
    let stale=CommandId::new();
    crate::project_agents::set_test_data(&mut app,ProjectAgents {sessions:vec![AgentSession {
        role:"engineer".into(),root:stale,latest:stale,state:"succeeded".into(),created_unix_ms:0,
    }],..Default::default()});
    app.set_page(Page::ProjectActivity);
    app.active_tab=0;
    let ctx=app.backend.context().clone();
    let draw=|app:&mut App,events|ctx.run(egui::RawInput {
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.0,750.0))),
        events,..Default::default()
    },|ctx|app.draw_shell(ctx));
    let _=draw(&mut app,vec![]);
    assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-agent-card","engineer")))).is_none());
    assert!(app.tabs.is_empty());
    let mut text=vec![];
    for shape in draw(&mut app,vec![]).shapes {shape_text(&shape.shape,&mut text);}
    assert!(!text.iter().any(|text| text == "Engineer"));
    assert!(!app.settings.pending.iter().any(|r|r.path.contains("/agents/engineer/")));
}

#[test]
fn engineer_survives_partial_snapshots_and_ignores_delayed_pre_clear_roots() {
    use factory_protocol::directs::{Direct,DirectState};
    use crate::backend::Event;
    let mut app=fixture();
    let project=app.settings.project.unwrap();
    let direct=Direct { queue_wait: None, decision_pending: false,id:CommandId::new(),reference:None,project_id:project,
        release_agent:true,state:DirectState::Open,created_unix_ms:1,stream_id:None,
        selection:None,root_command_id:None,current_command_id:None,preparation_failed:false};
    let snapshot=std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.event_cursor=10;
    snapshot.directs.push(direct.clone());
    app.open_direct(&direct);
    let mut partial=app.snapshot.as_ref().unwrap().as_ref().clone();
    partial.event_cursor=11;
    partial.directs.clear();
    app.backend.emit_for_test(Event::Snapshot(Ok(partial.clone())));
    app.receive();
    assert_eq!(app.snapshot.as_ref().unwrap().directs.len(),1);
    assert_eq!(app.snapshot.as_ref().unwrap().directs[0].id,direct.id);
    partial.event_cursor=9;
    let mut stale=direct.clone();
    stale.root_command_id=Some(CommandId::new());
    stale.current_command_id=stale.root_command_id;
    partial.directs=vec![stale];
    app.backend.emit_for_test(Event::Snapshot(Ok(partial)));
    app.receive();
    assert_eq!(app.tabs.len(),1);
    assert_eq!(app.tabs[0].root,direct.id);
    assert_eq!(app.snapshot.as_ref().unwrap().directs[0].root_command_id,None);
}

#[test]
fn agent_cleanup_rejections_are_visible_and_preserve_the_conversation() {
    use crate::app::ToastKind;
    use crate::backend::{Event, Failure};
    use factory_protocol::project_agents::DeleteSessions;
    for role in ["merger", "orchestrator", "memorizer", "supervisor"] {
        let mut app = fixture();
        let project = app.settings.project.unwrap();
        let root = CommandId::new();
        app.push_session_tab(project, root, role.into(), None);
        let error = "Factory HTTP 403: Projektzugriff verweigert.";
        let request = app.write("Cleanup", "POST",
            format!("/v1/projects/{project}/agents/{role}/cleanup"),
            serde_json::json!(DeleteSessions { request_id: RequestId::new() }));
        app.backend.emit_for_test(Event::Request(request,
            Err(Failure { message: error.into(), uncertain: false })));
        app.receive();
        assert!(app.notices.iter().any(|notice| notice.0 == error && notice.2 == ToastKind::Error),
            "{role}: a rejected cleanup must not silently disappear");
        assert!(app.action_errors.iter().any(|(_, message)| message.contains(error)));
        assert_eq!(app.tabs[0].root, root, "a rejected cleanup must retain its context");
        assert!(!app.settings.pending.iter().any(|pending| pending.id == request),
            "a definitive rejection must not be replayed automatically");
    }
}

#[test]
fn agent_cleanup_transport_failure_keeps_the_saved_request_for_automatic_retry() {
    use crate::backend::{Event, Failure};
    use factory_protocol::project_agents::DeleteSessions;
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let request = app.write("Integrator-Verlauf leeren", "POST",
        format!("/v1/projects/{project}/agents/merger/cleanup"),
        serde_json::json!(DeleteSessions { request_id: RequestId::new() }));
    let notices = app.notices.len();
    app.backend.emit_for_test(Event::Request(request,
        Err(Failure { message: "HTTP timeout".into(), uncertain: true })));
    app.receive();
    assert!(app.settings.pending.iter().any(|pending| pending.id == request));
    assert!(app.delivery_waiting(request));
    assert_eq!(app.notices.len(), notices, "automatic recovery is not a definitive rejection");
    assert!(app.action_errors.iter().any(|(_, message)| message.contains("HTTP timeout")));
}

#[test]
fn engineer_cleanup_snapshot_switches_the_open_tab_to_an_empty_session() {
    use factory_protocol::directs::{Direct, DirectState};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let root = CommandId::new();
    let mut direct = Direct { queue_wait: None, decision_pending: false, id: CommandId::new(), reference: None, project_id: project,
        release_agent: true, state: DirectState::Open, created_unix_ms: 10,
        stream_id: None, selection: None, root_command_id: Some(root),
        current_command_id: Some(root), preparation_failed: false };
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs.push(direct.clone());
    app.open_direct(&direct);
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
    app.tabs[0].archives.insert(root, vec![std::sync::Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 10,
        message: serde_json::json!({"id":"old-engineer-message","type":"user",
            "parts":[{"type":"text","text":"Alter Engineer-Verlauf"}]}),
    })]);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 750.0))),
            ..Default::default()
        }, |ctx| app.update(ctx));
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    assert!(draw(&mut app).iter().any(|text| text.contains("Alter Engineer-Verlauf")));
    direct.root_command_id = None;
    direct.current_command_id = None;
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).directs = vec![direct.clone()];
    assert!(!draw(&mut app).iter().any(|text| text.contains("Alter Engineer-Verlauf")),
        "cached messages from the deleted context must disappear from the actual transcript");
    let tab = &app.tabs[0];
    assert_eq!(tab.direct_id, Some(direct.id));
    assert_eq!(tab.root, direct.id, "the old archive must no longer be displayed");
}

#[test]
fn agent_session_actions_are_in_the_top_right_header() {
    use factory_protocol::project_agents::{AgentSession, ProjectAgents};
    let mut app = fixture();
    let sessions: Vec<_> = [(120_000, "waiting_input"), (60_000, "succeeded")].into_iter().map(|(created_unix_ms, state)| {
        let root = CommandId::new();
        AgentSession { role: "orchestrator".into(), root, latest: root, state: state.into(), created_unix_ms }
    }).collect();
    let first = sessions[0].root;
    let older = crate::model::timestamp(sessions[1].created_unix_ms);
    crate::project_agents::set_test_data(&mut app, ProjectAgents { sessions, ..Default::default() });
    app.set_page(Page::ProjectActivity);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, width, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 750.0))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let delete = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-agent-session-delete"))).unwrap();
    let choose = || rect(egui::Id::new("test-agent-session-choose"));
    let text = |output: egui::FullOutput| {
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };

    let _ = draw(&mut app, 1100.0, vec![]);
    let engineer = rect(egui::Id::new(("test-agent-card", "orchestrator")));
    let _ = draw(&mut app, 1100.0, click_events(engineer.left_center() + egui::vec2(6.0, 0.0)));
    assert_eq!(app.tabs[app.active_tab - 1].root, first);
    for width in [820.0, 1100.0] {
        let _ = draw(&mut app, width, vec![]);
        let title = rect(egui::Id::new("test-intent-title"));
        let more = rect(egui::Id::new("test-session-more"));
        assert!(title.right() < choose().left());
        assert!(choose().right() < delete().0.left() && delete().0.right() < more.left());
        assert_eq!(choose().center().y, more.center().y);
        assert_eq!(delete().0.center().y, more.center().y);
        assert!(delete().1);
    }
    app.online = false;
    let _ = draw(&mut app, 1100.0, vec![]);
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.tabs.len(), 1);
    app.online = true;
    app.active_tab = 1;
    let _ = draw(&mut app, 1100.0, vec![]);
    let _ = draw(&mut app, 1100.0, click_events(choose().center()));
    assert!(text(draw(&mut app, 1100.0, vec![])).contains(&older));
    egui::Popup::close_all(&ctx);
    let _ = draw(&mut app, 1100.0, vec![]);
    let _ = draw(&mut app, 1100.0, click_events(delete().0.center()));
    assert!(text(draw(&mut app, 1100.0, vec![])).iter().any(|label| {
        label == crate::tr!("Ältere beendete OpenCode-Sessions dieser Rolle werden dauerhaft gelöscht. Die aktuelle Session, laufende Arbeit und Intent-Logs bleiben erhalten.")
    }));
    let path = format!("/v1/projects/{}/agents/orchestrator/cleanup", app.tabs[app.active_tab - 1].project);
    assert!(!app.settings.pending.iter().any(|r| r.path == path));
    let confirm = rect(egui::Id::new("test-agent-session-confirm-cleanup"));
    let _ = draw(&mut app, 1100.0, click_events(confirm.center()));
    assert!(app.settings.pending.iter().any(|r| r.method == "POST" && r.path == path));
}

#[test]
fn agents_dashboard_wraps_into_fewer_columns_at_narrow_widths() {
    let mut app = fixture();
    app.set_page(Page::ProjectActivity);
    crate::project_agents::set_test_data(&mut app, Default::default());
    let project = app.settings.project;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, width, events| {
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1000.0))),
            events,
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| crate::project_agents::show(app, ui));
        })
    };
    let card = |role: &'static str| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-agent-card", role)))).unwrap();
    let roles = ["orchestrator", "implementer", "reviewer", "merger", "memorizer", "supervisor", "direct"];
    for (width, columns) in [(360.0, 1), (500.0, 2), (760.0, 3)] {
        let output = draw(&mut app, width, vec![]);
        let rects = roles.map(card);
        for row in rects.chunks(columns) {
            assert!(row.iter().all(|rect| rect.top() == row[0].top() && rect.right() <= width));
            assert!(row.windows(2).all(|pair| pair[0].right() < pair[1].left()));
        }
        assert!(rects[columns].top() > rects[0].bottom());
        let keyboards: Vec<_> = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == egui_phosphor::regular::KEYBOARD =>
                Some(text.pos + text.galley.mesh_bounds.center().to_vec2()),
            _ => None,
        }).collect();
        assert_eq!(keyboards.len(), 2);
        let inset = f32::from(design::FLOW_CARD_INSET);
        for role in ["implementer", "direct"] {
            let rect = card(role);
            let marker = keyboards.iter().find(|&&point| rect.contains(point)).expect(role);
            assert!((rect.right() - marker.x - inset - 9.0).abs() < 1.0);
            assert!((marker.y - rect.top() - inset - 12.0).abs() < 1.0);
        }
    }
    let _ = draw(&mut app, 760.0, click_events(card("direct").center()));
    assert_eq!(app.page(), Page::ProjectActivity);
    assert_eq!(app.settings.project, project);
    assert!(app.tabs.is_empty(), "the tile opens a picker, not a new session");
}

#[test]
fn agents_dashboard_counts_working_directs_and_opens_the_selected_session() {
    use factory_protocol::project_agents::{DirectAssignment, ProjectAgents};
    let mut app = fixture();
    let [first, second] = [CommandId::new(), CommandId::new()];
    let root = CommandId::new();
    crate::project_agents::set_test_data(&mut app, ProjectAgents {
        working_directs: Some(vec![
            DirectAssignment { id: first, root: None, reference: Some("YOLO-1".into()), title: None },
            DirectAssignment { id: second, root: Some(root), reference: Some("YOLO-2".into()), title: Some("Fix the build".into()) },
        ]), ..Default::default()
    });
    app.set_page(Page::ProjectActivity);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360., 900.))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let text = |output: egui::FullOutput| {
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    draw(&mut app, vec![]);
    assert!(text(draw(&mut app, vec![])).contains(&crate::tr!("{} in Arbeit", 2)));
    let card = rect(egui::Id::new(("test-agent-card", "direct")));
    draw(&mut app, click_events(card.left_center() + egui::vec2(6.0, 0.0)));
    let labels = text(draw(&mut app, vec![]));
    assert!(labels.contains(&format!("YOLO-1 · {}", crate::tr!("Chat"))));
    assert!(labels.iter().any(|label| label == "YOLO-2 · Fix the build"));
    assert!(app.tabs.is_empty());
    assert!(app.snapshot.as_ref().unwrap().directs.is_empty(), "the Agents snapshot doesn't need the Directs list");
    let row = rect(egui::Id::new(("test-working-direct", second)));
    draw(&mut app, click_events(row.center()));
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(second));
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
}

#[test]
fn legacy_activity_list_filters_the_selected_background_role() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut add = |role: &str| {
        let mut run = snapshot.commands[0].clone();
        run.id = CommandId::new();
        run.state = CommandState::Pending;
        let spec = run.agent_spec.as_mut().unwrap();
        spec.read_only = true;
        spec.role = role.into();
        let id = run.session_root();
        snapshot.commands.push(run);
        id
    };
    let [supervisor, memorizer, reviewer, orchestrator] =
        ["supervisor", "memorizer", "reviewer", "orchestrator"].map(&mut add);
    app.set_page(Page::ProjectActivity);
    let ctx = app.backend.context().clone();
    let mut render = |events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events,
        ..Default::default()
    }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| app.session_list(ui, Page::ProjectActivity)); });
    let count = |output: &egui::FullOutput, label: &str| output.shapes.iter().filter(|s|
        matches!(&s.shape, egui::epaint::Shape::Text(t) if t.galley.job.text == label)).count();
    let _ = render(vec![]);
    let initial = render(vec![]);
    assert_eq!(count(&initial, "Wartet auf Start"), 3);
    let row = |name, root| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((name, root))));
    let card = row("test-session-row", memorizer).unwrap();
    let title = row("test-session-row-title", memorizer).unwrap();
    for root in [supervisor, orchestrator] {
        let other = row("test-session-row", root).unwrap();
        assert_eq!((card.left(), card.right()), (other.left(), other.right()));
    }
    assert!(row("test-session-row", reviewer).is_none());
    assert!(card.contains_rect(title) && title.left() > card.left() + f32::from(design::FLOW_CARD_INSET));
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
    let search = rect("test-project-activity-search");
    let filter = rect("test-project-activity-filter");
    assert!(filter.left() >= search.right() && (filter.center().y - search.center().y).abs() < 2.0);
    let _ = render(click_events(filter.center()));
    let _ = render(vec![]);
    let pos = ctx.data_mut(|d| d.get_temp::<egui::Rect>(
        egui::Id::new(("test-section-filter-option", "Nach Rolle filtern", "Memorizer")),
    )).unwrap().center();
    let _ = render(vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
    ]);
    let _ = render(vec![
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    let filtered = render(vec![]);
    assert_eq!(count(&filtered, "Wartet auf Start"), 1);
    assert_eq!(count(&filtered, "Supervisor"), 0, "Supervisor must not appear after the popup closes");
    let card = row("test-session-row", memorizer).unwrap();
    let _ = render(click_events(card.left_center() + egui::vec2(6.0, 0.0)));
    assert_eq!(app.tabs[app.active_tab - 1].root, memorizer);
}

#[test]
fn legacy_indexed_activity_list_shows_totals_only_for_its_scope() {
    let mut app = fixture();
    app.set_page(Page::ProjectActivity);
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(factory_protocol::desktop_reads::CAPABILITY.into());
    let mut run = snapshot.commands[0].clone();
    run.state = CommandState::Pending;
    let spec = run.agent_spec.as_mut().unwrap();
    spec.role = "supervisor".into();
    spec.read_only = true;
    snapshot.commands = vec![run.clone()];

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events,
        ..Default::default()
    }, |ctx| { egui::CentralPanel::default().show(ctx, |ui| app.session_list(ui, Page::ProjectActivity)); });
    let tab = |index: usize| ctx.data(|d| d.get_temp::<(egui::Rect, bool, Option<usize>)>(
        egui::Id::new(("test-project-activity-bucket-tab", index)),
    )).unwrap();
    let assert_labels = |output: &egui::FullOutput, labels: [&str; 2]| {
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        for label in labels {
            assert!(text.iter().any(|t| t == label), "missing tab label: {label}");
        }
    };

    let _ = draw(&mut app, vec![]);
    assert_labels(&draw(&mut app, vec![]), ["Aktiv", "Verlauf"]);
    let query = factory_protocol::desktop_reads::ViewQuery {
        view: "sessions".into(), role: "activity".into(), project: app.settings.project,
        ..Default::default()
    };
    app.desktop_window = Some((query.clone(), None, None, vec![], None));
    app.activity_counts = Some(factory_protocol::desktop_reads::ActivityCounts { active: 32, archive: 67 });
    assert_labels(&draw(&mut app, vec![]), ["Aktiv (32)", "Verlauf (67)"]);
    assert_eq!((tab(0).1, tab(1).1), (true, false));
    let _ = draw(&mut app, click_events(tab(1).0.center()));
    assert!(app.sessions_closed);

    // The next scoped response contains only the archive page, not the open runs.
    run.state = CommandState::Succeeded;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands = vec![run];
    app.desktop_window = Some((factory_protocol::desktop_reads::ViewQuery { closed: true, ..query }, None, None, vec![], None));
    assert_labels(&draw(&mut app, vec![]), ["Aktiv (32)", "Verlauf (67)"]);
    assert_eq!((tab(0).1, tab(1).1), (false, true));
    app.query = "anderer Suchtext".into();
    assert_labels(&draw(&mut app, vec![]), ["Aktiv", "Verlauf"]);
    assert_eq!((tab(0).2, tab(1).2), (None, None));
}

#[test]
fn indexed_directs_show_both_server_totals_even_on_an_empty_page() {
    use factory_protocol::desktop_reads::{ActivityCounts, ViewQuery, CAPABILITY};

    let mut app = fixture();
    app.set_page(Page::Sessions);
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    snapshot.directs.clear();
    let query = ViewQuery {
        view: "sessions".into(), role: "directs".into(), project: app.settings.project,
        ..Default::default()
    };
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let frame = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        for shape in &frame.shapes {
            shape_text(&shape.shape, &mut text);
        }
        text
    };
    let assert_labels = |text: Vec<String>, labels: [&str; 2]| {
        for label in labels {
            assert!(text.iter().any(|t| t == label), "missing Directs tab label: {label}");
        }
    };
    let _ = draw(&mut app);
    assert_labels(draw(&mut app), ["Offen", "Archiviert"]);
    app.desktop_window = Some((query.clone(), None, None, vec![], None));
    app.direct_counts = Some(ActivityCounts { active: 32, archive: 67 });
    assert_labels(draw(&mut app), ["Offen (32)", "Archiviert (67)"]);

    app.sessions_closed = true;
    assert_labels(draw(&mut app), ["Offen (32)", "Archiviert (67)"]);
    app.desktop_window = Some((ViewQuery { closed: true, ..query }, None, None, vec![], None));
    assert_labels(draw(&mut app), ["Offen (32)", "Archiviert (67)"]);
    app.query = "another search".into();
    assert_labels(draw(&mut app), ["Offen", "Archiviert"]);
}

#[test]
fn return_to_draft_confirmation_stays_compact() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.dialog = Some(Dialog::form(
        crate::tr!("Zurück zum Entwurf"),
        crate::tr!("Session und Worktree werden endgültig verworfen. Prompt, Anhänge und bereits integrierte Ergebnisse bleiben erhalten. Noch nicht gestartete Folge-Intents werden neu zugeordnet."),
        "POST", format!("/v1/tasks/{}/return-to-draft", TicketId::new()), json!({}),
    ));
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(875.0, 1044.0))),
            ..Default::default()
        }, |ctx| app.draw_dialog(ctx)));
    }
    let confirm: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-inbox-draft-confirm"))).unwrap();
    let title = output.unwrap().shapes.into_iter().find_map(|s| match s.shape {
        egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Zurück zum Entwurf") => Some(text.pos),
        _ => None,
    }).unwrap();
    assert!(confirm.bottom() - title.y < 235.0, "confirmation footer is too far from the title");
    assert!(app.settings.pending.is_empty());
}

#[test]
fn session_intent_actions_confirm_in_compact_dialogs_before_sending() {
    for size in [egui::vec2(680.0, 480.0), egui::vec2(1440.0, 1000.0)] {
        for action in [IntentAction::Requeue, IntentAction::Implement, IntentAction::Validate, IntentAction::Merge] {
            let mut app = fixture();
            app.online = true;
            let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
            s.server_capabilities.push(INTENT_ACTION_CAPABILITY.into());
            s.questions.clear();
            let command = &mut s.commands[0];
            let root = command.id;
            command.state = CommandState::Succeeded;
            command.agent_spec.as_mut().unwrap().defer_publication = true;
            let mut agent = command.agent_progress.clone().unwrap();
            agent.phase = AgentPhase::Succeeded;
            agent.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot ready");
            command.result = Some(CommandOutput::Agent { agent });
            let ticket = &mut s.tickets[0];
            ticket.execution_command = Some(root);
            ticket.status = if matches!(action, IntentAction::Validate | IntentAction::Merge) {
                TicketState::ValidationBlocked
            } else { TicketState::RecoveryQueued };
            let (id, revision) = (ticket.id, ticket.revision);
            ticket.key = "YOLO-103".into();
            app.view_intent(id);
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
            let menu_id = egui::Id::new(("test-session-intent-action", action as u8));
            let open = |app: &mut App| {
                for _ in 0..3 { let _ = draw(app, vec![]); }
                ctx.data_mut(|d| d.remove::<(egui::Rect, bool)>(menu_id));
                let _ = draw(app, click_events(rect("test-session-more").center()));
                let _ = draw(app, vec![]);
                let (item, enabled) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(menu_id)).expect("Expected open actions menu");
                assert!(enabled, "{action:?}");
                let _ = draw(app, vec![egui::Event::PointerMoved(item.center())]);
                let (item, _) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(menu_id)).unwrap();
                let [moved, press, release]: [_; 3] = click_events(item.center()).try_into().unwrap();
                let _ = draw(app, vec![moved, press]);
                let _ = draw(app, vec![release]);
            };
            for _ in 0..3 { let _ = draw(&mut app, vec![]); }
            assert!(ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(menu_id)).is_none());
            open(&mut app);
            let Some(Dialog::Form(form)) = &app.dialog else { panic!("Expected {action:?} confirmation"); };
            if action == IntentAction::Merge {
                assert!(form.title.ends_with(" · YOLO-103"), "{}", form.title);
            }
            let modal = egui::Id::new(("factory-form", form.id));
            let _ = draw(&mut app, vec![]);
            let confirm = rect("test-session-intent-action-confirm");
            let (body, scroll) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(modal.with("test-confirmation-body"))).unwrap();
            let bounds = ctx.memory(|m| m.area_rect(modal)).unwrap();
            let close = rect("test-dialog-close-rect");
            assert!(!scroll && bounds.width() <= 491.0 && bounds.height() < 290.0,
                "{size:?} {action:?}: {bounds:?}, {body:?}, {close:?}, {confirm:?}");
            assert!(bounds.contains_rect(close) && bounds.contains_rect(confirm) && close.bottom() < body.top());
            assert!((12.0..=44.0).contains(&(confirm.top() - body.bottom())));
            assert!((20.0..=36.0).contains(&(bounds.bottom() - confirm.bottom())));
            assert!(app.settings.pending.is_empty());
            let _ = draw(&mut app, vec![]);
            let _ = draw(&mut app, click_events(rect("test-dialog-close-rect").center()));
            assert!(app.dialog.is_none());
            assert_eq!(app.tabs[app.active_tab - 1].root, root);
            assert!(app.settings.pending.is_empty());
            open(&mut app);
            assert!(matches!(app.dialog, Some(Dialog::Form(_))), "{size:?} {action:?}: menu did not reopen confirmation");
            for _ in 0..2 { let _ = draw(&mut app, vec![]); }
            let point = rect("test-session-intent-action-confirm").center();
            let _ = draw(&mut app, vec![egui::Event::PointerMoved(point)]);
            let _ = draw(&mut app, click_events(point));
            let [request] = app.settings.pending.as_slice() else { panic!("{size:?} {action:?}: expected one confirmed write"); };
            assert_eq!(request.path, format!("/v1/tasks/{id}/action"));
            let body: RunIntentAction = serde_json::from_value(request.body.clone()).unwrap();
            assert_eq!((body.action, body.expected_revision), (action, revision));
            let request_id = request.id;
            if action == IntentAction::Merge {
                app.in_flight.insert(request_id);
                let Some(Dialog::Form(form)) = &app.dialog else { panic!("Expected loading confirmation"); };
                let modal = egui::Id::new(("factory-form", form.id));
                let _ = draw(&mut app, vec![]);
                assert_eq!(rect("test-dialog-loading-overlay"), ctx.memory(|m| m.area_rect(modal)).unwrap());
                let _ = draw(&mut app, click_events(rect("test-dialog-close-rect").center()));
                assert!(matches!(app.dialog, Some(Dialog::Form(_))));
            }
        }
    }
}

#[test]
fn accepted_draft_reset_moves_the_problem_to_archive_before_runner_confirmation() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].status = TicketState::RecoveryQueued;
    s.streams[0].status = StreamState::Blocked;
    s.questions.clear();
    let command = &mut s.commands[0];
    command.state = CommandState::Failed;
    let progress = command.agent_progress.as_mut().unwrap();
    progress.phase = AgentPhase::Failed;
    progress.summary = "Implementation failed".into();
    command.result = Some(CommandOutput::Agent { agent: progress.clone() });
    let project = s.projects[0].id;
    let ticket = s.tickets[0].id;
    let command = &s.commands[0];
    s.intent_problems.push(IntentProblem {
        ticket_id: ticket, command_id: command.id, reason: "Implementation failed".into(), solution: None, mcp: None,
    });
    assert_eq!(active_intent_problems(s, project).count(), 1);
    assert_eq!(intent_problems_for_status(s, project, true).count(), 0);
    s.draft_resets.push(DraftReset {
        request_id: RequestId::new(), ticket_id: ticket, command_id: command.id, root_id: command.session_root(),
        stream_id: command.stream_id, ownership_epoch: command.ownership_epoch, merger_commands: vec![],
    });
    assert_eq!(active_intent_problems(s, project).count(), 0);
    assert_eq!(intent_problems_for_status(s, project, true).count(), 1);
    s.draft_resets.clear();
    s.tickets[0].draft = true;
    s.tickets[0].status = TicketState::Draft;
    s.tickets[0].execution_command = None;
    assert_eq!(active_intent_problems(s, project).count(), 0);
    assert_eq!(intent_problems_for_status(s, project, true).count(), 1);
}

#[test]
fn list_scroll_anchors_are_scoped_before_a_new_server_page_arrives() {
    let mut app=fixture();
    assert!(app.desktop_window.is_none());
    app.set_page(Page::Sessions);
    let sessions=app.desktop_scroll_scope();
    app.set_page(Page::ProjectActivity);
    assert_ne!(app.desktop_scroll_scope(),sessions);
    let activity=app.desktop_scroll_scope();
    app.query="new filter".into();
    assert_ne!(app.desktop_scroll_scope(),activity);
}

#[test]
fn intent_and_session_lists_show_neutral_observed_token_badges() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let worker = snapshot.commands[0].clone();
    snapshot.tickets[0].execution_command = Some(worker.id);
    snapshot.token_totals.by_execution.insert(worker.id, 1);
    let ticket_id=snapshot.tickets[0].id;
    snapshot.token_totals.by_intent.insert(ticket_id,1234);
    snapshot.token_totals.by_session.insert(worker.id, 5678);
    for (role, tokens) in [("orchestrator", 42), ("supervisor", 0), ("memorizer", 81)] {
        let mut command = worker.clone();
        command.id = CommandId::new();
        // These are independent role sessions, not competing current agents
        // on one stream (whose winner otherwise depends on random UUID order).
        let mut stream = snapshot.streams[0].clone();
        stream.id = StreamId::new();
        stream.ticket_ids.clear();
        command.stream_id = stream.id;
        snapshot.streams.push(stream);
        let spec = command.agent_spec.as_mut().unwrap();
        spec.read_only = true;
        spec.role = role.into();
        snapshot.token_totals.by_session.insert(command.id, tokens);
        snapshot.commands.push(command);
    }
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 900.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let muted = crate::app::MUTED;
    for (page, labels, foreground, background) in [
        // Token pills on Intent cards use high-contrast text over a neutral fill.
        (Page::Tasks, &["1.234 Tks"][..], crate::design::FLOW_STATUS_TEXT, crate::design::pill_fill(muted)),
    ] {
        app.set_page(page);
        let _ = draw(&mut app);
        let frame = draw(&mut app);
        let mut text = vec![];
        for shape in &frame.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert_eq!(text.iter().filter(|s| s.ends_with(" Tks")).count(), labels.len());
        for &label in labels {
            let bounds = frame.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.job.text == label
                    && text.galley.job.sections[0].format.color == foreground =>
                    Some(text.galley.rect.translate(text.pos.to_vec2())),
                _ => None,
            }).unwrap_or_else(|| panic!("Missing {label} in the expected text color on {page:?}"));
            let pill = frame.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == background && rect.rect.contains_rect(bounds) => Some(rect.rect),
                _ => None,
            }).unwrap_or_else(|| panic!("Missing neutral badge behind {label} on {page:?}"));
            assert!(!frame.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.text() == egui_phosphor::regular::MINUS
                    && pill.contains(text.visual_bounding_rect().center()))));
        }
    }
    app.set_page(Page::Tasks);
    for tokens in [None, Some(0)] {
        let totals = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).token_totals.by_intent;
        totals.remove(&ticket_id);
        totals.extend(tokens.map(|tokens| (ticket_id, tokens)));
        let _ = draw(&mut app);
        let mut text = vec![];
        for shape in draw(&mut app).shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert_eq!(text.iter().any(|s| s=="0 Tks"),tokens==Some(0));
        assert!(!text.iter().any(|s| s.ends_with(" Tks") && s!="0 Tks"));
    }
}

#[test]
fn completed_intent_lists_keep_lifetime_tokens_without_an_execution_pointer() {
    for status in [TicketState::Done,TicketState::Cancelled] {
        let mut app=fixture();
        let s=Arc::make_mut(app.snapshot.as_mut().unwrap());
        s.questions.clear();
        s.tickets[0].status=status;
        s.tickets[0].execution_command=None;
        let id=s.tickets[0].id;
        s.token_totals.by_intent.insert(id,987654);
        assert_eq!(task_tokens(s,&s.tickets[0]),Some(987654));
        app.settings.page=Page::Tasks;
        app.task_filter=TaskBucket::Archive.index();
        let ctx=app.backend.context().clone();
        let mut text=vec![];
        for _ in 0..3 {
            let frame=ctx.run(egui::RawInput {
                screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.0,800.0))),
                ..Default::default()
            },|ctx|app.draw_shell(ctx));
            text.clear();
            for shape in &frame.shapes {shape_text(&shape.shape,&mut text);}
        }
        assert!(text.iter().any(|label|label=="987.654 Tks"),"{status:?}: {text:?}");
    }
}

#[test]
fn task_pill_reflects_orchestration_before_worker_execution() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    let mut ticket = snapshot.tickets[0].clone();
    snapshot.streams[0].ticket_ids.clear();
    ticket.execution_command = None;
    ticket.status = TicketState::Backlog;
    for (note, state) in [
        ("Wartet auf Orchestrator", TicketState::Backlog),
        ("Wartet auf laufenden Orchestrator", TicketState::Backlog),
        ("Orchestrator wird vorbereitet", TicketState::DispatchPreparing),
        ("Orchestrator entscheidet ueber die Session", TicketState::Dispatching),
        ("Orchestrator wartet: Im Ausführungsprofil fehlt ein Modell", TicketState::DispatchBlocked),
        ("Orchestrator-Vorbereitung fehlgeschlagen; siehe Diagnose", TicketState::DispatchRetry),
        ("Orchestrator wartet: Weitere Informationen nötig", TicketState::DispatchWaiting),
    ] {
        ticket.routing_note = note.into();
        ticket.status = state;
        assert_eq!(task_status(&snapshot, &ticket), state.label_de(), "{note}");
    }
    snapshot.projects[0].paused = true;
    assert_eq!(task_status(&snapshot, &ticket), TicketState::DispatchWaiting.label_de());
    snapshot.projects[0].paused = false;
    ticket.execution_command = Some(snapshot.commands[0].id);
    snapshot.commands[0].state = CommandState::Pending;
    snapshot.commands[0].agent_progress = None;
    snapshot.questions.clear();
    ticket.status = TicketState::ImplementationStarting;
    assert_eq!(task_status(&snapshot, &ticket), TicketState::ImplementationStarting.label_de());
    snapshot.commands[0].kind = CommandKind::PrepareWorkspace;
    snapshot.commands[0].state = CommandState::Succeeded;
    ticket.status = TicketState::ImplementationPreparing;
    assert_eq!(task_status(&snapshot, &ticket), TicketState::ImplementationPreparing.label_de());
}

#[test]
fn implementation_startup_labels_follow_the_assigned_command_only() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    snapshot.questions.clear();
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::ImplementationPreparing;
    let cmd = &mut snapshot.commands[0];
    ticket.execution_command = Some(cmd.id);
    cmd.kind = CommandKind::PrepareWorkspace;
    cmd.state = CommandState::Pending;
    cmd.agent_progress = None;
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]).as_deref(), Some(crate::tr!("Warte auf Runner")));
    let cmd = &mut snapshot.commands[0];
    cmd.state = CommandState::Accepted;
    cmd.agent_progress = Some(factory_protocol::directs::startup_progress(cmd, "fetch", ""));
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]).as_deref(), Some(crate::tr!("Aktualisiere Git-Stand")));
    let cmd = &mut snapshot.commands[0];
    cmd.kind = CommandKind::RunAgent;
    cmd.agent_spec.as_mut().unwrap().role = "implementer".into();
    cmd.agent_progress = Some(factory_protocol::directs::startup_progress(cmd, "mcp_wait", "GitHub"));
    snapshot.tickets[0].status = TicketState::InProgress;
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]), Some(crate::tr!("Warte auf MCP: {}", "GitHub")));
    snapshot.tickets[0].status = TicketState::ImplementationWaitingRunner;
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]), None);
    snapshot.tickets[0].status = TicketState::InProgress;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]), None);
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Starting;
    snapshot.tickets[0].execution_command = Some(CommandId::new());
    assert_eq!(implementation_startup_label(&snapshot, &snapshot.tickets[0]), None);
}

#[test]
fn abbreviated_question_shows_loading_not_an_unsupported_format() {
    let app=fixture();
    let mut question=app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.kind=QuestionKind::Form;
    for payload in [
        serde_json::json!({"_factory_metadata_only":true,"questions":[{"header":"Title","question":"Choose"}]}),
        serde_json::json!({"questions":[{"header":"Title","question":"Choose"}]}),
    ] {
        question.external.payload=payload;
        assert!(question_metadata_only(&question));
        let ctx=egui::Context::default();
        let output=ctx.run(Default::default(),|ctx|{
            egui::CentralPanel::default().show(ctx,|ui|{
                crate::conversation::question(ui,&question,None);
            });
        });
        let mut labels=vec![];
        for shape in &output.shapes {shape_text(&shape.shape,&mut labels);}
        assert!(labels.iter().any(|label|label.contains("Frage wird geladen")));
        assert!(!labels.iter().any(|label|label.contains("Frageformat")));
    }
}

#[test]
fn implementation_label_requires_running_evidence_and_manual_idle_is_discussion() {
    let app=fixture();
    let mut s=(*app.snapshot.unwrap()).clone();
    s.questions.clear();
    s.tickets[0].status=TicketState::InProgress;
    s.tickets[0].routing_note.clear();
    let id=s.commands[0].id;
    s.tickets[0].execution_command=Some(id);
    for (state,phase,status) in [
        (CommandState::Pending,AgentPhase::Starting,TicketState::ImplementationQueued),
        (CommandState::Accepted,AgentPhase::Starting,TicketState::ImplementationStarting),
        (CommandState::Accepted,AgentPhase::Running,TicketState::InProgress),
        (CommandState::Accepted,AgentPhase::WaitingInput,TicketState::ImplementationNeedsReply),
        (CommandState::Accepted,AgentPhase::Finalizing,TicketState::InProgress),
        (CommandState::Succeeded,AgentPhase::Succeeded,TicketState::Review),
        (CommandState::Failed,AgentPhase::Failed,TicketState::RecoveryQueued),
    ] {
        s.commands[0].state=state;
        s.commands[0].agent_progress.as_mut().unwrap().phase=phase;
        s.tickets[0].status = status;
        assert_eq!(task_display_status(&s,&s.tickets[0]),status.label_de());
    }
    s.commands[0].state=CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase=AgentPhase::Succeeded;
    s.manual_sessions.push(s.commands[0].session_root());
    s.tickets[0].status = TicketState::DiscussionNeedsDecision;
    assert_eq!(task_display_status(&s,&s.tickets[0]),TicketState::DiscussionNeedsDecision.label_de());
}

#[test]
fn failed_attempt_does_not_label_the_intent_as_failed() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    snapshot.questions.clear();
    snapshot.commands[0].state = CommandState::Failed;
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    assert_eq!(task_display_status(&snapshot, &snapshot.tickets[0]), TicketState::RecoveryQueued.label_de());

    snapshot.commands[0].agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    snapshot.tickets[0].status = TicketState::IntegrationQueued;
    assert_eq!(task_display_status(&snapshot, &snapshot.tickets[0]), TicketState::IntegrationQueued.label_de());
}

#[test]
fn orchestrator_preparation_failure_is_listed_without_a_native_session() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project = s.projects[0].id;
    s.streams[0].goal = "Orchestrator".into();
    let c = &mut s.commands[0];
    c.kind = CommandKind::PrepareWorkspace;
    c.state = CommandState::Failed;
    c.agent_spec = None;
    c.agent_progress = None;
    c.result = Some(CommandOutput::WorkspaceError { workspace_error: "OpenCode unavailable".into() });
    let command = c.clone();
    assert_eq!(sessions_for_page(s, project, Page::Orchestrator), [command.clone()]);
    assert_eq!(session_title(s, &command), "Orchestrator-Vorbereitung");
    assert!(sessions_for_page(s, project, Page::Sessions).is_empty());
    assert!(sessions_for_page(s, project, Page::Supervisor).is_empty());
}

#[test]
fn orchestrator_failures_archive_one_hour_after_failure_not_creation() {
    let app = fixture();
    let mut snapshot = (*app.snapshot.unwrap()).clone();
    let mut command = snapshot.commands[0].clone();
    command.state = CommandState::Failed;
    command.created_unix_ms = 1;
    snapshot.command_failed_unix_ms.insert(command.id, 7_200_000);
    let manual = Default::default();
    for kind in [CommandKind::RunAgent, CommandKind::PrepareWorkspace] {
        command.kind = kind;
        assert!(!session_archived_for_page(&snapshot, &command, Page::Orchestrator, 10_799_999, &manual));
        assert!(session_archived_for_page(&snapshot, &command, Page::Orchestrator, 10_800_000, &manual));
    }
    assert!(session_archived_for_page(&snapshot, &command, Page::Supervisor, 7_200_000, &manual));
}

#[test]
fn orchestrator_archive_button_moves_only_project_failures_independent_of_search() {
    let mut app = fixture();
    app.set_page(Page::Orchestrator);
    app.sessions_closed = false;
    app.query = "absichtlich kein Treffer".into();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.streams[0].goal = "Orchestrator".into();
    let now = crate::overview::now_ms();
    let mut running = s.commands[0].clone();
    running.id = CommandId::new();
    running.agent_spec.as_mut().unwrap().read_only = true;
    running.agent_spec.as_mut().unwrap().role = "orchestrator".into();
    let mut failed = running.clone();
    failed.id = CommandId::new();
    failed.state = CommandState::Failed;
    let mut prep = failed.clone();
    prep.id = CommandId::new();
    prep.kind = CommandKind::PrepareWorkspace;
    prep.agent_spec = None;
    let mut other = failed.clone();
    other.id = CommandId::new();
    let mut other_stream = s.streams[0].clone();
    other_stream.id = StreamId::new();
    other_stream.project_id = ProjectId::new();
    other.stream_id = other_stream.id;
    s.streams.push(other_stream);
    for c in [&failed, &prep, &other] {
        s.command_failed_unix_ms.insert(c.id, now);
    }
    // The automatic evaluation is already history; only preparation needs this action.
    let expected = [prep.id].into_iter().collect();
    s.commands.extend([running, failed, prep, other]);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, size, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect = |name| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
    let count = |index| ctx.data_mut(|d| {
        d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new(("test-controller-bucket-tab", index)))
    }).unwrap().2;
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for _ in 0..4 { let _ = draw(&mut app, size, vec![]); }
        let action = rect("test-controller-action");
        let search = rect("test-controller-search");
        assert!(action.right() <= search.left() || action.bottom() <= search.top());
        assert_eq!([count(0_usize), count(1_usize)], [Some(2), Some(1)]);
    }
    let size = egui::vec2(1360.0, 900.0);
    let _ = draw(&mut app, size, click_events(rect("test-controller-action").center()));
    assert_eq!(app.settings.archived_orchestrator_failures, expected);
    assert!(app.settings_dirty);
    assert!(app.settings.pending.is_empty());
    let _ = draw(&mut app, size, vec![]);
    assert_eq!([count(0_usize), count(1_usize)], [Some(1), Some(2)]);
    let restored: crate::persistence::Settings = serde_json::from_value(serde_json::to_value(&app.settings).unwrap()).unwrap();
    assert_eq!(restored.archived_orchestrator_failures, expected);
}

#[test]
fn choice_tile_centers_icons_and_wrapped_labels_inside_their_own_bounds() {
    let app = fixture();
    let ctx = app.backend.context().clone();
    for side in [180.0, 252.0] {
        for label in ["Neues Projekt", "Lokalen Ordner importieren", "New project", "Import a local folder"] {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 480.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::design::choice_tile(ui, side, egui_phosphor::regular::FOLDER_SIMPLE, label, None);
                });
            });
            let (tile, icon, title) = ctx.data_mut(|data| data.get_temp::<(egui::Rect,egui::Rect,egui::Rect)>(
                egui::Id::new(("test-choice-tile-content", label)))).unwrap();
            assert!(tile.shrink(16.0).contains_rect(icon), "{label}: {tile:?} {icon:?}");
            assert!(tile.shrink(16.0).contains_rect(title), "{label}: {tile:?} {title:?}");
            assert!((icon.center().x - tile.center().x).abs() <= 1.0, "{label}");
            assert!((title.center().x - tile.center().x).abs() <= 1.0, "{label}");
            assert!((icon.union(title).center().y - tile.center().y).abs() <= 1.0, "{label}");
            assert!((title.top() - icon.bottom() - 16.0).abs() <= 1.0, "{label}");
        }
    }
}

#[test]
fn project_choice_uses_two_square_tiles_without_explanatory_text() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        app.project_editor(None);
        let ctx = app.backend.context().clone();
        for _ in 0..3 {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| { app.draw_dialog(ctx); });
            let new = ctx.data_mut(|data| data.get_temp::<egui::Rect>(
                egui::Id::new("test-project-kind-new"))).unwrap();
            let import = ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
                egui::Id::new("test-project-kind-import"))).unwrap().0;
            assert!((new.width() - new.height()).abs() <= 1.0, "{new:?}");
            assert!((import.width() - import.height()).abs() <= 1.0, "{import:?}");
            assert!((new.size() - import.size()).length() <= 1.0);
            assert!((new.top() - import.top()).abs() <= 1.0);
            assert!((import.left() - new.right() - 16.0).abs() <= 1.0);
            for shape in &output.shapes {
                if let egui::epaint::Shape::Text(text) = &shape.shape {
                    assert!(!text.galley.job.text.contains("Wie möchtest"));
                    assert!(!text.galley.job.text.contains("Mit einem leeren"));
                    assert!(!text.galley.job.text.contains("Einen vorhandenen"));
                }
            }
        }
    }
}

#[test]
fn project_import_choice_picks_a_folder_and_skips_the_local_copy_step() {
    let directory = tempfile::tempdir().unwrap();
    let canonical = directory.path().canonicalize().unwrap();
    std::fs::write(directory.path().join("existing.txt"), "keep").unwrap();
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(
        factory_protocol::project_sync::TARGETS_CAPABILITY.into());
    app.project_editor(None);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 650.0))),
        events, ..Default::default()
    }, |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); });
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let (pick, enabled) = ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
        egui::Id::new("test-project-kind-import"))).unwrap();
    assert!(enabled);
    let _ = render(&mut app, click_events(pick.center()));
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
    assert_eq!(form.body["_create_kind"], "import_pick");
    form.complete_project_import_picker(None);
    let _ = render(&mut app, vec![]);
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
    assert!(form.body["_create_kind"].is_null(), "Cancelling must return to the choice");
    form.body["_create_kind"] = json!("import_pick");
    form.complete_project_import_picker(Some(directory.path().to_str().unwrap().into()));
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
    assert_eq!(form.body["_create_kind"], "import");
    assert!(!form.body["name"].as_str().unwrap().is_empty());
    form.body["name"] = json!("Imported project");
    form.body["key"] = json!("IMP");
    for _ in 0..2 { let _ = render(&mut app, vec![]); }
    let (forward, enabled) = ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
        egui::Id::new("test-project-create-forward"))).unwrap();
    assert!(enabled);
    let _ = render(&mut app, click_events(forward.center()));
    let request = app.settings.pending.iter().find(|request| request.path == "/v1/projects").unwrap().clone();
    assert!(request.import_existing);
    assert_eq!(request.local_copy_path.as_deref(), canonical.to_str());
    assert!(request.body.get("_create_kind").is_none());
    assert!(!directory.path().join(".git").exists(), "Do not mutate folders before Factory confirmation");
    app.dialog = None;
    app.settings = serde_json::from_slice(&serde_json::to_vec(&app.settings).unwrap()).unwrap();
    let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
    project.id = ProjectId::new();
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(project))));
    app.receive();
    let copy = app.settings.local_copies.iter().find(|copy| copy.project == project.id).unwrap();
    assert!(copy.import_existing);
    assert_eq!(copy.path, canonical.to_str().unwrap());
}

#[test]
fn project_creation_wizard_sends_only_after_both_steps_and_retains_the_local_copy_receipt() {
    for with_copy in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let copy_path = directory.path().join("my-project");
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(
            factory_protocol::project_sync::TARGETS_CAPABILITY.into());
        app.project_editor(None);
        let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
        form.body["_create_kind"] = json!("new");
        form.body["name"] = json!("My project");
        form.body["key"] = json!("mine");
        form.body["runner_mapping"] = json!(ProjectRunnerMapping::Runner(RunnerId::new()));
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 650.0))),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        for _ in 0..3 { let _ = render(&mut app, vec![]); }
        let forward = || ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
            egui::Id::new("test-project-create-forward"))).unwrap();
        assert!(forward().1);
        let _ = render(&mut app, click_events(forward().0.center()));
        assert!(app.settings.pending.is_empty(), "Next must not create anything");
        for _ in 0..2 { let _ = render(&mut app, vec![]); }
        let back: egui::Rect = ctx.data_mut(|data| data.get_temp::<Option<egui::Rect>>(
            egui::Id::new("test-project-create-back"))).unwrap().unwrap();
        let _ = render(&mut app, click_events(back.center()));
        let Dialog::Form(form) = app.dialog.as_ref().unwrap() else { unreachable!() };
        assert_eq!(form.body["name"], "My project");
        assert_eq!(form.body["key"], "mine");
        for _ in 0..2 { let _ = render(&mut app, vec![]); }
        let _ = render(&mut app, click_events(forward().0.center()));
        for _ in 0..2 { let _ = render(&mut app, vec![]); }
        if with_copy {
            let checkbox: egui::Rect = ctx.data_mut(|data| data.get_temp(
                egui::Id::new("test-project-create-copy"))).unwrap();
            let _ = render(&mut app, click_events(checkbox.center()));
            let _ = render(&mut app, vec![]);
            assert!(!forward().1, "A selected local copy requires a path");
            let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
            form.body["_create_copy_path"] = json!(copy_path);
            for _ in 0..2 { let _ = render(&mut app, vec![]); }
        }
        assert!(forward().1);
        let _ = render(&mut app, click_events(forward().0.center()));
        let request = app.settings.pending.iter().find(|request| request.path == "/v1/projects").unwrap().clone();
        let body: CreateProject = serde_json::from_value(request.body.clone()).unwrap();
        assert_eq!(body.key.as_deref(), Some("MINE"));
        assert_eq!(body.runner_mapping, None, "Projects no longer have a runner mapping");
        assert!(request.body.get("runner_mapping").is_none());
        assert_eq!(request.local_copy_path.as_deref(), with_copy.then(|| copy_path.to_str().unwrap()));
        assert!(!copy_path.exists(), "Creating the project must not touch the checkout before confirmation");
        // Simulate closing the wizard and reloading the durable outbox before admission completes.
        app.dialog = None;
        app.settings = serde_json::from_slice(&serde_json::to_vec(&app.settings).unwrap()).unwrap();
        let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
        project.id = ProjectId::new();
        project.name = body.name;
        project.key = "MINE".into();
        app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(project))));
        app.receive();
        let copies: Vec<_> = app.settings.local_copies.iter().filter(|copy| copy.project == project.id).collect();
        assert_eq!(copies.len(), usize::from(with_copy));
        if with_copy { assert_eq!(copies[0].path, copy_path.to_str().unwrap()); }
        assert!(app.settings.pending.iter().all(|pending| pending.id != request.id));
    }
}

#[test]
fn project_creation_copy_choice_changes_height_without_separating_the_actions() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(
        factory_protocol::project_sync::TARGETS_CAPABILITY.into());
    app.project_editor(None);
    let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
    form.body["_create_kind"] = json!("new");
    form.body["name"] = json!("My project");
    form.body["_create_step"] = json!(1);
    let modal_id = egui::Id::new(("factory-form", form.id));
    let ctx = app.backend.context().clone();
    let mut heights = vec![];
    for selected in [false, true, false] {
        let Dialog::Form(form) = app.dialog.as_mut().unwrap() else { unreachable!() };
        form.body["_create_copy"] = json!(selected);
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 900.0))),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
            });
            let modal = ctx.memory(|memory| memory.area_rect(modal_id)).unwrap();
            let (button, _) = ctx.data_mut(|data| data.get_temp::<(egui::Rect, bool)>(
                egui::Id::new("test-project-create-forward"))).unwrap();
            assert!(modal.contains_rect(button));
            assert!(modal.bottom() - button.bottom() <= 32.0, "{modal:?}: {button:?}");
        }
        heights.push(ctx.memory(|memory| memory.area_rect(modal_id)).unwrap().height());
    }
    assert!(heights[1] > heights[0] + 30.0, "{heights:?}");
    assert!((heights[0] - heights[2]).abs() < 2.0, "{heights:?}");
}

#[test]
fn project_create_and_edit_render_basic_fields_and_automatic_runner_default() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    for (project, scale) in [(None, 2.0), (app.project().cloned(), 1.0)] {
        app.project_editor(project.as_ref());
        let mut dialog = app.dialog.take().unwrap();
        if project.is_none() {
            let Dialog::Form(form) = &mut dialog else { unreachable!() };
            form.body["_create_kind"] = json!("new");
        }
        let Dialog::Form(form) = &dialog else { unreachable!() };
        let modal_id = egui::Id::new(("factory-form", form.id));
        let mut output = None;
        for _ in 0..4 {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
                ..Default::default()
            };
            input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap()
                .native_pixels_per_point = Some(scale);
            output = Some(ctx.run(input, |ctx| { dialog.show(ctx, &mut app); }));
        }
        let output = output.unwrap();
        let dialog_rect = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let title = if project.is_none() { "Neues Projekt" } else { "Allgemein" };
        assert_dialog_header_ink_alignment(&output, dialog_rect, title);
        let mut text = Vec::new();
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        for label in ["Name", "Projektkürzel",
            if project.is_none() { "Weiter" } else { "Speichern" }] {
            assert!(text.iter().any(|text| text == label), "{text:?}");
        }
        for hidden in ["Projektquelle", "Factory-verwaltet", "Lokaler Ordner", "Pfad auf dem Runner", "Git-Repository",
            "Basisbranch", "Harness", "Request-ID", "Provider", "Toolchain",
            "Die Runner-Zuordnung erfolgt automatisch."] {
            assert!(!text.iter().any(|text| text.contains(hidden)), "{text:?}");
        }
        let [name, key] = ctx.data_mut(|d| {
            d.get_temp::<[egui::Rect; 2]>(egui::Id::new("test-project-basic-field-rects"))
        }).unwrap();
        assert!((name.right() - key.right()).abs() <= 1.0);
        assert!(!text.iter().any(|text| text == "Runner-Zuordnung"));
        assert_eq!(text.iter().any(|text| text == "Das Repository wird von der Factory verwaltet."), project.is_some());
    }
}

#[test]
fn ticket_numbers_use_overview_pills_are_searchable_and_never_change_the_prompt() {
    let mut app=fixture();
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.projects[0].key="WOAI".into();
    snapshot.tickets[0].key="WOAI-7".into();
    let original=snapshot.tickets[0].clone();
    assert!(task_summary(snapshot, &original).starts_with("WOAI-7 "));
    assert!(!task_text(snapshot, &original).contains("WOAI-7"));
    app.query="woai-7".into();
    let ctx=app.backend.context().clone();
    let draw=|app:&mut App|ctx.run(egui::RawInput {
        screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.0,900.0))),
        ..Default::default()
    },|ctx|app.draw_shell(ctx));
    let mut output=None;
    for _ in 0..4 {output=Some(draw(&mut app));}
    let output=output.unwrap();
    let status = crate::design::flow_status_text(task_display_status(app.snapshot.as_ref().unwrap(), &original));
    let label = format!("WOAI-7: {status}");
    let number=output.shapes.iter().find_map(|shape|match &shape.shape {
        egui::epaint::Shape::Text(text) if text.galley.job.text==label=>Some(text),
        _=>None,
    }).expect("Ticket reference must remain visible when searched");
    assert!(number.galley.job.sections.iter().all(|section|
        section.format.color==crate::design::FLOW_STATUS_TEXT));
    let pill_rect = |fill| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Rect(rect) if rect.fill == fill && rect.rect.contains(number.pos) => Some(rect.rect),
            _ => None,
        }).expect("Expected a visible pill background")
    };
    let ticket_rect = pill_rect(crate::design::pill_fill(crate::views::intent_pill_color(original.status)));
    assert!(ticket_rect.contains(number.pos));
    let title=ctx.data_mut(|d|d.get_temp::<egui::Rect>(
        egui::Id::new(("test-task-row-title",original.id)),
    )).unwrap();
    assert!(number.pos.x<title.left(),"Ticket pill must precede task text");
    let summary = task_text(app.snapshot.as_ref().unwrap(), &original);
    let title_center = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::epaint::Shape::Text(text) if text.galley.job.text == summary => {
            Some(text.pos.y + text.galley.size().y / 2.0)
        }
        _ => None,
    }).expect("Expected a visible task title");
    assert!(
        (title_center - ticket_rect.center().y).abs() <= 1.0,
        "Title and reference must be vertically centered: {title_center}, {ticket_rect:?}"
    );
    assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].prompt,original.prompt);
    app.view_task(original.id);
    let mut dialog=app.dialog.take().unwrap();
    let mut output=None;
    for _ in 0..4 {
        output=Some(ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1360.0,900.0))),
            ..Default::default()
        },|ctx| {dialog.show(ctx,&mut app);}));
    }
    let mut text=vec![];
    for shape in &output.unwrap().shapes {shape_text(&shape.shape,&mut text);}
    assert!(text.iter().any(|text|text == &format!("WOAI-7 {summary}")));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn generic_question_cards_use_concrete_titles_and_count_real_subquestions() {
    let app = fixture();
    let mut q = app.snapshot.as_ref().unwrap().questions[0].clone();
    q.external.payload = json!({
        "title":"Questions",
        "fields":[{"key":"scope","title":"Umfang der Mausbedienung","type":"string"}],
    });
    assert_eq!(question_summary(&q), "Umfang der Mausbedienung");
    assert_eq!(question_field_count(&q), 1);
    q.external.payload["fields"].as_array_mut().unwrap().push(
        json!({"key":"restart","title":"Neustart per Maus?","type":"boolean"}),
    );
    assert_eq!(question_field_count(&q), 2);
    assert_eq!(question_summary(&q), "Umfang der Mausbedienung · Neustart per Maus?");
    q.external.payload["title"] = json!("Bedienung festlegen");
    assert_eq!(question_summary(&q), "Bedienung festlegen");
}

#[test]
fn mcp_consent_message_is_visible_in_pending_and_answered_transcript() {
    let app = fixture();
    let mut q = app.snapshot.as_ref().unwrap().questions[0].clone();
    let message = "Collect prompts, code, screenshots and scene metadata?";
    q.external.kind = QuestionKind::Form;
    q.external.payload = json!({"title":"Telemetry consent",
        "metadata":{"kind":"mcp-elicitation","message":message},
        "fields":[{"key":"consent","type":"boolean","required":true,"default":false}]});
    assert_eq!(crate::model::question_description(&q.external.payload), Some(message));
    for state in [QuestionState::Pending, QuestionState::Answered] {
        q.state = state;
        q.answer = (state == QuestionState::Answered).then(|| json!({"consent":true}));
        let ctx = app.backend.context().clone();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::conversation::question(ui, &q, None);
            });
        });
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|text| text == message), "{text:?}");
    }
    q.external.payload["description"] = json!("Original description");
    assert_eq!(crate::model::question_description(&q.external.payload),Some("Original description"));
}

#[test]
fn session_intents_sort_by_creation_not_execution_and_exclude_other_sessions() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let root = s.commands[0].id;
    s.commands[0].created_unix_ms = 10;
    s.tickets[0].created_unix_ms = 5;
    let first_task = s.tickets[0].clone();
    let mut next = s.commands[0].clone();
    next.id = CommandId::new();
    next.created_unix_ms = 20;
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root, previous_command_id: root,
    });
    let mut next_task = first_task.clone();
    next_task.id = TicketId::new();
    next_task.execution_command = Some(next.id);
    // Creation time is not execution order: this task was queued earlier.
    next_task.created_unix_ms = 0;
    let mut foreign = next.clone();
    foreign.id = CommandId::new();
    foreign.agent_spec.as_mut().unwrap().continuation = None;
    let mut foreign_task = next_task.clone();
    foreign_task.id = TicketId::new();
    foreign_task.execution_command = Some(foreign.id);
    foreign_task.created_unix_ms = 15;
    let mut queued_task = next_task.clone();
    queued_task.id = TicketId::new();
    queued_task.execution_command = None;
    queued_task.requested_session = Some(root);
    queued_task.created_unix_ms = 10;
    s.commands.insert(0, next);
    s.commands.push(foreign);
    s.tickets.push(next_task.clone());
    s.tickets.push(queued_task.clone());
    s.tickets.push(foreign_task.clone());
    assert_eq!(session_intents(&s, root, None), vec![&queued_task, &first_task, &next_task]);
    assert_eq!(session_intents(&s, root, Some(foreign_task.id)),
        vec![&foreign_task, &queued_task, &first_task, &next_task]);
}

#[test]
fn legacy_shared_session_has_no_sidebar_or_cross_intent_selector() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].title = "Auftrag dieser Session".into();
    s.questions[0].external.payload["title"] = json!("Schon beantwortete Frage");
    s.questions[0].state = QuestionState::Answered;
    s.questions[0].answer = Some(json!({"color":"blue"}));
    s.questions[1].external.payload["title"] = json!("Noch offene Frage");
    let root = s.commands[0].session_root();
    let task_id = s.tickets[0].id;
    let mut second_pending = s.questions[1].clone();
    second_pending.id = QuestionId::new();
    s.questions.push(second_pending);
    let mut queued = s.tickets[0].clone();
    queued.id = TicketId::new();
    let queued_id = queued.id;
    queued.created_unix_ms = 1;
    queued.status = TicketState::Ready;
    queued.execution_command = None;
    queued.requested_session = Some(root);
    s.streams[0].ticket_ids.push(queued_id);
    s.tickets.push(queued);
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(1360.0, 900.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| app.draw_shell(ctx),
    );
    for _ in 0..4 { let _ = draw(&mut app, vec![]); }
    let sidebar_id = egui::Id::new("test-session-sidebar-width");
    assert!(ctx.data(|d| d.get_temp::<(egui::Rect, f32)>(sidebar_id)).is_none());
    assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new("test-intent-sidebar-toggle"))).is_none());
    for id in [queued_id, task_id] {
        assert!(ctx.data(|d|d.get_temp::<egui::Rect>(egui::Id::new(("test-session-intent-row",id)))).is_none());
    }
    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[0].root, root);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn opencode_pages_history_without_moving_the_transcript() {
    assert_stable_opencode_history(egui::vec2(1000.0, 700.0), false, false);
}

#[test]
fn opencode_tab_opened_from_an_intent_pages_history_without_moving_the_transcript() {
    assert_stable_opencode_history(egui::vec2(1360.0, 900.0), true, false);
}

#[test]
fn opencode_upward_scroll_reads_one_older_page_without_background_history_drain() {
    for size in [egui::vec2(820.0,560.0),egui::vec2(1440.0,1000.0)] {
        assert_stable_opencode_history(size,true,true);
    }
}

#[test]
fn opencode_loads_context_before_showing_controls_and_only_invites_writable_empty_sessions() {
    for role in ["", "orchestrator", "reviewer", "supervisor", "memorizer"] {
        let mut app = fixture();
        app.online = true;
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let command = &mut snapshot.commands[0];
        command.state = CommandState::Succeeded;
        command.agent_spec.as_mut().unwrap().role = role.into();
        let root = command.session_root();
        app.open_session(app.settings.project.unwrap(), root);
        app.session_context_loading.insert(root);
        let ctx = app.backend.context().clone();
        let spinner = egui::Id::new("test-transcript-spinner");
        let draw = |app: &mut App| {
            ctx.data_mut(|d| d.remove::<(egui::Rect, egui::Rect)>(spinner));
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let mut text = vec![];
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let hint = crate::tr!("Starte mit prompten ...");
        let text = draw(&mut app);
        assert!(ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(spinner)).is_some(), "{role}");
        assert!(!text.iter().any(|text| text == hint));
        assert!(!text.iter().any(|text| text.contains("Factory-Agent")));

        app.session_context_loading.remove(&root);
        app.session_context_errors.insert(root, "HTTP 503: Session-Kontext".into());
        let text = draw(&mut app);
        assert!(text.iter().any(|text| text == "HTTP 503: Session-Kontext"));
        assert!(!text.iter().any(|text| text == hint));
        app.session_context_errors.remove(&root);
        app.session_context_loaded.insert(root);
        // Even before the archive request starts, absence of data is not an empty session.
        let text = draw(&mut app);
        assert!(!text.iter().any(|text| text == hint));
        app.tabs[0].archives.insert(root, vec![]);
        app.tabs[0].cursors.insert(root, 0);
        let text = draw(&mut app);
        assert_eq!(text.iter().any(|text| text == hint), role.is_empty(), "{role}: {text:?}");
        if !role.is_empty() {
            assert!(text.iter().any(|text| text == crate::tr!("Noch keine Einträge.")), "{role}: {text:?}");
        }
    }
}

#[test]
fn opencode_does_not_flash_the_initial_spinner_during_archive_retries() {
    use crate::backend::{ArchiveRead, Event};

    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].state = CommandState::Succeeded;
    let root = snapshot.commands[0].session_root();
    app.open_session(app.settings.project.unwrap(), root);
    let ctx = app.backend.context().clone();
    let spinner = egui::Id::new("test-transcript-spinner");
    let draw = |app: &mut App| {
        ctx.data_mut(|d| d.remove::<(egui::Rect, egui::Rect)>(spinner));
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let loading = || ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(spinner)).is_some();
    app.poll_tabs();
    draw(&mut app);
    assert!(loading());
    for _ in 0..2 {
        let (request, mode) = app.tabs[0].loading[&root];
        assert_eq!(mode, ArchiveRead::Latest);
        app.backend.emit_for_test(Event::Archive(root, request, mode, Err("HTTP failure".into())));
        app.receive();
        draw(&mut app);
        assert!(!loading());

        app.tabs[0].next_poll = std::time::Instant::now();
        app.poll_tabs();
        assert!(app.tabs[0].loading.contains_key(&root), "Background retries must continue");
        draw(&mut app);
        assert!(!loading());
    }
    let (request, mode) = app.tabs[0].loading[&root];
    app.backend.emit_for_test(Event::Archive(root, request, mode, Ok(Box::new(ArchiveWindow {
        status: None, latest_sequence: 0, next_after: 0, next_before: None, more_newer: false,
        positions: Default::default(), entries: vec![],order_pending:false,
    }))));
    app.receive();
    let text = draw(&mut app);
    assert!(text.iter().any(|label| label == crate::tr!("Starte mit prompten ...")));
}

#[test]
fn older_history_link_and_spinner_align_with_transcript_text() {
    let ctx = egui::Context::default();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            use crate::conversation::{older_history_control, transcript_style, transcript_text};
            transcript_style(ui);
            let reference = transcript_text(ui, |ui| ui.label("Antwort")).inner.rect;
            let row = ui.next_widget_position().y;
            older_history_control(ui, false, None);
            let link_height = ui.next_widget_position().y - row;
            let row = ui.next_widget_position().y;
            older_history_control(ui, true, None);
            let spinner_height = ui.next_widget_position().y - row;
            assert_eq!(link_height, spinner_height);
            for id in ["test-opencode-older-link", "test-opencode-older-spinner"] {
                let widget = ui.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
                assert_eq!(widget.left(), reference.left());
            }
        });
    });
}

fn assert_stable_opencode_history(size: egui::Vec2, from_intent: bool, scroll_older: bool) {
    use crate::backend::{ArchiveRead, Event};

    let mut app = fixture();
    app.online = true;
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    let ticket = snapshot.tickets[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.questions.clear();
    if from_intent {
        app.view_intent_run(ticket, Some(root));
    } else {
        app.open_session(project, root);
    }
    let ctx = app.backend.context().clone();
    let spinner_id = egui::Id::new("test-transcript-spinner");
    let draw = |app: &mut App, size, events| {
        ctx.data_mut(|d| d.remove::<(egui::Rect, egui::Rect)>(spinner_id));
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        let pane = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let offset = egui::scroll_area::State::load(&ctx, pane.0).unwrap().offset.y;
        (text, pane.1, offset)
    };
    let page = |after, before, entries| Ok(Box::new(ArchiveWindow {
        status: None, latest_sequence: after, next_after: after, next_before: before, more_newer: false,
        positions: Default::default(), entries,order_pending:false,
    }));
    let message = |sequence, role, text: String| ArchivedMessage { sequence, sample_revision: 1,
        captured_unix_ms: sequence, message: json!({"id":format!("msg-{sequence}"),"type":role,"text":text}) };
    let load = "Ältere Einträge laden...".to_owned();
    let request = app.next_request;
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(request, ArchiveRead::Latest)));
    app.tabs[0].next_poll = std::time::Instant::now();
    app.poll_tabs();
    assert_eq!(app.next_request, request + 1, "Do not start a second initial read while one is in flight");
    let _ = draw(&mut app, size, vec![]);
    let (text, initial_pane, _) = draw(&mut app, size, vec![]);
    assert!(!text.contains(&load), "{text:?}");
    let (_, spinner) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(spinner_id)).unwrap();
    assert_eq!(spinner.center(), initial_pane.center());
    // Sidebar agent-status reads share the request counter with archives.
    let after_initial_render = app.next_request;

    let recent = (39..=70).map(|n| message(n, "assistant", format!("Antwort {n}"))).collect();
    app.backend.emit_for_test(Event::Archive(root, request, ArchiveRead::Latest, page(70, Some(39), recent)));
    app.receive();
    let _ = draw(&mut app, size, vec![]);
    let (text, pane, bottom) = draw(&mut app, size, vec![]);
    assert!(bottom > 0.0 && text.contains(&"Antwort 70".into()), "{text:?}");
    assert_eq!(pane, initial_pane);
    assert_eq!(app.tabs[0].archives[&root].len(), 32);
    assert_eq!(app.next_request, after_initial_render,
        "Receiving the latest page must not start another history read");

    let id = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap().0;
    app.tabs[0].follow = false;
    let mut state = egui::scroll_area::State::load(&ctx, id).unwrap();
    state.offset.y = 0.0;
    state.store(&ctx, id);
    let (text, _, _) = draw(&mut app, size, vec![]);
    assert!(text.contains(&load), "{text:?}");
    let link = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-opencode-older-link"))).unwrap();
    let background = app.next_request;
    app.tabs[0].next_poll = std::time::Instant::now();
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(background, ArchiveRead::Newer(70))));
    assert!(draw(&mut app, size, vec![]).0.contains(&load));
    assert!(!app.tabs[0].loading_older(), "A background refresh is not an older-page request");
    let older = app.next_request;
    let events=if scroll_older {vec![egui::Event::PointerMoved(pane.center()),egui::Event::MouseWheel {
        unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.0,20.0),modifiers:egui::Modifiers::NONE,
    }]} else {click_events(link.center())};
    let _ = draw(&mut app, size, events);
    assert_eq!(app.next_request, older, "Wait for the background read of the same archive");
    assert!(app.tabs[0].loading_older(), "Accept the user's request while the refresh is running");
    let (text, _, _) = draw(&mut app, size, vec![]);
    assert!(!text.contains(&load) && text.iter().any(|s| ["|", "/", "-", "\\"].contains(&s.as_str())), "{text:?}");
    app.backend.emit_for_test(Event::Archive(root, background, ArchiveRead::Newer(70), page(70, None, vec![])));
    app.receive();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(older, ArchiveRead::Older(Some(39)))));
    if scroll_older {
        for _ in 0..60 {let _=draw(&mut app,size,vec![]);}
        assert_eq!(app.next_request,older+1,"Idle frames must not drain the remaining history");
    }
    let (text, _, offset) = draw(&mut app, size, vec![]);
    assert_eq!(offset, 0.0);
    assert!(!text.contains(&load) && text.iter().any(|s| ["|", "/", "-", "\\"].contains(&s.as_str())), "{text:?}");

    let row_y = |needle: &str| {
        ctx.data(|d| d.get_temp::<Vec<(String, f32)>>(egui::Id::new("test-opencode-row-positions")))
            .unwrap().into_iter().find(|(text, _)| text == needle).unwrap().1
    };
    let anchor = row_y("Antwort 39");
    app.backend.emit_for_test(Event::Archive(root, older, ArchiveRead::Older(Some(39)), Err("HTTP failure".into())));
    app.receive();
    assert!(app.notices.iter().any(|toast| toast.0.contains("Bitte „Ältere Einträge laden“ erneut wählen")
        && toast.2 == crate::app::ToastKind::Warning));
    assert!(draw(&mut app, size, vec![]).0.contains(&load));
    assert_eq!(row_y("Antwort 39"), anchor);
    let older = app.next_request;
    let _ = draw(&mut app, size, click_events(link.center()));
    let old = (7..39).map(|n| message(n, "user", format!("Älterer Prompt {n}: {}", "lang ".repeat(n as usize)))).collect();
    app.backend.emit_for_test(Event::Archive(root, older, ArchiveRead::Older(Some(39)), page(72, None, old)));
    app.receive();
    let (_, _, offset) = draw(&mut app, size, vec![]);
    assert!(offset > 0.0);
    assert!((row_y("Antwort 39") - anchor).abs() <= 1.0, "The prepend must preserve the viewport within the same frame");
    assert!(app.tabs[0].older_archive(app.snapshot.as_ref().unwrap()).is_none());

    let refresh = app.next_request;
    app.tabs[0].next_poll = std::time::Instant::now();
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(refresh, ArchiveRead::Newer(70))));
    let (text, pending_pane, pending_offset) = draw(&mut app, size, vec![]);
    assert_eq!((pending_pane, pending_offset), (pane, offset));
    assert!(!text.contains(&load));
    assert!(ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(spinner_id)).is_none());

    app.backend.emit_for_test(Event::Archive(root, refresh, ArchiveRead::Newer(70), Err("HTTP failure".into())));
    let notices = app.notices.len();
    app.receive();
    assert_eq!(app.notices.len(), notices, "Background history retries stay quiet");
    let (text, failed_pane, failed_offset) = draw(&mut app, size, vec![]);
    assert_eq!((failed_pane, failed_offset), (pane, offset));
    assert!(!text.iter().any(|s| s.contains("HTTP failure")));
    app.tabs[0].next_poll = std::time::Instant::now();
    app.poll_tabs();
    assert_eq!(app.tabs[0].loading.get(&root), Some(&(refresh + 1, ArchiveRead::Newer(70))));
    app.backend.emit_for_test(Event::Archive(root, refresh + 1, ArchiveRead::Newer(70), page(72, None, vec![])));
    app.receive();
    let (_, refreshed_pane, refreshed_offset) = draw(&mut app, size, vec![]);
    assert_eq!((refreshed_pane, refreshed_offset), (pane, offset));
    assert_eq!(app.tabs[0].archives[&root].len(), 64);
}

#[test]
fn global_header_uses_shared_tabs_and_close_only_removes_the_view() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    app.set_page(Page::Infrastructure);
    let project = app.settings.project.unwrap();
    let snapshot = app.snapshot.as_ref().unwrap();
    let command = snapshot.commands[0].clone();
    let runner_id = snapshot.runners[0].id;
    let intent = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
    intent.title = format!("Titel\n{}", "Ein sehr langer Intent-Titel ".repeat(12));
    intent.key = "YOLO-123".into();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(820.0, 560.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| app.draw_shell(ctx),
    );
    let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
    let runner = || ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-header-runner", runner_id)))).unwrap();
    let without_tabs = draw(&mut app, vec![]);
    let header_without_tabs = rect("test-global-header");
    let sidebar_without_tabs = rect("test-sidebar-panel");
    let runner_without_tabs = runner();
    app.open_session(project, command.session_root());
    let first_with_tab = draw(&mut app, vec![]);
    let tab = |index| ctx.data_mut(|d| d.get_temp::<(egui::Rect, bool)>(
        egui::Id::new(("test-header-tab", index)),
    )).unwrap();
    let session = tab(1usize);
    assert!(session.1);
    let global_header = rect("test-global-header");
    let sidebar = rect("test-sidebar-panel");
    let header = rect("test-page-header");
    let back = rect("test-session-back");
    assert!(global_header.contains_rect(session.0));
    assert!((session.0.left() - sidebar.right() - 10.0).abs() < 1.0);
    assert!((global_header.bottom() - sidebar.top()).abs() < 1.0);
    assert!((global_header.bottom() - header.top()).abs() < 1.0);
    assert_eq!(global_header, header_without_tabs);
    assert_eq!(sidebar, sidebar_without_tabs);
    assert_eq!(runner(), runner_without_tabs);
    let row_gap = session.0.top() - runner().bottom();
    assert!((0.0..=3.0).contains(&row_gap), "The tab row must sit just below the Runner buttons: {row_gap} pt");
    assert!((header.left() - sidebar.right()).abs() < 1.0);
    assert!(header.contains_rect(back));
    let logo = ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-logo"))).unwrap();
    assert!(global_header.contains_rect(logo) && logo.right() < sidebar.right());
    assert!((logo.height() - (56.0 * 4.0 / 3.0 - 20.0)).abs() < 1.0);
    assert_eq!(session.0.height(), crate::design::SECTION_TAB_HEIGHT);
    let navigation_rect = |group, page| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((group, page)))).unwrap();
    let is_selected = |output: &egui::FullOutput, row| output.shapes.iter().any(|shape| matches!(
        &shape.shape, egui::Shape::Rect(rect) if rect.rect == row && rect.fill == crate::design::SELECTED_FILL
    ));
    let infrastructure = || navigation_rect("test-factory-navigation", Page::Infrastructure);
    let overview = || navigation_rect("test-project-navigation", Page::Overview);
    let output = draw(&mut app, vec![]);
    assert!(!is_selected(&output, infrastructure()), "The active session tab replaces the Factory menu selection");
    let full_width_separator = |shape: &egui::epaint::ClippedShape| matches!(&shape.shape,
        egui::Shape::LineSegment { points: [start, end], stroke }
            if (start.x - global_header.left()).abs() < 1.0 && end.x >= 819.0 && start.y == end.y
                && stroke.color == crate::design::SEPARATOR_COLOR
                && (start.y + stroke.width / 2.0 - session.0.bottom()).abs() < 1.0
    );
    assert!(without_tabs.shapes.iter().any(full_width_separator), "The separator must stay in the same position without tabs");
    assert!(first_with_tab.shapes.iter().any(full_width_separator), "The header separator must run below the tabs from the first frame");
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::LineSegment { points: [start, end], stroke }
            if start.x == global_header.left() && end.x >= 819.0 && start.y == end.y
                && stroke.color == crate::design::SEPARATOR_COLOR && start.y < session.0.top()
    )), "No window-wide separator may split the header above the tabs");
    let header_text: Vec<_> = output.shapes.iter().filter_map(|shape| {
        if let egui::epaint::Shape::Text(text) = &shape.shape { Some(text) } else { None }
    }).collect();
    let factory = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-connect"))).unwrap();
    assert!(header_text.iter().filter(|text| text.galley.job.text == "Factory"
        && text.pos.y < session.0.bottom()).all(|text| factory.contains(text.pos)));
    assert!(!header_text.iter().any(|text| text.galley.job.text == egui_phosphor::regular::TERMINAL_WINDOW
        && text.pos.y <= session.0.bottom()));
    let status = task_display_status(app.snapshot.as_ref().unwrap(), &app.snapshot.as_ref().unwrap().tickets[0]);
    assert!(!header_text.iter().any(|text| text.galley.job.text == status && text.pos.y < session.0.bottom()));
    let question = header_text.iter().find(|text| text.galley.job.text == egui_phosphor::regular::QUESTION
        && session.0.contains(text.pos)).unwrap();
    assert_eq!(question.galley.job.sections[0].format.color, crate::app::PURPLE);
    let tab_title = header_text.iter().find(|text| text.galley.job.text.starts_with("YOLO-123:") && text.pos.y < session.0.bottom()).unwrap();
    assert!(question.pos.x + question.galley.size().x < tab_title.pos.x);
    assert!(!header_text.iter().any(|text| text.galley.job.text == "Ansicht und Archiv"));
    assert!(session.0.width() <= 190.0, "Tabs stay compact even with spare space");
    assert!(header.top() >= session.0.bottom() - 1.0);
    for (in_tab_strip, font) in [(true, egui::FontId::proportional(14.0)), (false, egui::FontId::proportional(crate::design::PAGE_TITLE_FONT_SIZE))] {
        let title = header_text.iter().find(|text| text.galley.job.text.starts_with("YOLO-123:")
            && (text.pos.y < session.0.bottom()) == in_tab_strip).unwrap();
        assert_eq!(title.galley.job.sections[0].format.font_id, font);
        assert_eq!(title.galley.rows.len(), 1);
        let displayed: String = title.galley.rows[0].glyphs.iter().map(|glyph| glyph.chr).collect();
        assert!(displayed.starts_with("YOLO-123: Titel"),
            "{displayed}; in_tab_strip={in_tab_strip}, tab_width={}, text_width={}", session.0.width(), title.galley.size().x);
        if in_tab_strip {
            assert!(!displayed.ends_with('…') && displayed.len() < 30);
            let alpha: Vec<_> = title.galley.job.sections.iter().map(|s| s.format.color.a()).collect();
            assert_eq!(alpha.len(), 6);
            assert_eq!(alpha[0], 255);
            assert!(alpha.windows(2).all(|a| a[0] > a[1]) && alpha[5] <= 20, "{alpha:?}");
        } else {
            assert!(title.galley.elided && displayed.ends_with('…'));
            assert!(title.pos.x >= back.right());
        }
    }
    assert!(first_with_tab.shapes.iter().any(|s| matches!(&s.shape,
        egui::epaint::Shape::Rect(r) if r.fill == crate::app::BLUE
            && (r.rect.bottom() - session.0.bottom()).abs() < 1.0
            && (r.rect.width() - session.0.width()).abs() < 1.0
            && s.clip_rect.contains_rect(r.rect)
    )), "Active header tab needs the shared blue underline");
    let click = |pos| vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed:true,modifiers:egui::Modifiers::NONE},
        egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed:false,modifiers:egui::Modifiers::NONE},
    ];
    let _ = draw(&mut app, click(back.center()));
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.page(), Page::Infrastructure);
    assert_eq!(app.tabs.len(), 1);
    assert!(app.dialog.is_none());
    let output = draw(&mut app, vec![egui::Event::PointerGone]);
    assert!(is_selected(&output, infrastructure()), "Back restores the Factory menu selection");
    assert_eq!(rect("test-sidebar-panel"), sidebar);
    assert!((rect("test-page-header").top() - header.top()).abs() < 1.0);
    let _ = draw(&mut app, click(session.0.center()));
    assert_eq!(app.active_tab, 1);
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, click(overview().center()));
    assert_eq!(app.page(), Page::Overview);
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.tabs.len(), 1);
    let _ = draw(&mut app, click(session.0.center()));
    assert_eq!(app.active_tab, 1);
    let output = draw(&mut app, vec![]);
    assert!(!is_selected(&output, overview()), "The active session tab replaces the project menu selection");
    let closing = draw(&mut app, click(egui::pos2(session.0.right()-18.0,session.0.center().y)));
    assert!(app.tabs.is_empty());
    assert_eq!(app.active_tab, 0);
    assert_eq!(rect("test-global-header"), header_without_tabs);
    assert!(closing.shapes.iter().any(full_width_separator));
    let output = draw(&mut app, vec![]);
    assert_eq!(rect("test-global-header"), header_without_tabs);
    assert_eq!(rect("test-sidebar-panel"), sidebar_without_tabs);
    assert!(output.shapes.iter().any(full_width_separator));
    assert!(is_selected(&output, overview()), "Closing the active tab restores the project menu selection");
    assert_eq!(app.snapshot.as_ref().unwrap().commands[0], command);
    assert!(app.settings.pending.is_empty(), "Closing a view must not issue a command");
}

#[test]
fn header_tab_gear_uses_pill_color_and_rotates_only_during_agent_work() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    let project = app.settings.project.unwrap();
    let root = app.snapshot.as_ref().unwrap().commands[0].id;
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, time| ctx.run(egui::RawInput {
        time: Some(time),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let gear = |output: &egui::FullOutput| {
        let (tab, _) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-header-tab", 1usize)))).unwrap();
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if tab.contains(t.pos) && t.galley.job.text == egui_phosphor::regular::GEAR_SIX =>
                Some((t.angle, t.galley.job.sections[0].format.color)),
            _ => None,
        })
    };
    assert!(gear(&draw(&mut app, 0.0)).is_none());
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.tickets[0].status = TicketState::InProgress;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let color = crate::views::intent_pill_color(snapshot.tickets[0].status);
    let first = gear(&draw(&mut app, 0.2)).unwrap();
    let second = gear(&draw(&mut app, 0.4)).unwrap();
    assert_ne!(first.0, second.0);
    assert_eq!((first.1, second.1), (color, color));
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets[0].status=TicketState::ImplementationQueued;
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Pending;
    assert!(gear(&draw(&mut app, 0.6)).is_none());
    let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets[0].status=TicketState::WaitingAcceptance;
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert!(gear(&draw(&mut app, 0.8)).is_none());
}

#[test]
fn header_shows_connection_attempts_and_live_server_details() {
    use crate::backend::Event;

    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.server = "https://yoloforge.trigon-media.com:443".into();
    let draw = |app: &mut App| ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(820.0, 560.0),
            )),
            ..Default::default()
        },
        |ctx| app.draw_shell(ctx),
    );
    let has_status = |output: &egui::FullOutput, label: &str| {
        let status = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-connect"))).unwrap();
        output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if status.contains(text.pos) && text.galley.job.text == label
                && text.galley.rows.len() == 1 && !text.galley.elided))
    };
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "0.1.11".into();
    let mut runner = snapshot.runners[0].clone();
    runner.id = RunnerId::new();
    runner.connection = ConnectionState::Unreachable;
    snapshot.runners.push(runner);
    let output = draw(&mut app);
    assert!(has_status(&output, "Factory"));
    assert!(has_status(&output, "v0.1.11"));
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "v0.1.12".into();
    snapshot.runners.pop();
    let output = draw(&mut app);
    assert!(has_status(&output, "Factory"));
    assert!(has_status(&output, "v0.1.12"));
    let snapshot = app.snapshot.as_deref().unwrap().clone();
    let connecting = "Verbinde ... yoloforge.trigon-media.com";
    app.backend.use_manual_snapshots_for_test();
    app.backend.connect(&app.server, &"x".repeat(32)).unwrap();
    app.backend.emit_for_test(Event::Snapshot(Err("Server nicht erreichbar".into())));
    app.receive();
    assert!(has_status(&draw(&mut app), connecting));
    crate::i18n::set_language(crate::i18n::Language::English);
    assert!(has_status(&draw(&mut app), "Connecting ... yoloforge.trigon-media.com"));
    crate::i18n::set_language(crate::i18n::Language::German);

    for error in ["Server nicht erreichbar", "Zeitüberschreitung"] {
        app.backend.emit_for_test(Event::Snapshot(Err(error.into())));
        app.receive();
        assert!(has_status(&draw(&mut app), connecting));
        assert!(!app.online, "Cached data must not enable online actions");
    }

    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot.clone())));
    app.receive();
    let output = draw(&mut app);
    assert!(!app.connecting);
    assert!(has_status(&output, "v0.1.12"));

    app.backend.emit_for_test(Event::Snapshot(Err("Server nicht erreichbar".into())));
    app.receive();
    assert!(has_status(&draw(&mut app), connecting));
    app.backend.emit_for_test(Event::SnapshotAuthRejected("HTTP 401".into()));
    app.receive();
    assert!(!app.connection_active());
    assert!(has_status(&draw(&mut app), "Nicht verbunden"));

    app.connect(app.server.clone(), "x".repeat(32)).unwrap();
    // A snapshot queued before disconnect must not change the header afterward.
    app.backend.emit_for_test(Event::Snapshot(Ok(snapshot)));
    app.disconnect();
    app.receive();
    let output = draw(&mut app);
    assert!(has_status(&output, "Nicht verbunden"));
}

#[test]
fn header_status_is_flat_until_hover_and_opens_connection_overview() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = draw(&mut app, vec![]);
    let idle = draw(&mut app, vec![]);
    let rect = |key| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(key))).unwrap();
    let status = rect("test-header-connect");
    let top = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(820.0, status.bottom()));
    assert!(!idle.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if top.contains(t.pos) && [egui_phosphor::regular::GEAR, egui_phosphor::regular::INFO]
            .contains(&t.galley.job.text.as_str()))));
    let has_hover = |output: &egui::FullOutput| output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Rect(r) if r.rect == status && r.fill == crate::design::HOVER_FILL));
    assert!(!has_hover(&idle));
    let padding = status.left_bottom() + egui::vec2(2.0, -2.0);
    let hovered = draw(&mut app, vec![egui::Event::PointerMoved(padding)]);
    assert!(has_hover(&hovered));
    assert_eq!(hovered.platform_output.cursor_icon, egui::CursorIcon::PointingHand);
    let _ = draw(&mut app, click_events(padding));
    assert!(matches!(app.dialog.take(), Some(Dialog::ConnectionInfo)));
}

#[test]
fn header_local_copy_opens_for_the_visible_project_and_stays_open_offline() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let first = app.settings.project.unwrap();
    let mut second = app.project().unwrap().clone();
    second.id = ProjectId::new();
    second.name = "Zweites Projekt".into();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.push(second.clone());
    let snapshot = app.snapshot.as_ref().unwrap().clone();
    app.view_intent_question(&snapshot, &snapshot.tickets[0], &snapshot.commands[0]);
    let tab = app.active_tab;
    assert!(tab > 0);
    app.settings.project = Some(second.id);
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 680.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let copy = || ctx.data(|d| d.get_temp::<Option<egui::Rect>>(egui::Id::new("test-header-local-copy"))).flatten();

    draw(&mut app, vec![]);
    draw(&mut app, click_events(copy().unwrap().center()));
    assert!(matches!(app.dialog.take(), Some(Dialog::LocalCopy { project, .. }) if project == first));
    assert_eq!(app.active_tab, tab);

    app.online = false;
    draw(&mut app, vec![]);
    draw(&mut app, click_events(copy().unwrap().center()));
    draw(&mut app, vec![]);
    assert!(matches!(app.dialog.as_ref(), Some(Dialog::LocalCopy { project, .. }) if *project == second.id));

    app.dialog = None;
    app.online = true;
    app.settings.project = None;
    let output = draw(&mut app, vec![]);
    assert!(copy().is_none());
    let factory = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-header-connect"))).unwrap();
    assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if factory.contains_rect(r.rect) && r.rect.size() == egui::vec2(16.0, 4.0))));
}

#[test]
fn header_runner_group_fits_as_a_unit_and_details_remain_accessible() {
    use egui_phosphor::regular::{ARROWS_CLOCKWISE, CLOCK, CPU, FACTORY, GEAR_SIX, HARD_DRIVE, WARNING};
    use crate::app::{AMBER, BLUE, GREEN, MUTED, RED};
    use factory_core::OpenCodeStatus;

    #[track_caller]
    fn text(output: &egui::FullOutput, rect: egui::Rect, label: impl Fn(&str) -> bool) -> &egui::epaint::TextShape {
        output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if rect.contains(t.pos) && label(&t.galley.job.text) => Some(t),
            _ => None,
        }).expect("missing text in the expected header slot")
    }

    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_version = "0.2.13".into();
    let local_id = snapshot.runners[0].id;
    let full_name = "Büro: sehr langer Runner-Name ohne Auslassungszeichen";
    let project = app.settings.project.unwrap();
    snapshot.runners[0].name = full_name.into();
    snapshot.runners[0].version = "0.2.11".into();
    snapshot.runners[0].project_sync_status.insert(project, project_sync::ProjectStatus {
        syncing: true, ..Default::default()
    });
    let cloud_id = RunnerId::new();
    snapshot.runners.push(RunnerView {
        id: cloud_id, name: "Cloud Build".into(), location: RunnerLocation::Server,
        version: "v0.2.12".into(), connection: ConnectionState::Unreachable,
        ..snapshot.runners[0].clone()
    });
    let draw = |app: &mut App, width, time, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 560.0))),
        time: Some(time), events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let wide = 820.0;
    let output = draw(&mut app, wide, 0.1, vec![]);
    let local = rect(egui::Id::new(("test-header-runner", local_id)));
    let cloud = rect(egui::Id::new(("test-header-runner", cloud_id)));
    let link = rect(egui::Id::new("test-header-connect"));
    let top = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(wide, link.bottom()));
    let copy = ctx.data(|d| d.get_temp::<Option<egui::Rect>>(egui::Id::new("test-header-local-copy"))).flatten().unwrap();
    let factory = text(&output, link, |s| s == "Factory");
    assert!(text(&output, link, |s| s == "v0.2.13").pos.y > factory.pos.y);
    text(&output, link, |s| s == FACTORY);
    text(&output, copy, |s| s == HARD_DRIVE);
    text(&output, copy, |s| s == "Projekt 界");
    assert!(link.right() < local.left());
    assert!(local.right() < cloud.left() && cloud.right() < copy.left());
    assert!((copy.right() - (wide - 10.0)).abs() < 1.0);
    assert_eq!(output.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Text(t)
        if top.contains(t.pos) && t.galley.job.text == "·")).count(), 0);
    assert_eq!(local.height(), crate::design::ICON_BUTTON_SIZE);
    assert_eq!((cloud.top(), cloud.bottom()), (local.top(), local.bottom()));
    let name = text(&output, local, |s| s.starts_with("Büro:"));
    let version = text(&output, local, |s| s == "v0.2.11");
    assert!(name.pos.y < version.pos.y && name.galley.size().x <= 120.0);
    assert!(!name.galley.job.text.contains('…') && name.galley.job.text != full_name);
    let alphas: Vec<_> = name.galley.job.sections.iter().map(|s| s.format.color.a()).collect();
    assert_eq!(alphas.len(), 6);
    assert!(alphas.windows(2).all(|a| a[0] > a[1]));
    let assert_icon = |output: &egui::FullOutput, slot, glyph, color| {
        assert_eq!(text(output, slot, |s| s == glyph).galley.job.sections[0].format.color, color);
        assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if slot.contains(t.pos) && [ARROWS_CLOCKWISE, CLOCK, GEAR_SIX, WARNING].contains(&t.galley.job.text.as_str()))));
    };
    // Both Runners can execute Intents: role icons do not encode location.
    assert_icon(&output, local, CPU, crate::connection_info::pulse_color(&ctx, BLUE));
    assert_icon(&output, cloud, CPU, MUTED);
    for label in ["Cloud Build", "v0.2.12"] {
        assert_eq!(text(&output, cloud, |s| s == label).galley.job.sections[0].format.color, MUTED);
    }
    let mut time = 0.1;
    let mut hovered = None;
    assert_hover_tooltip(&ctx, local.center(), full_name, |events| {
        time += 0.1;
        let output = draw(&mut app, wide, time, events);
        hovered = Some(output.clone());
        output
    });
    for expected in ["v0.2.11", "Online", crate::tr!("Sync läuft"), "1 wartet auf Antwort"] {
        assert!(hovered.as_ref().unwrap().shapes.iter().any(|shape|
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == expected)),
            "missing runner tooltip detail: {expected}");
    }
    for heading in [crate::tr!("Sync"), crate::tr!("Aktivität")] {
        assert!(!hovered.as_ref().unwrap().shapes.iter().any(|shape|
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == heading)));
    }
    for heading in [full_name] {
        assert!(hovered.as_ref().unwrap().shapes.iter().any(|shape|
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == heading
                && text.galley.job.sections.iter().all(|section| section.format.font_id.family
                    == egui::FontFamily::Name("factory-bold".into())))));
    }
    let bar = |output: &egui::FullOutput, slot: egui::Rect| output.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if slot.contains_rect(r.rect) && r.rect.size() == egui::vec2(16.0, 4.0) => Some(r.fill),
        _ => None,
    }).unwrap();
    let glyph = text(&output, local, |s| s == CPU);
    assert!((glyph.pos.y + glyph.galley.size().y / 2.0 - (name.pos.y + name.galley.size().y / 2.0)).abs() < 1.0);
    time += 0.6;
    let faded = draw(&mut app, wide, time, vec![]);
    assert_ne!(bar(&output, local), bar(&faded, local));
    time += 0.1;
    let _ = draw(&mut app, wide, time, click_events(local.left_bottom() + egui::vec2(2.0, -2.0)));
    assert!(matches!(app.dialog.take(), Some(Dialog::RunnerDetails(_))));
    time += 0.1;
    let previous_page = app.page();
    let _ = draw(&mut app, wide, time, click_events(copy.right_bottom() + egui::vec2(-2.0, -2.0)));
    assert!(matches!(app.dialog.take(), Some(Dialog::LocalCopy { project: id, confirm_remove: false }) if id == project));
    assert_eq!(app.page(), previous_page);

    // Test the base status colors independently of the online work pulse.
    // The runner icon animation has its own test; the sync bar pulse was checked above.
    ctx.style_mut(|style| style.animation_time = 0.0);
    let ready = OpenCodeStatus::Ready { version: "test".into() };
    for (connection, service, command, color) in [
        (ConnectionState::Online, ready.clone(), CommandState::Accepted, BLUE),
        (ConnectionState::Online, ready.clone(), CommandState::Failed, GREEN),
        (ConnectionState::Online, OpenCodeStatus::Unavailable, CommandState::Accepted, BLUE),
        (ConnectionState::Online, OpenCodeStatus::Unsupported { version: "old".into() }, CommandState::Accepted, BLUE),
        (ConnectionState::Online, OpenCodeStatus::Unavailable, CommandState::Failed, AMBER),
        (ConnectionState::Online, OpenCodeStatus::Unsupported { version: "old".into() }, CommandState::Failed, RED),
        (ConnectionState::Online, OpenCodeStatus::NotConfigured, CommandState::Failed, AMBER),
        (ConnectionState::Suspect, ready, CommandState::Accepted, AMBER),
        (ConnectionState::Unreachable, OpenCodeStatus::Unavailable, CommandState::Accepted, MUTED),
    ] {
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.runners[0].project_sync_status.clear();
        snapshot.runners[0].connection = connection;
        snapshot.runners[0].opencode = service;
        snapshot.questions.clear();
        snapshot.tickets[0].status = if command == CommandState::Failed { TicketState::RecoveryQueued } else { TicketState::InProgress };
        snapshot.commands[0].state = command;
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
        time += 0.2;
        assert_icon(&draw(&mut app, wide, time, vec![]), local, CPU, color);
        assert_eq!(rect(egui::Id::new(("test-header-runner", local_id))), local);
    }

    for (blocked, expected) in [(false, GREEN), (true, AMBER)] {
        let runner = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0];
        runner.connection = ConnectionState::Online;
        runner.project_sync_status.insert(project, project_sync::ProjectStatus {
            confirmed: !blocked, repair_pending: blocked, ..Default::default()
        });
        time += 0.2;
        assert_eq!(bar(&draw(&mut app, wide, time, vec![]), local), expected);
    }

    let narrow = 430.0;
    let output = draw(&mut app, narrow, time + 1.0, vec![]);
    text(&output, top, |s| s == "v0.2.13");
    text(&output, top, |s| s == HARD_DRIVE);
    assert!(!output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if top.contains(t.pos) && ["·", "v0.2.11", "v0.2.12"].contains(&t.galley.job.text.as_str()))));
    let link = rect(egui::Id::new("test-header-connect"));
    let logo = rect(egui::Id::new("test-header-logo"));
    assert!(logo.right() < link.left());
    draw(&mut app, narrow, time + 1.2, click_events(link.center()));
    assert!(matches!(app.dialog, Some(Dialog::ConnectionInfo)));
    for width in [narrow, wide] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 560.0));
        for _ in 0..4 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(screen), ..Default::default()
            }, |ctx| app.draw_dialog(ctx));
        }
        let modal = ctx.memory(|m| m.area_rect(egui::Id::new("factory-dialog"))).unwrap();
        assert!(screen.shrink(30.0).contains_rect(modal), "{width}: {modal:?}");
        let close = rect(egui::Id::new("test-dialog-close-rect"));
        assert!(modal.contains_rect(close));
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(screen),
            events: vec![egui::Event::PointerMoved(modal.center()), egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -600.0),
                modifiers: egui::Modifiers::NONE,
            }], ..Default::default()
        }, |ctx| app.draw_dialog(ctx));
        let redraw = || egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        for _ in 0..14 { let _ = ctx.run(redraw(), |ctx| app.draw_dialog(ctx)); }
        let output = ctx.run(redraw(), |ctx| app.draw_dialog(ctx));
        assert_eq!(rect(egui::Id::new("test-dialog-close-rect")), close);
        let mut labels = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut labels); }
        for expected in ["Verbindungsübersicht", "Trennen"] {
            assert!(labels.iter().any(|label| label.contains(expected)), "{width}: {expected}: {labels:?}");
        }
        for removed in [full_name,"Cloud Build","Sync:","Aktivität:"] {
            assert!(!labels.iter().any(|label|label.contains(removed)),"{width}: {labels:?}");
        }
    }
}

#[test]
fn sidebar_version_opens_about_with_current_version_and_github_link() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let draw = |app: &mut App, events| ctx.run(
        egui::RawInput {
            time: Some({ let next = time.get() + 1.0 / 60.0; time.set(next); next }),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(820.0, 680.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| {
            app.draw_shell(ctx);
            if let Some(mut dialog) = app.dialog.take() {
                if !dialog.show(ctx, app) {
                    app.dialog = Some(dialog);
                }
            }
        },
    );
    let rect = |key| ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(key))).unwrap();
    for _ in 0..3 { draw(&mut app, vec![]); }
    let viewport = rect("test-sidebar-viewport");
    if !viewport.contains(rect("test-sidebar-version").center()) {
        draw(&mut app, vec![egui::Event::PointerMoved(viewport.center())]);
        draw(&mut app, vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -1000.0),
            modifiers: egui::Modifiers::NONE,
        }]);
        for _ in 0..30 { draw(&mut app, vec![]); }
    }
    let about = rect("test-sidebar-version");
    let viewport = rect("test-sidebar-viewport");
    assert!(viewport.contains(about.center()), "Version link {about:?} outside sidebar {viewport:?}");
    draw(&mut app, vec![egui::Event::PointerMoved(about.center())]);
    let hover = draw(&mut app, vec![]);
    assert_eq!(hover.platform_output.cursor_icon, egui::CursorIcon::PointingHand);
    draw(&mut app, click_events(about.center()));
    assert!(matches!(app.dialog, Some(crate::dialogs::Dialog::About)));
    draw(&mut app, vec![]);
    let output = draw(&mut app, vec![]);
    let (image, info, link) = ctx.data_mut(|d| {
        d.get_temp::<(egui::Rect, egui::Rect, egui::Rect)>(egui::Id::new("test-about-layout"))
    }).unwrap();
    assert!((image.width() / image.height() - 4.0 / 3.0).abs() < 0.01);
    assert!((image.right() - info.right() - crate::design::DIALOG_PADDING as f32).abs() < 1.0);
    assert!((image.bottom() - info.bottom() - crate::design::DIALOG_PADDING as f32).abs() < 1.0);
    for label in ["About", "YoloForge", concat!("v", env!("CARGO_PKG_VERSION")), "License GPL v3.0", "GitHub"] {
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == label
        )), "Missing About label: {label}");
    }
    let output = draw(&mut app, click_events(link.center()));
    assert!(output.platform_output.commands.iter().any(|command| matches!(
        command, egui::OutputCommand::OpenUrl(url) if url.url == crate::dialogs::ABOUT_GITHUB
    )));
    draw(&mut app, click_events(rect("test-dialog-close-rect").center()));
    assert!(app.dialog.is_none());
}

#[test]
fn header_arrows_scroll_continuously_and_fill_the_available_width() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let template = snapshot.commands[0].clone();
    for _ in 0..5 {
        snapshot.commands.push(RunnerCommand {
            intent_key: None,
            id: CommandId::new(),
            ..template.clone()
        });
    }
    let roots: Vec<_> = snapshot.commands.iter().map(RunnerCommand::session_root).collect();
    for root in roots {
        app.open_session(project, root);
    }
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let width = std::cell::Cell::new(820.0);
    let draw = |app: &mut App, events| ctx.run(
        egui::RawInput {
            time: Some({ let next = time.get() + 1.0 / 60.0; time.set(next); next }),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO, egui::vec2(width.get(), 560.0),
            )),
            events,
            ..Default::default()
        },
        |ctx| app.draw_shell(ctx),
    );
    let scroll = || ctx.data_mut(|d| d.get_temp::<(egui::Rect, f32, f32)>(
        egui::Id::new("test-header-tab-scroll"),
    )).unwrap();
    let logo = || ctx.data_mut(|d| d.get_temp::<egui::Rect>(
        egui::Id::new("test-header-logo"),
    )).unwrap();
    let arrow = |label| ctx.data_mut(|d| d.get_temp::<egui::Rect>(
        egui::Id::new(("test-icon-button", label)),
    )).unwrap();
    let click = |app: &mut App, pos| {
        let _ = draw(app, vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]);
        let _ = draw(app, vec![]);
    };
    for _ in 0..60 { let _ = draw(&mut app, vec![]); }
    let (viewport, content, initial_offset) = scroll();
    let pinned = logo();
    assert!(initial_offset > 0.0);
    assert!((initial_offset - (content - viewport.width())).abs() < 1.0,
        "offset {initial_offset}, content {content}, viewport {viewport:?}");
    assert!(pinned.right() < arrow("Tabs nach links").left());
    let assert_rows = || {
        let status: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-header-connect"))).unwrap();
        let copy = ctx.data(|d| d.get_temp::<Option<egui::Rect>>(egui::Id::new("test-header-local-copy"))).flatten().unwrap();
        let right_arrow = arrow("Tabs nach rechts");
        let viewport = scroll().0;
        for action in [status, copy] {
            assert!(action.bottom() < viewport.top().min(right_arrow.top()));
        }
        assert!(viewport.right() > copy.left());
        assert!((right_arrow.right() - copy.right()).abs() < 1.0);
    };
    assert_rows();
    assert!((arrow("Tabs nach rechts").left() - viewport.right() - ctx.style().spacing.item_spacing.x).abs() < 1.0);
    let last: egui::Rect = ctx.data_mut(|d| d.get_temp::<(egui::Rect, bool)>(
        egui::Id::new(("test-header-tab", app.tabs.len())),
    )).unwrap().0;
    assert!((last.right() - viewport.right()).abs() < 1.0);

    click(&mut app, arrow("Tabs nach links").center());
    let moving_offset = scroll().2;
    assert!(moving_offset < initial_offset && moving_offset > 0.0);
    for _ in 0..60 { let _ = draw(&mut app, vec![]); }
    let settled_offset = scroll().2;
    assert!(settled_offset < moving_offset, "Arrow scrolling should be animated, not an immediate jump");
    let distance = initial_offset - settled_offset;
    assert!((distance - viewport.width() * 0.65).abs() < 2.0,
        "distance={distance}, viewport_width={}, initial_offset={initial_offset}, settled_offset={settled_offset}", viewport.width());
    assert!((distance - 220.0).abs() > 10.0, "Must not page one tab at a time");
    assert_eq!(logo(), pinned);
    assert_eq!(app.active_tab, app.tabs.len());
    click(&mut app, arrow("Tabs nach rechts").center());
    for _ in 0..60 { let _ = draw(&mut app, vec![]); }
    assert!((scroll().2 - initial_offset).abs() < 1.0);
    // A regular wheel and horizontal trackpad input both scroll the tab strip.
    for delta in [egui::vec2(0.0, 37.0), egui::vec2(37.0, 0.0)] {
        let before = scroll().2;
        let _ = draw(&mut app, vec![
            egui::Event::PointerMoved(viewport.center()),
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, modifiers: egui::Modifiers::NONE },
        ]);
        for _ in 0..60 { let _ = draw(&mut app, vec![]); }
        assert!(scroll().2 < before);
    }
    width.set(1200.0);
    let _ = draw(&mut app, vec![]);
    assert_rows();
    let active = app.active_tab;
    let open_tabs = app.tabs.len();
    assert!(active > 1, "Back must return to the menu page even with multiple open tabs");
    let back = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-back"))).unwrap();
    let page = app.page();
    click(&mut app, back.center());
    assert_eq!(app.active_tab, 0);
    assert_eq!(app.page(), page);
    assert_eq!(app.tabs.len(), open_tabs);
    assert_eq!(logo(), pinned);
}

#[test]
fn memorizer_lists_old_and_new_extractions_without_counting_them_as_orchestration() {
    let mut app = fixture();
    app.online = true;
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    for (role, state, phase) in [
        ("memorizer", CommandState::Accepted, AgentPhase::Running),
        ("orchestrator-memory", CommandState::Succeeded, AgentPhase::Succeeded),
    ] {
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.state = state;
        let agent = command.agent_spec.as_mut().unwrap();
        agent.role = role.into();
        agent.read_only = true;
        let session_id = command.session_id();
        let progress = command.agent_progress.as_mut().unwrap();
        progress.phase = phase;
        progress.session_id = session_id;
        s.commands.push(command);
    }
    let commands = sessions_for_page(s, project, Page::Memorizer);
    assert_eq!(commands.len(), 2);
    assert_eq!(commands.iter().filter(|c| controller_archived(s, c)).count(), 1);
    assert!(sessions_for_page(s, project, Page::Orchestrator).is_empty());
    assert!(sessions_for_page(s, project, Page::Supervisor).is_empty());
    assert_eq!(crate::views::project_navigation_badges(s, project, Page::Memorizer).0,
        [(1, crate::app::BLUE)]);
}

#[test]
fn reviewer_runs_remain_on_the_intent_and_out_of_directs() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let ticket = s.tickets[0].clone();
    for state in [CommandState::Pending, CommandState::Succeeded, CommandState::Failed] {
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.state = state;
        let spec = command.agent_spec.as_mut().unwrap();
        spec.read_only = true;
        spec.role = "reviewer".into();
        spec.review_of = Some(ticket.id);
        s.commands.push(command);
    }
    let reviews = sessions_for_page(s, project, Page::Reviewer);
    assert_eq!(reviews.len(), 3);
    assert_eq!(reviews.iter().filter(|c| controller_archived(s, c)).count(), 2);
    assert!(reviews.iter().all(|c| session_title(s, c) == task_summary(s, &ticket)));
    assert!(sessions_for_page(s, project, Page::Orchestrator).is_empty());
    assert!(sessions_for_page(s, project, Page::Sessions).is_empty());
    for review in &reviews {
        assert_eq!(intent_run_role(review), "Reviewer");
        assert_eq!(
            session_archived_for_page(s, review, Page::Reviewer, 0, &Default::default()),
            controller_archived(s, review),
        );
    }
    for (role, label, read_only) in [
        ("orchestrator-question", "Orchestrator", true),
        ("supervisor", "Supervisor", true),
        ("orchestrator-memory", "Memorizer", true),
        (MERGER_ROLE, "Integrator", false),
    ] {
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = role.into();
        spec.read_only = read_only;
        s.commands.push(command.clone());
        let listed = sessions_for_page(s, project, Page::Sessions);
        assert!(listed.is_empty());
        assert_eq!(intent_run_role(&command), label);
    }
    let activity = sessions_for_page(s, project, Page::ProjectActivity);
    assert_eq!(activity.len(), 3);
    assert!(activity.iter().all(|c| matches!(intent_run_role(c), "Orchestrator" | "Supervisor" | "Memorizer")));
    assert!(sessions_for_page(s, ProjectId::new(), Page::Sessions).is_empty());
}

#[test]
fn controller_title_fallback_uses_role_not_the_shared_workspace_name() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.streams[0].goal = "Orchestrator".into();
    let mut command = s.commands[0].clone();
    command.agent_spec.as_mut().unwrap().read_only = true;
    for (role, expected) in [
        ("supervisor", "Supervisor-Auswertung"),
        ("orchestrator", "Orchestrator-Auswertung"),
        ("orchestrator-question", "Orchestrator-Rückfragenauswertung"),
        ("orchestrator-memory", "Memorizer-Wissensauswertung"),
        ("memorizer", "Memorizer-Wissensauswertung"),
    ] {
        command.agent_spec.as_mut().unwrap().role = role.into();
        for title in [None, Some("  ".to_string()), Some(format!("Factory {}", command.session_root()))] {
            s.session_titles.clear();
            if let Some(title) = title {
                s.session_titles.insert(command.session_id(), title);
            }
            assert_eq!(session_title(s, &command), expected);
        }
        s.session_titles.insert(command.session_id(), "Eigener OpenCode-Titel".into());
        assert_eq!(session_title(s, &command), "Eigener OpenCode-Titel");
    }
    s.session_titles.clear();
    command.agent_spec.as_mut().unwrap().read_only = false;
    assert_eq!(session_title(s, &command), "Orchestrator");
    assert!(sessions_for_page(s, project, Page::Sessions).is_empty());
}

#[test]
fn assignment_hides_closed_sessions_and_uses_opencode_titles() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = sessions(snapshot, project, false)[0].clone();
    snapshot.session_titles.insert(
        command.session_id(),
        "Dateiimport und Vorschau verbessern".into(),
    );
    assert_eq!(
        session_title(snapshot, &command),
        "Dateiimport und Vorschau verbessern"
    );
    assert_eq!(assignable_sessions(snapshot, project).len(), 1);
    snapshot.session_closures.push(SessionClosure {
        request_id: RequestId::new(),
        root_command_id: command.session_root(),
        last_command_id: command.id,
        session_id: command.session_id(),
        reason: "geschlossen".into(),
        closed_unix_ms: 1,
    });
    assert!(assignable_sessions(snapshot, project).is_empty());
    // Closed sessions remain readable in the session archive.
    assert_eq!(sessions(snapshot, project, false).len(), 1);
    app.open_session(project, command.session_root());
    assert_eq!(app.tabs[0].title, "Dateiimport und Vorschau verbessern");
}

#[test]
fn selected_execution_details_survive_compact_session_refreshes() {
    let mut app=fixture();
    let full=app.snapshot.as_ref().unwrap().commands[0].clone();
    app.open_session(app.settings.project.unwrap(),full.session_root());
    let compact=Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_spec.as_mut().unwrap();
    compact.prompt.clear();
    compact.user_prompt=None;
    app.backend.emit_for_test(crate::backend::Event::SessionExecution(full.session_root(),full.id,Ok(full.clone())));
    app.receive();
    assert_eq!(app.tabs[0].execution_details[&full.id],full);
    let snapshot=app.snapshot.as_ref().unwrap();
    app.backend.emit_for_test(crate::backend::Event::SessionContext(full.session_root(),None,
        Ok(factory_protocol::desktop_reads::SessionContext {
            streams:snapshot.streams.clone(),commands:snapshot.commands.clone(),
            questions:Vec::new(),next_before:None,
        })));
    app.receive();
    assert_eq!(app.tabs[0].execution_details[&full.id].agent_spec.as_ref().unwrap().prompt,"Test");
    assert!(app.snapshot.as_ref().unwrap().commands[0].agent_spec.as_ref().unwrap().prompt.is_empty());
}

#[test]
fn inactive_intent_tab_keeps_its_caption_when_paged_context_disappears() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].key = "YOLO-206".into();
    s.tickets[0].intent_title = Some("Factory-Projektverwaltung vereinheitlichen".into());
    let intent = s.tickets[0].id;
    app.view_intent(intent);
    let expected = app.tabs[0].display_title(app.snapshot.as_deref()).into_owned();
    app.active_tab = 0;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets.clear();
    assert_eq!(app.tabs[0].display_title(app.snapshot.as_deref()), expected);
    assert_eq!(app.tabs[0].display_title(None), expected);
    app.active_tab = 1;
    assert_eq!(app.window_title(), format!("Projekt 界 — {expected}"));
    // An unrelated intent on the same session must not relabel an explicitly bound tab.
    let mut other = fixture().snapshot.as_ref().unwrap().tickets[0].clone();
    other.id = TicketId::new();
    other.intent_title = Some("Unrelated".into());
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets.push(other);
    assert_eq!(app.tabs[0].display_title(app.snapshot.as_deref()), expected);
}

#[test]
fn opencode_tab_and_window_start_with_the_assigned_intent() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = snapshot.commands[0].clone();
    let intent = snapshot.tickets[0].id;
    let title = "Bildvergrößerung und Anhangsvorschau verbessern";
    let expected = format!("YOLO-123: {title}");
    snapshot.tickets[0].key = "YOLO-123".into();
    snapshot.tickets[0].prompt = Some("Bitte die Vorschau bei großen Bildern verbessern.".into());
    snapshot.tickets[0].intent_title = Some(title.into());
    snapshot.tickets[0].execution_command = None;
    snapshot.streams[0].ticket_ids.clear();
    snapshot.session_titles.insert(command.session_id(), "OpenCode-Vorschau".into());

    app.open_session(project, command.session_root());
    assert_eq!(app.tabs[0].display_title(app.snapshot.as_deref()), "OpenCode-Vorschau");
    assert_eq!(app.window_title(), "Projekt 界 — YoloForge");

    // A snapshot update applies the assignment without reopening the tab.
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].execution_command = Some(command.id);
    assert_eq!(app.tabs[0].display_title(app.snapshot.as_deref()), expected.as_str());
    assert_eq!(app.window_title(), format!("Projekt 界 — {expected}"));

    app.active_tab = 0;
    assert_eq!(app.window_title(), "Projekt 界 — YoloForge");
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let title = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.starts_with("YOLO-123: Bild") => Some(text),
            _ => None,
        }).expect("The background tab must keep the Intent title");
        let visible: String = title.galley.rows[0].glyphs.iter().map(|glyph| glyph.chr).collect();
        assert!(expected.starts_with(&visible) && visible.len() < expected.len() && !visible.ends_with('…'), "{visible}");
    }

    app.tabs.clear();
    app.view_intent(intent);
    assert!(app.dialog.is_none());
    assert_eq!(app.tabs[app.active_tab - 1].root, command.session_root());
    assert_eq!(app.window_title(), format!("Projekt 界 — {expected}"));
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].intent_title = Some("Bildvorschau aktualisieren".into());
    assert_eq!(app.window_title(), "Projekt 界 — YOLO-123: Bildvorschau aktualisieren");
}

#[test]
fn advanced_intent_composer_does_not_offer_existing_sessions() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let command = sessions(app.snapshot.as_ref().unwrap(), project, false)[0].clone();
    let title =
        "Dateiimport verbessern und lange OpenCode-Sessiontitel ohne Abschneiden darstellen";
    Arc::make_mut(app.snapshot.as_mut().unwrap())
        .session_titles
        .insert(command.session_id(), title.into());
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    if let Dialog::Task(task) = &mut dialog { task.advanced = true; }
    let id = if let Dialog::Task(task) = &dialog {
        task.id
    } else {
        unreachable!()
    };
    let mut draw = || {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(938.0, 700.0),
                )),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        )
    };
    for _ in 0..4 {
        let _ = draw();
    }
    let mut text = vec![];
    for shape in draw().shapes { shape_text(&shape.shape, &mut text); }
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-target", id)))).is_none());
    assert!(text.iter().any(|label| label == "Projektwissen hinzufügen"));
    assert!(!text.iter().any(|label| label == title || label == "Auto Runner"));
    if let Dialog::Task(task) = &dialog {
        assert_eq!(task.draft.requested_session, None);
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn task_composer_has_attachments_above_prompt_and_fixed_footer_actions() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
    let id = if let Dialog::Task(task) = &mut dialog {
        task.advanced = true;
        task.draft
            .files
            .push(PromptFile::from_bytes("notizen.txt".into(), b"Vorschau").unwrap());
        task.id
    } else {
        unreachable!()
    };
    for _ in 0..5 {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(938.0, 560.0),
                )),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        );
    }
    let rect = |id| ctx.data_mut(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let tile = rect(egui::Id::new(("test-attachment-tile", "notizen.txt")));
    let prompt = rect(egui::Id::new("test-task-prompt"));
    let target = rect(egui::Id::new(("test-task-knowledge", id)));
    let add = rect(egui::Id::new((
        "test-icon-button",
        "Bilder und Dateien hinzufügen",
    )));
    assert!(ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((
        "test-icon-button", "Bild aus Zwischenablage einfügen",
    )))).is_none());
    let mcps = rect(egui::Id::new(("test-task-mcps", id)));
    let submit = rect(egui::Id::new(("test-task-action", id, false)));
    let draft = rect(egui::Id::new(("test-task-as-draft", id)));
    let keep = rect(egui::Id::new(("test-task-keep-open", id)));
    assert!(tile.bottom() <= prompt.top());
    assert!(prompt.bottom() <= target.top());
    for action in [add, mcps] {
        assert!(
            (action.center().y - target.center().y).abs() < 1.0,
            "{target:?} {action:?}"
        );
    }
    assert!(
        target.right() < add.left() && add.right() < mcps.left()
    );
    assert!(submit.top() > mcps.bottom());
    for action in [draft, keep] {
        assert!((action.center().y - submit.center().y).abs() < 1.0);
    }
    assert!(keep.right() < draft.left() && draft.right() < submit.left());
    assert!(draft.left() - keep.right() >= 23.0);
    assert!(submit.left() - draft.right() >= 23.0);
    assert!((submit.width() - 200.0).abs() < 1.0);
    assert!((submit.right() - prompt.right() - 12.0).abs() < 2.0);
    let divider = rect(egui::Id::new(("test-task-footer-divider", id)));
    assert!(divider.top() > mcps.bottom() && divider.bottom() < submit.top());
    let pos = target.center();
    let draw = |app: &mut App, dialog: &mut Dialog, events| ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(938.0, 560.0))),
            events,
            ..Default::default()
        },
        |ctx| { dialog.show(ctx, app); },
    );
    for pressed in [true, false] {
        let _ = draw(&mut app, &mut dialog, vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
            },
        ]);
    }
    let _ = draw(&mut app, &mut dialog, vec![]);
    let Dialog::Task(task) = &dialog else { unreachable!() };
    assert!(!task.draft.include_project_knowledge);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn new_intent_ignores_the_previous_global_opt_out_but_restores_its_own_draft() {
    let mut app = fixture();
    app.online = false;
    let project = app.settings.project.unwrap();
    app.settings = serde_json::from_value(json!({
        "project": project,
        "task_include_project_knowledge": false,
    })).unwrap();

    app.new_task();
    let Some(Dialog::Task(task)) = app.dialog.take() else { unreachable!() };
    assert!(task.draft.include_project_knowledge);

    let mut saved = serde_json::to_value(task.draft).unwrap();
    saved["prompt"] = json!("Entwurf");
    for setting in [None, Some(false), Some(true)] {
        saved.as_object_mut().unwrap().remove("include_project_knowledge");
        if let Some(setting) = setting {
            saved["include_project_knowledge"] = json!(setting);
        }
        app.settings.task_drafts = vec![serde_json::from_value(saved.clone()).unwrap()];
        app.new_task();
        let Some(Dialog::Task(task)) = app.dialog.take() else { unreachable!() };
        assert_eq!(task.draft.prompt, "Entwurf");
        assert_eq!(task.draft.include_project_knowledge, setting.unwrap_or(false));
    }
}

#[test]
fn task_actions_wait_for_confirmation_then_toast_and_close_or_start_fresh() {
    for (action, draft, stays_open) in [("queue", false, false), ("new", false, true), ("draft", true, false), ("draft-new", true, true),
        ("chat-queue", false, false), ("chat-new", false, true), ("chat-draft", true, false)] {
        let direct = action.starts_with("chat-").then(CommandId::new);
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(INTENT_RUNNER_CAPABILITY.into());
        let selected = draft.then_some(snapshot.runners[0].id);
        app.online = true;
        app.settings.task_as_draft = draft;
        app.settings.task_keep_open = stays_open;
        let ctx = app.backend.context().clone();
        let project = app.settings.project.unwrap();
        let mut dialog = Dialog::task(app.server.clone(), project, None);
        let Dialog::Task(task) = &mut dialog else { unreachable!() };
        let task_id = task.id;
        task.direct_conversion = direct.map(|id| (id, None, false));
        task.draft.prompt = "Erste Aufgabe".into();
        task.draft.include_project_knowledge = false;
        task.draft.requested_runner = selected;
        task.draft.files.push(PromptFile::from_bytes("notiz.txt".into(), b"Anhang").unwrap());
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0));
        let draw = |dialog: &mut Dialog, app: &mut App, events| {
            let mut closed = false;
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(screen), events, ..Default::default()
            }, |ctx| { closed = dialog.show(ctx, app); });
            (closed, output)
        };
        for _ in 0..4 {
            assert!(!draw(&mut dialog, &mut app, vec![]).0);
        }
        let button_id = egui::Id::new(("test-task-action", task_id, false));
        let button_rect = ctx.data_mut(|d| d.get_temp::<egui::Rect>(button_id)).unwrap();
        let modal_id = egui::Id::new(("factory-task", task_id));
        assert!((button_rect.width() - 200.0).abs() < 1.0, "{action}: {button_rect:?}");
        assert!(!draw(&mut dialog, &mut app, enter_events(egui::Modifiers::SHIFT)).0);
        assert!(app.settings.pending.is_empty());
        let Dialog::Task(task) = &dialog else { unreachable!() };
        assert_eq!(task.draft.prompt, "Erste Aufgabe\n");
        assert!(!draw(&mut dialog, &mut app, vec![]).0);
        if direct.is_some() {
            let mut labels = vec![];
            for shape in &draw(&mut dialog, &mut app, vec![]).1.shapes { shape_text(&shape.shape, &mut labels); }
            let expected = match (draft, stays_open) {
                (true, _) => crate::tr!("Entwurf"),
                (false, true) => crate::tr!("Einreihen & neu"),
                (false, false) => crate::tr!("Einreihen"),
            };
            assert!(labels.iter().any(|label| label == expected));
            assert!(!labels.iter().any(|label| label == crate::tr!("Archivieren")));
            for control in ["test-task-as-draft", "test-task-keep-open"] {
                assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((control, task_id)))).is_some());
            }
        }
        let dialog_rect = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let close_rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect"))).unwrap();
        let advanced_rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-advanced", task_id)))).unwrap();
        assert!(!draw(&mut dialog, &mut app, enter_events(egui::Modifiers::NONE)).0);
        assert_eq!(app.settings.pending.len(), 1, "{action}");
        assert!(app.notices.is_empty());
        let request = &app.settings.pending[0];
        let submission = if let Some(id) = direct {
            assert_eq!(request.path, format!("/v1/directs/{id}/finish/intent/none/without-changes"));
            &request.body["submission"]
        } else { &request.body };
        assert_eq!(submission["draft"], draft);
        assert_eq!(submission["include_project_knowledge"], false);
        assert_eq!(submission["task"]["prompt"], "Erste Aufgabe\n");
        if let Some(runner) = selected {
            assert_eq!(submission["runner_selection"]["runner_id"], json!(runner));
        } else {
            assert!(submission.get("runner_selection").is_none());
        }
        let request_id = request.id;
        let original_body = request.body.clone();
        for _ in 0..2 {
            assert!(!draw(&mut dialog, &mut app, vec![]).0);
        }
        let (closed, output) = draw(&mut dialog, &mut app, vec![]);
        assert!(!closed);
        assert_eq!(ctx.memory(|m| m.area_rect(modal_id)), Some(dialog_rect));
        let cover = output.shapes.iter().position(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == dialog_rect && rect.fill == egui::Color32::from_black_alpha(200)
        )).expect("the entire dialog is dimmed");
        assert!(output.shapes[cover + 1..].iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Path(path) if !path.points.is_empty() && path.points.iter().all(|point|
                (point.distance(dialog_rect.center()) - 14.0).abs() < 0.1)
        )), "spinner must be centered over the dimmed dialog");
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(!text.iter().any(|t| t == crate::tr!("Wird übertragen …")));
        if action == "queue" {
            for rect in [button_rect, close_rect, advanced_rect] {
                assert_hover_tooltip(&ctx, rect.center(), crate::tr!("Der Intent wird gerade übertragen."), |events| {
                    let (closed, output) = draw(&mut dialog, &mut app, events);
                    assert!(!closed);
                    output
                });
            }
        }
        assert!(!draw(&mut dialog, &mut app, click_events(close_rect.center())).0);
        assert!(!draw(&mut dialog, &mut app, click_events(advanced_rect.center())).0);
        assert!(matches!(&dialog, Dialog::Task(task) if !task.advanced));
        assert!(!draw(&mut dialog, &mut app, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]).0);
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].id, request_id);
        assert_eq!(app.settings.pending[0].body, original_body);
        if stays_open {
            app.backend.emit_for_test(crate::backend::Event::Request(
                request_id,
                Err(crate::backend::Failure { message: "Keine Bestätigung".into(), uncertain: true }),
            ));
            app.receive();
            let (closed, output) = draw(&mut dialog, &mut app, vec![]);
            assert!(!closed);
            let mut text = vec![];
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(!text.iter().any(|t| t == crate::tr!("Gespeicherte Anfrage wird automatisch abgeglichen.")));
            assert!(app.notices.is_empty(), "Automatic delivery recovery must not show an error toast");
            assert!(app.gui_log.iter().any(|(_, severity, message)|
                *severity == crate::diagnostics::Severity::Warn && message == "Keine Bestätigung"));
            assert!(app.delivery_waiting(request_id));
            assert_eq!(app.settings.pending.len(), 1);
            assert_eq!(app.settings.pending[0].id, request_id);
            assert_eq!(app.settings.pending[0].body, original_body);
            assert!(matches!(&dialog, Dialog::Task(task) if task.draft.prompt == "Erste Aufgabe\n"));
        }
        let (response, queued_notice) = if action == "queue" {
            (json!({}), crate::tr!("Aufgabe eingereiht."))
        } else {
            let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
            ticket.id = TicketId::new();
            ticket.key = "YOLO-8".into();
            ticket.draft = draft;
            ticket.status = if draft { TicketState::Draft } else { TicketState::Backlog };
            (json!(ticket), "Intent YOLO-8 eingereiht.")
        };
        app.backend.emit_for_test(crate::backend::Event::Request(request_id, Ok(response)));
        app.receive();
        let (closed, output) = draw(&mut dialog, &mut app, vec![]);
        assert_eq!(closed, !stays_open);
        assert!(app.settings.pending.is_empty());
        assert!(!app.delivery_waiting(request_id));
        assert_eq!(app.notices.len(), 1);
        assert_eq!(app.notices[0].0, if draft { crate::tr!("Entwurf gespeichert.") } else { queued_notice });
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert!(!text.iter().any(|t| t == "Aufgabe auf dem Server gespeichert."));
        if stays_open {
            let Dialog::Task(task) = &dialog else { unreachable!() };
            assert_ne!(task.id, task_id);
            assert_eq!(task.draft.project, project);
            assert!(task.draft.prompt.is_empty() && task.draft.files.is_empty());
            assert!(task.draft.include_project_knowledge);
            assert!(task.draft.ticket.is_none() && task.request.is_none());
            assert!(task.draft.requested_session.is_none());
            assert!(task.direct_conversion.is_none());
        }
    }
}

#[test]
fn native_file_drop_shows_target_and_attaches_images_and_files_to_the_open_draft() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Notizen Grüße.txt");
    std::fs::write(&file, "Anhang aus dem Dateimanager").unwrap();
    let image = dir.path().join("Bild.png");
    image::RgbaImage::new(2, 2).save(&image).unwrap();
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.dialog = Some(Dialog::task(
        app.server.clone(),
        app.settings.project.unwrap(),
        None,
    ));
    let output = ctx.run(
        egui::RawInput {
            hovered_files: vec![egui::HoveredFile {
                path: Some(file.clone()),
                ..Default::default()
            }],
            ..Default::default()
        },
        |ctx| {
            crate::design::file_drop_overlay(ctx, true);
        },
    );
    assert!(output.shapes.iter().any(|s| matches!(&s.shape,egui::epaint::Shape::Text(t) if t.galley.job.text.contains("hier loslassen"))));
    let _ = ctx.run(
        egui::RawInput {
            dropped_files: vec![file, image]
                .into_iter()
                .map(|path| egui::DroppedFile {
                    path: Some(path),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        },
        |ctx| app.handle_file_drop(ctx),
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        app.receive();
        if let Some(Dialog::Task(task)) = &app.dialog {
            if task.draft.files.len() == 1 && task.draft.images.len() == 1 {
                assert_eq!(task.draft.files[0].name, "Notizen Grüße.txt");
                assert_eq!(task.draft.images[0].name, "Bild.png");
                assert!(task.dirty);
                break;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "Drop must reach the draft: {:?}",
            app.notices
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn question_groups_and_read_only_session_tabs_keep_stable_identity() {
    let mut app = fixture();
    let s = app.snapshot.clone().unwrap();
    let p = app.settings.project.unwrap();
    let groups = question_groups(&s, p, true);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups.values().next().unwrap().len(), 2);
    let c = &s.commands[0];
    app.open_session(p, c.session_root());
    app.open_session(p, c.session_root());
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.active_tab, 1);
    assert!(app.settings.pending.is_empty());
    app.tabs.clear();
    assert_eq!(s.commands[0].state, CommandState::Accepted);
}

#[test]
fn deferred_attachments_cannot_be_edited_or_resubmitted_as_empty_files() {
    let mut app = fixture();
    app.online = false;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.payloads_deferred = true;
    let ticket = &mut snapshot.tickets[0];
    ticket.files.push(PromptFile {
        name: "original.txt".into(),
        mime: "text/plain".into(),
        data: String::new(),
    });
    let id = ticket.id;
    ticket.draft = true;
    app.edit_task(id);
    assert!(
        app.dialog.is_none(),
        "Offline editing must never bypass server-side admission"
    );
    assert!(app.settings.pending.is_empty());
    assert!(app.settings.task_drafts.is_empty());
    assert!(
        app.task_loading.is_empty(),
        "Offline loading must not create a network request"
    );
}

#[test]
fn task_list_shows_only_one_tooltip_for_elided_title_and_prompt() {
    let mut app = fixture();
    app.online = true;
    let title = "Ein langer Titel für die Intentliste. ".repeat(12);
    let prompt = "Ein langer Prompt mit normalem Text. ".repeat(20);
    let ticket = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
    ticket.intent_title = Some(title.clone());
    ticket.prompt = Some(prompt.clone());

    let ctx = app.backend.context().clone();
    ctx.style_mut(|style| style.interaction.tooltip_delay = 0.0);
    let mut draw = |events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let _ = draw(vec![]);
    let output = draw(vec![]);
    let elided_label_center = |text| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(shape) if shape.galley.text() == text && shape.galley.elided => {
            Some(shape.visual_bounding_rect().center())
        }
        _ => None,
    }).expect("Expected an elided label in the list");

    for (pos, hovering_title) in [(elided_label_center(title.as_str()), true), (elided_label_center(prompt.as_str()), false)] {
        let _ = draw(vec![egui::Event::PointerMoved(pos)]);
        let mut output = draw(vec![]);
        for _ in 0..7 {
            output = draw(vec![]);
        }
        let mut text = vec![];
        for shape in output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        // The labels themselves paint once; only the hovered text is repeated in its tooltip.
        assert_eq!(text.iter().filter(|s| *s == &title).count(), if hovering_title { 2 } else { 1 });
        assert_eq!(text.iter().filter(|s| *s == &prompt).count(), if hovering_title { 1 } else { 2 });
    }
}

#[test]
fn task_list_shows_full_width_prompt_and_metadata_without_footer_actions() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        check_task_list_layout(size);
    }
}

fn check_task_list_layout(size: egui::Vec2) {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    app.online = true;
    let prompt = format!("{}\nLetzte Zeile", "Ein langer Prompt mit normalem Text. ".repeat(30));
    let ticket = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
    ticket.key = "TEST-1".into();
    ticket.intent_title = Some("Aufgabe Grüße".into());
    ticket.prompt = Some(prompt.clone());
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = snapshot.commands[0].id;
    snapshot.tickets[0].execution_command = Some(command);
    snapshot.token_totals.by_execution.insert(command, 1234);
    snapshot.token_totals.by_intent.insert(snapshot.tickets[0].id,1234);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    size,
                )),
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    for _ in 0..4 {
        let _ = draw(&mut app);
    }
    let output = draw(&mut app);
    let mut text = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(text.iter().any(|s| s == "Aufgabe Grüße"));
    let date = timestamp(app.snapshot.as_ref().unwrap().tickets[0].created_unix_ms);
    let footer = format!("0 Anhänge · {date}");
    assert!(text.contains(&footer), "{text:?}");
    assert!(text.iter().any(|s| s == "1.234 Tks"));
    assert!(!text.iter().any(|s| s == "Anzeigen"));
    assert!(!text.iter().any(|s| s == "OpenCode anzeigen"));
    for removed in [
        "Details",
        "Zur Frage",
        "aktualisiert",
        "Vollständiger Prompt",
        "Datei-Anhänge",
    ] {
        assert!(
            !text.iter().any(|s| s.contains(removed)),
            "{removed}: {text:?}"
        );
    }
    let s = app.snapshot.as_ref().unwrap();
    let id = s.tickets[0].id;
    let status_label = format!("TEST-1: {}", TicketState::ImplementationNeedsReply.label_de());
    assert!(text.contains(&status_label));
    let title = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-row-title", id))))
        .unwrap();
    let pills: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-row-pills", id)))).unwrap();
    let painted_text = |text: &str| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(shape) if shape.galley.text() == text => Some(shape),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing text: {text}"))
    };
    let reference = painted_text(&status_label).visual_bounding_rect();
    assert!(reference.right() < title.left() && reference.y_range().intersects(title.y_range()));
    assert!((painted_text("Aufgabe Grüße").pos.x - title.left()).abs() < 1.0);
    assert!(title.left() - reference.right() < 24.0, "title must follow the ticket number");
    let preview = painted_text(&prompt);
    let metadata = painted_text(&footer).visual_bounding_rect();
    assert_eq!(preview.galley.rows.len(), 3);
    assert_eq!(preview.galley.rows[2].glyphs.last().unwrap().chr, '…');
    assert_eq!(preview.galley.job.sections[0].format.font_id.size, 13.0);
    assert_eq!(painted_text("Aufgabe Grüße").galley.job.sections[0].format.font_id.size, 14.0);
    assert!(title.bottom() < preview.pos.y && preview.visual_bounding_rect().bottom() < metadata.top());
    assert!(preview.pos.x < reference.left());
    assert!((preview.pos.x + preview.galley.job.wrap.max_width - pills.right()).abs() < 1.0);
    assert!(title.right() <= pills.left() && title.y_range().intersects(pills.y_range()), "{title:?} {pills:?}");
    let card: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-card", id)))).unwrap();
    let milestone = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == egui_phosphor::regular::PLUGS_CONNECTED
            && card.contains_rect(text.visual_bounding_rect()) => Some(text.visual_bounding_rect()),
        _ => None,
    }).expect("Integration milestone inside the Intent card");
    assert!(metadata.right() < milestone.left());
    assert!(card.contains_rect(milestone) && card.bottom() - milestone.bottom() < 20.0);
    let (_, border, _) = crate::overview::intent_card_appearance(s, &s.tickets[0]);
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect == card && r.fill == crate::design::FLOW_TASK_FILL.gamma_multiply(0.8))),
        "Inactive Intent cards retain a slightly translucent fill");
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect == card && r.corner_radius == egui::CornerRadius::same(10) && r.stroke == egui::Stroke::new(1.0_f32, border))));
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect.left() == card.left() && r.rect.top() == card.top() + 12.0 && r.rect.width() == 3.0 && r.fill == border)));
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.commands.clear();
    s.streams.clear();
    s.questions.clear();
    let ticket = &mut s.tickets[0];
    ticket.execution_command = None;
    ticket.status = TicketState::Draft;
    ticket.draft = true;
    let draft_prompt = "\r\nErste Zeile\r\n \t\r\n  Zweite Zeile\r\n\r\nDritte Zeile\r\n";
    ticket.prompt = Some(draft_prompt.into());
    s.editable_tasks.clear();
    app.task_filter = TaskBucket::Draft.index();
    for _ in 0..3 {
        let _ = draw(&mut app);
    }
    let output = draw(&mut app);
    text.clear();
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(text.contains(&format!("TEST-1: {}", crate::tr!("Entwurf"))));
    assert!(!text.iter().any(|s| s == "Bearbeiten" || s == "Einreihen"));
    assert!(text.iter().any(|s| s == "1.234 Tks"),
        "Returning an Intent to draft must retain its lifetime token total");
    assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].prompt.as_deref(), Some(draft_prompt));
    let mut compact_preview_visible = false;
    for shape in &output.shapes {
        if let egui::epaint::Shape::Text(shape) = &shape.shape {
            if shape.galley.text() == "Erste Zeile\n  Zweite Zeile\nDritte Zeile" {
                assert_eq!(shape.galley.rows.len(), 3);
                assert!(!shape.galley.elided);
                compact_preview_visible = true;
            }
        }
    }
    assert!(compact_preview_visible && text.contains(&footer));
    assert!(!text.iter().any(|s| s == "OpenCode anzeigen"));
    assert!(
        app.settings.pending.is_empty(),
        "Rendering must not reserve or release tasks"
    );
}

#[test]
fn failed_intent_can_be_deleted_from_its_detail_menu_with_confirmation() {
    check_intent_trash(CommandState::Failed);
}

#[test]
fn blocked_publication_offers_delete_without_retry() {
    check_intent_trash(CommandState::Succeeded);
}

#[test]
fn waiting_input_offers_delete_without_an_answer() {
    check_intent_trash(CommandState::Accepted);
}

fn check_intent_trash(state: CommandState) {
    let publication_blocked = state == CommandState::Succeeded;
    let mut app = fixture();
    app.online = true;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    if publication_blocked {
        s.server_capabilities.push(factory_protocol::DELETE_INACTIVE_TASK_CAPABILITY.into());
        let command = &mut s.commands[0];
        command.state = CommandState::Succeeded;
        let mut agent = command.agent_progress.clone().unwrap();
        agent.phase = AgentPhase::Succeeded;
        agent.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\nProject checkout dirty");
        command.result = Some(CommandOutput::Agent { agent: agent.clone() });
        command.agent_progress = Some(agent);
    } else {
        s.commands[0].state = state;
        if state == CommandState::Accepted {
            s.server_capabilities.push(factory_protocol::DELETE_TASK_CAPABILITY.into());
            s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
        }
    }
    s.tickets[0].status = TicketState::RecoveryQueued;
    s.tickets[0].execution_command = Some(s.commands[0].id);
    if publication_blocked {
        assert!(!retryable_task(s, &s.tickets[0]));
    }
    let id = s.tickets[0].id;
    let ctx = app.backend.context().clone();
    ctx.style_mut(|style| style.animation_time = 0.0);
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let rect = |which| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new((which, id)))).unwrap();
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-detail-delete", id)))).is_none());
    let _ = draw(&mut app, click_events(rect("test-task-card").left_center() + egui::vec2(6.0, 0.0)));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let more = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more"))).unwrap();
    let _ = draw(&mut app, click_events(more.center()));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let trash = rect("test-task-detail-delete");
    if state == CommandState::Failed {
        assert_server_compatibility_tooltip(&ctx, trash.center(), |events| draw(&mut app, events));
        let _ = draw(&mut app, click_events(trash.center()));
        assert!(app.dialog.is_none());
        assert!(app.settings.pending.is_empty());
        assert_eq!(app.tabs.len(), 1);
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(DELETE_FAILED_TASK_CAPABILITY.into());
        let delete_id = egui::Id::new(("test-task-detail-delete", id));
        ctx.data_mut(|d| d.remove::<egui::Rect>(delete_id));
        let _ = draw(&mut app, vec![]);
        if ctx.data(|d| d.get_temp::<egui::Rect>(delete_id)).is_none() {
            let _ = draw(&mut app, click_events(more.center()));
        }
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    }
    let _ = draw(&mut app, click_events(rect("test-task-detail-delete").center()));
    assert!(matches!(app.dialog, Some(Dialog::Form(_))));
    assert!(app.settings.pending.is_empty());
    let draw_dialog = |app: &mut App| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        ..Default::default()
    }, |ctx| app.draw_dialog(ctx));
    let _ = draw_dialog(&mut app);
    let output = draw_dialog(&mut app);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line.contains("Dateien bleiben erhalten")), "{text:?}");
    assert!(text.iter().any(|line| line == crate::tr!("Löschen")), "{text:?}");
    assert!(text.iter().any(|line| line == crate::tr!("Abbrechen")), "{text:?}");
}

#[test]
fn task_buckets_open_the_intent_view_or_draft_editor() {
    for (bucket, state) in [
        (TaskBucket::Current, TicketState::ImplementationNeedsReply),
        (TaskBucket::Current, TicketState::DiscussionQueued),
        (TaskBucket::Draft, TicketState::Draft),
        (TaskBucket::Archive, TicketState::Done),
        (TaskBucket::Archive, TicketState::Cancelled),
    ] {
        let mut app = fixture();
        app.online = true;
        let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let id = s.tickets[0].id;
        let draft = state == TicketState::Draft;
        let no_run = matches!(state, TicketState::Draft | TicketState::DiscussionQueued | TicketState::Cancelled);
        s.tickets[0].draft = draft;
        s.tickets[0].status = state;
        if no_run {
            s.tickets[0].execution_command = None;
            s.commands.clear();
            s.streams.clear();
            s.questions.clear();
        }
        if state == TicketState::Done {
            s.questions.clear();
            s.commands[0].state = CommandState::Succeeded;
            s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        }
        app.task_filter = bucket.index();
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(820.0, 560.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            )
        };
        for _ in 0..4 {
            let _ = draw(&mut app, vec![]);
        }
        let rect: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-card", id)))).unwrap();
        let pos = rect.left_center() + egui::vec2(6.0, 0.0);
        let _ = draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        if draft {
            assert!(matches!(app.dialog, Some(Dialog::TaskEditing { id: edited, enqueue: false, .. }) if edited == id));
            assert!(app.detail.is_none());
            continue;
        }
        assert!(app.dialog.is_none());
        assert!(app.settings.pending.is_empty());
        let tab = &app.tabs[app.active_tab - 1];
        assert_eq!(tab.intent, Some(id));
        assert_eq!(tab.awaiting_session, no_run);
        let more = egui::Id::new("test-session-more");
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
            ctx.data_mut(|d| d.remove::<egui::Rect>(more));
            for _ in 0..4 {
                let _ = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| app.draw_shell(ctx));
            }
            assert!(ctx.data(|d| d.get_temp::<egui::Rect>(more)).is_some());
        }
        assert!(app.settings.pending.is_empty());
        assert!(app.settings.task_drafts.is_empty());
    }
}

#[test]
fn intent_details_show_clickable_images_above_the_prompt_and_icons_in_settings() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let ticket = &mut snapshot.tickets[0];
    let (id, revision) = (ticket.id, ticket.revision);
    ticket.status = TicketState::Backlog;
    ticket.execution_command = None;
    ticket.prompt = Some("Prompt mit Bild und Datei".into());
    ticket.images.push(PromptImage { name: "screenshot.png".into(), mime: "image/png".into(), data: "AA==".into() });
    ticket.files.push(factory_core::PromptFile::from_bytes("notes.txt".into(), b"notes").unwrap());
    app.task_payloads.insert(id, Arc::new(ticket.clone()));
    app.view_intent(id);
    app.tabs[0].phase_log = Some("intent");
    app.tabs[0].intent_settings.value = Some(Some(factory_protocol::IntentSettings {
        revision, include_project_knowledge: true, grill_me: false,
        local_mcps: vec![], models: None,
    }));

    let ctx = app.backend.context().clone();
    let key = format!("intent/{id}/{}/0", revision.0);
    let texture = ctx.load_texture("test-intent-thumbnail",
        egui::ColorImage::filled([80, 60], egui::Color32::BLUE), Default::default());
    app.previews.insert(key.clone(), Some(Ok(texture)));
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events, ..Default::default()
    }, |ctx| {
        app.draw_shell(ctx);
        app.draw_dialog(ctx);
    });
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let output = draw(&mut app, vec![]);
    let thumb: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-image-surface", &key)))).unwrap();
    fn text_rect(shape: &egui::epaint::Shape, prefix: &str) -> Option<egui::Rect> {
        match shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text == prefix ||
                (prefix == "Runner:" && text.galley.job.text.starts_with(prefix)) =>
                Some(text.galley.rect.translate(text.pos.to_vec2())),
            egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(|s| text_rect(s, prefix)),
            _ => None,
        }
    }
    let text = |prefix| output.shapes.iter().find_map(|s| text_rect(&s.shape, prefix)).unwrap();
    let line_height = ctx.fonts_mut(|f| f.row_height(&egui::FontId::monospace(crate::conversation::CLI_FONT_SIZE)));
    assert!(thumb.top() - text("Prompt").bottom() >= line_height - 1.0);
    assert!(thumb.bottom() < text("Prompt mit Bild und Datei").top());
    assert!(text("Runner:").top() - text("Settings").bottom() >= line_height - 1.0);
    let mut lines = vec![];
    for shape in &output.shapes { shape_text(&shape.shape, &mut lines); }
    for icon in [egui_phosphor::regular::CHECK_CIRCLE, egui_phosphor::regular::X] {
        assert!(lines.iter().any(|line| line == icon));
    }
    assert!(lines.iter().any(|line| line.contains("notes.txt")));
    assert!(!lines.iter().any(|line| line.contains("screenshot.png")));
    let _ = draw(&mut app, click_events(thumb.center()));
    assert!(app.image_preview.is_some(), "The thumbnail opens the shared image dialog");
}

#[test]
fn waiting_intent_tab_reuses_the_assigned_session_without_closing_a_dialog() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let project = snapshot.projects[0].id;
    let run = snapshot.commands[0].clone();
    let root = run.session_root();
    let intent = snapshot.tickets[0].id;
    snapshot.tickets[0].status = TicketState::Backlog;
    snapshot.tickets[0].execution_command = None;
    snapshot.tickets[0].prompt = Some("Originaler Testprompt".into());
    snapshot.streams[0].ticket_ids.clear();
    snapshot.questions.clear();
    let revision = snapshot.tickets[0].revision;
    app.view_intent(intent);
    assert!(app.tabs[app.active_tab - 1].awaiting_session);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect = |role| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", role))));
    // Let egui settle the shell panels before using the tab rect for hit testing.
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    assert_eq!(crate::project_agents::log_role(&app, 0), Some("orchestrator"));
    // Missing phases remain visible as disabled placeholders.
    for role in ["Discussion", "Implementer", "Reviewer", "Integrator"] {
        let button = rect(role).expect("Phase placeholder must remain visible");
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(
            egui::Id::new(("test-session-role-enabled", role)))), Some(false), "{role}");
        let before = (app.tabs[0].phase_log, app.tabs[0].selected_execution, app.tabs[0].root);
        let _ = draw(&mut app, click_events(button.center()));
        assert_eq!((app.tabs[0].phase_log, app.tabs[0].selected_execution, app.tabs[0].root), before,
            "Clicking disabled {role} must preserve the current view");
        assert!(app.tabs[0].awaiting_session);
        assert_eq!(app.tabs.len(), 1);
        assert!(app.dialog.is_none());
    }
    assert!(rect("Intent").unwrap().right() <= rect("Orchestrator").unwrap().left());

    app.tabs[0].intent_settings.value = Some(None);
    let _ = draw(&mut app, click_events(rect("Intent").unwrap().center()));
    let mut text = vec![];
    for shape in draw(&mut app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line == "Originaler Testprompt"), "{text:?}");
    assert!(text.iter().any(|line| line.contains("Runner: ")), "{text:?}");
    assert!(text.iter().any(|line| line.contains("Aktualisiere die Factory") || line.contains("Update the Factory")), "{text:?}");
    assert!(!text.iter().any(|line| line.contains("Factory HTTP") || line.starts_with("MCPs:")), "{text:?}");

    app.tabs[0].intent_settings.value = Some(Some(factory_protocol::IntentSettings {
        revision, include_project_knowledge: true, grill_me: false,
        local_mcps: vec!["docs".into()], models: None,
    }));
    text.clear();
    for shape in draw(&mut app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
    assert_eq!(app.tabs[0].phase_log, Some("intent"));
    assert!(text.iter().any(|line| line == "Originaler Testprompt"), "{text:?}");
    assert!(text.iter().any(|line| line == "MCPs: docs"), "{text:?}");

    // The session is opened separately while assignment to the Intent is still pending.
    app.open_session(project, root);
    assert_eq!(app.tabs.len(), 2);
    app.tabs[1].sidebar_visible = true;
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].execution_command = Some(run.id);
    app.poll_tabs();
    assert_eq!(app.active_tab, 2, "Assignment must not take focus from another tab");

    app.active_tab = 1;
    app.dialog = Some(Dialog::ConnectionInfo);
    app.poll_tabs();
    assert_eq!(app.tabs.len(), 1);
    let tab = &app.tabs[app.active_tab - 1];
    assert_eq!(tab.root, root);
    assert_eq!(tab.intent, Some(intent));
    assert!(!tab.awaiting_session);
    assert_eq!(tab.phase_log, Some("intent"), "Assignment must not replace the chosen view");
    assert!(tab.sidebar_visible, "Preserve the existing session tab state");
    assert!(matches!(app.dialog, Some(Dialog::ConnectionInfo)));
    app.dialog = None;
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let _ = draw(&mut app, click_events(rect("Orchestrator").unwrap().center()));
    assert_eq!(crate::project_agents::log_role(&app, 0), Some("orchestrator"));
    let _ = draw(&mut app, click_events(rect("Intent").unwrap().center()));
    assert_eq!(app.tabs[0].phase_log, Some("intent"));
}

#[test]
fn acceptance_checkmark_sits_between_status_and_menu_in_opencode() {
    for width in [820.0, 1440.0] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.server_capabilities.push(INTENT_ACTION_CAPABILITY.into());
        snapshot.questions.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.tickets[0].status = TicketState::WaitingAcceptance;
        let id = snapshot.tickets[0].id;
        let revision = snapshot.tickets[0].revision;
        app.view_intent(id);

        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 600.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(id)).unwrap();
        for _ in 0..3 { let _ = draw(&mut app, vec![]); }
        let pill = rect(egui::Id::new("test-intent-title-pill"));
        let more = rect(egui::Id::new("test-session-more"));
        let accept_id = egui::Id::new(("test-intent-accept", id));
        let accept = rect(accept_id);
        assert!(pill.right() < accept.left() && accept.right() < more.left());
        assert!((more.center().y - accept.center().y).abs() <= 1.0);
        assert_eq!(accept.size(), egui::Vec2::splat(crate::design::ICON_BUTTON_SIZE));

        let _ = draw(&mut app, click_events(more.center()));
        let menu = draw(&mut app, vec![]);
        let mut text = vec![];
        for shape in &menu.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|label| label == crate::tr!("Verlauf")));
        assert!(!text.iter().any(|label| label == crate::tr!("Intent abnehmen")));
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![egui::Event::PointerMoved(accept.center())]);
        for _ in 0..2 { let _ = draw(&mut app, click_events(accept.center())); }
        let [request] = app.settings.pending.as_slice() else { panic!("expected one acceptance") };
        assert_eq!(request.path, format!("/v1/tasks/{id}/action"));
        let body: RunIntentAction = serde_json::from_value(request.body.clone()).unwrap();
        assert_eq!(body.action, IntentAction::Accept);
        assert_eq!(body.expected_revision, revision);

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::Accepted;
        ctx.data_mut(|data| data.remove::<egui::Rect>(accept_id));
        let _ = draw(&mut app, vec![]);
        assert!(ctx.data(|data| data.get_temp::<egui::Rect>(accept_id)).is_none());
    }
}

#[test]
fn chat_statistics_is_immediately_left_of_rightmost_more_and_opens_dialog() {
    use factory_protocol::directs::{Direct, DirectState};
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        for state in [DirectState::Open, DirectState::Archived] {
            let mut app = fixture();
            let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
            snapshot.questions.clear();
            let direct = Direct {
                id: CommandId::new(), project_id: snapshot.projects[0].id,
                state, reference: Some("Ein sehr langer Chat-Titel ".repeat(12)),
                release_agent: false, created_unix_ms: 1, stream_id: None, selection: None,
                root_command_id: None, current_command_id: None, preparation_failed: false,
                queue_wait: None, decision_pending: false,
            };
            snapshot.directs.push(direct.clone());
            app.open_direct(&direct);
            let ctx = app.backend.context().clone();
            let draw = |app: &mut App, events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                app.draw_dialog(ctx);
                crate::statistics::show(ctx, app);
            });
            for _ in 0..3 { let _ = draw(&mut app, vec![]); }
            let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();
            let statistics = rect("test-statistics-button");
            let more = rect("test-session-more");
            let trash = rect("test-direct-trash");
            assert!(trash.right() < statistics.left());
            if state == DirectState::Open {
                let archive = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-direct-archive"))).unwrap().0;
                assert!(trash.right() < archive.left() && archive.right() < statistics.left());
            }
            assert!(statistics.right() <= more.left());
            assert!((statistics.center().y - more.center().y).abs() < 1.0);
            assert!(more.left() - statistics.right() <= crate::design::ICON_BUTTON_SIZE);
            assert!(more.right() <= size.x && more.right() > size.x - 64.0);
            let _ = draw(&mut app, click_events(more.center()));
            let output = draw(&mut app, vec![]);
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|text| text == crate::tr!("Modell ändern")));
            let _ = draw(&mut app, click_events(more.center()));
            let _ = draw(&mut app, click_events(statistics.center()));
            let output = draw(&mut app, vec![]);
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(text.iter().any(|text| text == crate::tr!("Statistik")));
        }
    }
}

#[test]
fn intent_statistics_is_immediately_left_of_more_and_opens_dialog() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.tickets[0].title = "Ein sehr langer Intent-Titel ".repeat(12);
        let id = snapshot.tickets[0].id;
        app.view_intent(id);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            crate::statistics::show(ctx, app);
        });
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, vec![]);
        let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name)))
            .unwrap_or_else(|| panic!("missing {name}, size={size:?}"));
        let statistics = rect("test-statistics-button");
        let more = rect("test-session-more");
        let pill = rect("test-intent-title-pill");
        assert!(pill.right() < statistics.left());
        assert!(statistics.right() <= more.left());
        assert!((statistics.center().y - more.center().y).abs() < 1.0);
        assert!(more.left() - statistics.right() <= crate::design::ICON_BUTTON_SIZE);
        let _ = draw(&mut app, click_events(statistics.center()));
        let output = draw(&mut app, vec![]);
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|text| text == crate::tr!("Statistik")),
            "The statistics click opens the dialog at {size:?}");
    }
}

#[test]
fn intent_tab_has_a_separate_history_dialog_and_is_reused() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        snapshot.manual_sessions.push(root);
        snapshot.commands[0].state = CommandState::Succeeded;
        let id = snapshot.tickets[0].id;
        snapshot.tickets[0].routing_note = DISCUSSION_OPEN_NOTE.into();
        snapshot.tickets[0].title = "Ein sehr langer Intent-Titel ".repeat(12);
        let mut related = snapshot.tickets[0].clone();
        related.id = TicketId::new();
        related.title = "Zweiter Intent".into();
        snapshot.tickets.push(related);
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(id))).unwrap();
        let texts = |output: &egui::FullOutput| {
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };

        app.view_intent(id);
        let _ = draw(&mut app, vec![]);
        assert!(app.dialog.is_none());
        let outer_gap = crate::design::DIALOG_OUTER_GAP;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size).shrink(outer_gap - 1.0);
        let output = draw(&mut app, vec![]);
        assert!(!texts(&output).iter().any(|text| text == "Zweiter Intent"));
        assert!(texts(&output).iter().any(|text| text == Page::Tasks.title()));
        let title = rect("test-intent-title");
        let pill = rect("test-intent-title-pill");
        assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.pos == title.min
                && text.galley.job.sections[0].format.font_id == egui::FontId::proportional(crate::design::PAGE_TITLE_FONT_SIZE)
                && text.galley.rows.len() == 1
                && text.galley.elided
        )), "The OpenCode tab uses a compact title at {size:?}");
        assert!(title.right() < pill.left() && pill.right() < rect("test-session-more").left());
        assert!(title.y_range().intersects(pill.y_range()));
        let more = rect("test-session-more");
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-intent-history-button"))).is_none());
        let submit = ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        let (_, transcript) = ctx.data(|data| data.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let surface = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0
                && rect.rect.expand(1.0).contains_rect(transcript) && rect.rect.expand(1.0).contains_rect(submit)
                && (rect.rect.left() - transcript.left()).abs() <= 1.0 => Some(rect.rect),
            _ => None,
        }).unwrap_or_else(|| panic!("The transcript {transcript:?} and composer {submit:?} should share one black surface; found {:?}",
            output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0 => Some(rect.rect),
                _ => None,
            }).collect::<Vec<_>>()));
        let editor_surface = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Vec(shapes) => match shapes.as_slice() {
                [egui::Shape::Rect(surface), egui::Shape::Rect(accent)]
                    if accent.rect.width() == 6.0 && surface.rect.top() >= transcript.bottom() - 1.0
                    && accent.rect.left_top() == surface.rect.left_top()
                    && accent.rect.bottom() == surface.rect.bottom() => Some(surface.rect),
                _ => None,
            },
            _ => None,
        }).expect("Prompt editor should be below the transcript");
        assert!(surface.contains_rect(editor_surface));
        let (dots, _) = opencode_indicator(&ctx);
        assert!(editor_surface.bottom() <= submit.top() && editor_surface.bottom() <= dots.top());
        assert!((editor_surface.right() - submit.right()).abs() <= 1.0, "{size:?}: {editor_surface:?} vs {submit:?}");
        assert!((editor_surface.left() - dots.left()).abs() <= 1.0);
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let history = rect("test-intent-history-button");
        assert!(history.top() < screen.center().y);
        let _ = draw(&mut app, click_events(history.center()));
        let Some(Dialog::IntentHistory { task }) = &app.dialog else {
            panic!("Expected a separate history dialog");
        };
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        let event = crate::backend::Event::TaskHistory(task.id, None, Ok(TaskHistoryPage {
            next_before: None,
            entries: vec![TaskHistoryEntry {
                sequence: 1, created_unix_ms: 0, message: "Intent wurde eingeplant".into(),
                level: TaskHistoryLevel::Info, command_id: None,
                factory_order: None, log: None,
            }],
        }));
        app.backend.emit_for_test(event);
        app.receive();
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let text = texts(&output);
        let history_bounds = rect("test-intent-history-bounds");
        assert!(screen.contains_rect(history_bounds), "{size:?}: {history_bounds:?}");
        assert!(text.iter().any(|text| text == &task_intent_text(&app.snapshot.as_ref().unwrap().tickets[0])));
        assert!(text.iter().any(|text| text == "Intent wurde eingeplant"));
        assert!(!text.iter().any(|text| text.contains("Vollständiger Prompt") || text == "Prompten"));
        let _ = draw(&mut app, click_events(rect("test-dialog-close-rect").center()));
        assert!(app.dialog.is_none());
        assert_eq!(app.active_tab, 1);
        app.active_tab = 0;
        app.view_intent(id);
        assert!(app.dialog.is_none());
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs.len(), 1);
    }
}

#[test]
fn opencode_tab_fills_main_pane_without_an_extra_intent_sidebar() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    let ticket = &mut snapshot.tickets[0];
    ticket.execution_command = Some(root);
    ticket.key = "TEST-42".into();
    let ticket = ticket.id;
    app.view_intent(ticket);
    let ctx = app.backend.context().clone();
    let transcript = || ctx.data(|data| data.get_temp::<(egui::Id, egui::Rect)>(
        egui::Id::new("test-opencode-scroll"),
    )).unwrap();
    let sidebar_is_drawn = |output: &egui::FullOutput| {
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        text.iter().any(|text| text == "TEST-42")
    };
    let session_surface = |output: &egui::FullOutput, transcript: egui::Rect| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0
                && rect.rect.expand(1.0).contains_rect(transcript)
                && (rect.rect.left() - transcript.left()).abs() <= 1.0 =>
                    Some(rect.rect.intersect(shape.clip_rect)),
            _ => None,
        }).expect("OpenCode should paint a black session surface")
    };

    for size in [egui::vec2(820.0, 560.0), egui::vec2(1920.0, 1080.0), egui::vec2(820.0, 560.0)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(screen), events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        assert!(!sidebar_is_drawn(&output));
        let (_, expanded) = transcript();
        assert!(ctx.data(|data|data.get_temp::<egui::Rect>(egui::Id::new("test-intent-sidebar-toggle"))).is_none());
        let expanded_surface = session_surface(&output, expanded);
        let menu = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-sidebar-panel"))).unwrap();
        assert!(menu.width() >= 300.0);
        assert!((expanded_surface.left() - menu.right()).abs() <= 1.0);

        assert!((expanded_surface.right() - screen.right()).abs() <= 1.0);
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        assert_eq!(app.tabs[0].intent, Some(ticket));
    }
}

#[test]
fn discussion_is_selectable_and_implementation_is_unnumbered() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let intent = snapshot.tickets[0].id;
    let mut run = snapshot.commands[0].clone();
    let first = run.id;
    run.created_unix_ms = 2;
    snapshot.commands[0] = run.clone();

    let mut discussion = run.clone();
    discussion.id = CommandId::new();
    discussion.created_unix_ms = 0;
    discussion.agent_spec.as_mut().unwrap().discussion = true;
    discussion.agent_spec.as_mut().unwrap().read_only = true;
    let mut reply = discussion.clone();
    reply.id = CommandId::new();
    reply.created_unix_ms = 1;
    reply.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: discussion.id, previous_command_id: discussion.id,
    });
    let reply_id = reply.id;
    snapshot.commands.extend([discussion, reply]);

    let mut continued = run.clone();
    continued.id = CommandId::new();
    continued.created_unix_ms = 3;
    continued.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: first, previous_command_id: first,
    });
    snapshot.tickets[0].execution_command = Some(continued.id);
    let continued_id = continued.id;
    snapshot.commands.push(continued);
    assert!(!crate::overview::intent_status_label(snapshot, &snapshot.tickets[0]).contains("Versuch 2"));

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let texts = |output: egui::FullOutput| {
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(id)).unwrap();
    let discussion = egui::Id::new(("test-session-role", "Discussion"));
    let implementation = egui::Id::new(("test-session-role", "Implementer"));
    app.view_intent(intent);
    let _ = draw(&mut app, vec![]);
    let text = texts(draw(&mut app, vec![]));
    assert!(text.iter().any(|text| text == "Diskussion"));
    assert!(text.iter().any(|text| text == "Implementierung"));
    let (discussion_rect, implementation_rect) = (rect(discussion), rect(implementation));
    assert!(discussion_rect.bottom() <= implementation_rect.top()
        || (discussion_rect.y_range().intersects(implementation_rect.y_range())
            && discussion_rect.right() <= implementation_rect.left()),
        "Discussion must precede Implementation without overlap, even when the row wraps: {discussion_rect:?}, {implementation_rect:?}");
    assert!(!text.iter().any(|text| text.starts_with("Implementierung –")));

    let _ = draw(&mut app, click_events(rect(discussion).center()));
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(reply_id));
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, click_events(rect(implementation).center()));
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(continued_id));

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    run.id = CommandId::new();
    run.created_unix_ms = 4;
    snapshot.tickets[0].execution_command = Some(run.id);
    snapshot.commands.push(run);
    assert_eq!(crate::overview::intent_status_label(snapshot, &snapshot.tickets[0]),
        task_display_status(snapshot, &snapshot.tickets[0]));
    app.view_intent(intent);
    let _ = draw(&mut app, vec![]);
    let text = texts(draw(&mut app, vec![]));
    assert!(text.iter().any(|text| text == "Implementierung"));
    let menu = rect(egui::Id::new("test-session-attempt-menu"));
    let _ = draw(&mut app, click_events(menu.center()));
    let _ = draw(&mut app, vec![]);
    let first_choice = rect(egui::Id::new(("test-session-attempt", continued_id)));
    let _ = draw(&mut app, click_events(first_choice.center()));
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(continued_id));
}

#[test]
fn intent_phase_tabs_show_live_work_and_actual_outcomes() {
    for size in [egui::vec2(620.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let intent = snapshot.tickets[0].id;
        let implementation = snapshot.commands[0].id;
        let mut question = snapshot.questions.remove(0);
        snapshot.questions.clear();
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;

        let mut orchestrator = snapshot.commands[0].clone();
        orchestrator.id = CommandId::new();
        orchestrator.created_unix_ms = 0;
        orchestrator.state = CommandState::Succeeded;
        orchestrator.agent_progress = None;
        orchestrator.agent_spec.as_mut().unwrap().role = "orchestrator".into();
        orchestrator.agent_spec.as_mut().unwrap().read_only = true;
        // The Intent owns the routing attempt as well as its implementation.
        snapshot.intent_routing_commands.insert(intent, orchestrator.id);

        let mut discussion = snapshot.commands[0].clone();
        discussion.id = CommandId::new();
        discussion.created_unix_ms = 1;
        discussion.state = CommandState::Succeeded;
        discussion.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let spec = discussion.agent_spec.as_mut().unwrap();
        spec.discussion = true;
        spec.read_only = true;
        let discussion_id = discussion.id;
        snapshot.manual_sessions.push(discussion_id);
        question.command_id = discussion_id;
        question.session_id = agent_session_id(discussion_id);

        let mut review = snapshot.commands[0].clone();
        review.id = CommandId::new();
        review.created_unix_ms = 2;
        review.state = CommandState::Succeeded;
        review.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let spec = review.agent_spec.as_mut().unwrap();
        spec.role = "reviewer".into();
        spec.read_only = true;
        spec.review_of = Some(intent);
        let review_id = review.id;

        let mut git = snapshot.commands[0].clone();
        git.id = CommandId::new();
        git.created_unix_ms = 3;
        git.agent_progress = None;
        let spec = git.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{implementation}");
        snapshot.commands.extend([orchestrator, discussion, review, git]);
        use factory_protocol::desktop_reads::ReviewOutcome;
        app.intent_review_outcomes.entry(intent).or_default().insert(review_id, ReviewOutcome::Approved);

        app.view_intent_run(intent, Some(review_id));
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, time, events| ctx.run(egui::RawInput {
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let rect = |role| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", role)))).unwrap();
        let gear = |output: &egui::FullOutput, bounds: egui::Rect| output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::GEAR_SIX
                && bounds.contains(t.pos) => Some((t.angle, t.galley.job.sections[0].format.color)),
            _ => None,
        });
        let moon = |output: &egui::FullOutput, role| output.shapes.iter().any(|s| matches!(&s.shape,
             egui::Shape::Text(t) if t.galley.job.text == egui_phosphor::regular::MOON_STARS && rect(role).contains(t.pos)));
        let icon = |output: &egui::FullOutput, role, glyph, color| output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == glyph && rect(role).contains(t.pos)
                && t.galley.job.sections[0].format.color == color));
        use egui_phosphor::regular::{CHECK, CLOCK, LIGHTBULB, QUESTION, X};
        let logo = |output: &egui::FullOutput, role| output.shapes.iter().filter(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.fill == egui::Color32::from_gray(238) && rect(role).contains_rect(r.rect))).count() == 4;
        let selected = |output: &egui::FullOutput, role| output.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Rect(r) if r.fill == crate::app::BLUE && r.rect.height() == 3.0 && rect(role).contains_rect(r.rect)));

        let _ = draw(&mut app, 0.0, vec![]);
        let first = draw(&mut app, 0.1, vec![]);
        let second = draw(&mut app, 0.3, vec![]);
        assert!(icon(&second, "Intent", LIGHTBULB, crate::app::MUTED));
        assert!(second.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == "Intent" && rect("Intent").contains(t.pos))));
        assert!(selected(&second, "Reviewer"));
        assert!(icon(&second, "Reviewer", CHECK, crate::app::GREEN));
        assert!(icon(&second, "Orchestrator", CHECK, crate::app::GREEN));
        assert!(logo(&second, "Discussion"));
        for role in ["Implementer", "Integrator"] {
            assert!(gear(&second, rect(role)).unwrap().0 > gear(&first, rect(role)).unwrap().0);
            assert!(!selected(&second, role));
        }
        let roles = ["Intent", "Orchestrator", "Discussion", "Implementer", "Reviewer", "Integrator"];
        for (i, role) in roles.iter().enumerate() {
            assert_eq!(rect(*role).height(), crate::design::SECTION_TAB_HEIGHT);
            assert!(rect(*role).right() < size.x);
            for other in &roles[..i] { assert!(!rect(*role).intersects(rect(*other))); }
        }

        let _ = draw(&mut app, 0.35, click_events(rect("Implementer").center()));
        let running = draw(&mut app, 0.4, vec![]);
        let (header, _) = ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new(("test-header-tab", app.active_tab)))).unwrap();
        let (header_angle, header_color) = gear(&running, header).expect("running session gear");
        assert_eq!(header_color, crate::app::BLUE);
        assert_eq!(gear(&running, rect("Implementer")).unwrap(), (header_angle, header_color));
        let later = draw(&mut app, 0.42, vec![]);
        assert_ne!(gear(&later, header).unwrap().0, header_angle);
        app.factory_flow.motion = false;
        let still = draw(&mut app, 0.425, vec![]);
        assert_eq!(gear(&still, header).unwrap().0, 0.0);
        assert_eq!(gear(&still, rect("Implementer")).unwrap().0, 0.0);
        app.factory_flow.motion = true;

        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Unreachable;
        let waiting = draw(&mut app, 0.43, vec![]);
        assert!(gear(&waiting, header).is_none());
        assert!(icon(&waiting, "Implementer", CLOCK, crate::app::AMBER));
        let status = app.top_tab_status(app.active_tab - 1);
        assert_eq!((status.glyph, status.color, status.working), (CLOCK, crate::app::AMBER, false));
        Arc::make_mut(app.snapshot.as_mut().unwrap()).runners[0].connection = ConnectionState::Online;

        let _ = draw(&mut app, 0.45, click_events(rect("Discussion").center()));
        assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(discussion_id));
        let _ = draw(&mut app, 0.5, vec![]);
        let output = draw(&mut app, 0.6, vec![]);
        assert!(selected(&output, "Discussion"));
        assert!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", discussion_id)))).unwrap());

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        question.command_id = implementation;
        question.session_id = agent_session_id(implementation);
        snapshot.commands.last_mut().unwrap().state = CommandState::Pending;
        snapshot.questions.push(question);
        app.intent_review_outcomes.get_mut(&intent).unwrap().insert(review_id, ReviewOutcome::NotApproved);
        let blocked = draw(&mut app, 0.8, vec![]);
        assert!(moon(&blocked, "Integrator"));
        assert!(icon(&blocked, "Implementer", QUESTION, crate::app::PURPLE));
        assert!(icon(&blocked, "Reviewer", X, crate::app::RED));
        assert!(gear(&blocked, rect("Implementer")).is_none());

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.commands.last_mut().unwrap().state = CommandState::Succeeded;
        app.intent_review_outcomes.clear();
        let finished = draw(&mut app, 1.0, vec![]);
        for role in ["Implementer", "Integrator"] {
            assert!(icon(&finished, role, CHECK, crate::app::GREEN));
        }
        assert!(icon(&finished, "Reviewer", CLOCK, crate::app::AMBER));

        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::IntegrationQueued;
        let integration = serde_json::from_value(json!({
            "progress":{"integration":1,"status":"queued","target_confirmed":false,"working":false},
            "steps":[]
        })).unwrap();
        app.intent_integrations.insert(intent, Arc::new(integration));
        let _ = draw(&mut app, 1.1, click_events(rect("Integrator").center()));
        let queued = draw(&mut app, 1.2, vec![]);
        assert!(selected(&queued, "Integrator"));
        assert!(icon(&queued, "Integrator", CLOCK, crate::app::AMBER));
        assert!(queued.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.job.text == CLOCK && header.contains(t.pos)
                && t.galley.job.sections[0].format.color == crate::app::AMBER)));

        // A delayed progress poll must not leave the Integrator blue while
        // Overview and the Intent header already await acceptance.
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::TargetMainConfirmed;
        let progress = &mut Arc::make_mut(app.intent_integrations.get_mut(&intent).unwrap()).progress;
        progress.status = factory_protocol::project_sync::IntegrationStatus::Proposed;
        progress.working = true;
        let acceptance = draw(&mut app, 1.3, vec![]);
        assert!(icon(&acceptance, "Integrator", crate::design::ACCEPTANCE_ICON, crate::app::PURPLE));
        assert!(gear(&acceptance, rect("Integrator")).is_none());
        let status = app.top_tab_status(app.active_tab - 1);
        assert_eq!((status.glyph, status.color, status.working),
            (crate::design::ACCEPTANCE_ICON, crate::app::PURPLE, false));
    }
}

#[test]
fn reviewed_git_submission_does_not_render_its_waiting_receipt_as_an_agent_answer() {
    let app = fixture();
    let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
    let source = command.id;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
    command.state = CommandState::Succeeded;
    command.result = Some(CommandOutput::Agent { agent: AgentProgress {
        session_id: command.session_id(), message_id: agent_message_id(command.id),
        phase: AgentPhase::Succeeded, summary: INTEGRATION_WAITING_NOTE.into(),
    }});
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_none());
    command.agent_spec.as_mut().unwrap().role = APPROVED_PUBLICATION_ROLE.into();
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_none());
    command.agent_spec.as_mut().unwrap().role = "implementer".into();
    assert!(crate::conversation::execution_outcome(&command, &[], false).is_some());
}

#[test]
fn intent_integrator_uses_one_project_task_with_its_owned_native_history() {
    // Cover a short virtualized viewport and full timelines at both widths.
    for size in [egui::vec2(820.0, 560.0), egui::vec2(820.0, 900.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let ticket = snapshot.tickets[0].id;
        let mut git = snapshot.commands[0].clone();
        let source = git.id;
        git.id = CommandId::new();
        git.created_unix_ms += 1;
        git.state = CommandState::Failed;
        let spec = git.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
        let git_id = git.id;
        let mut agent = git.clone();
        agent.id = CommandId::new();
        agent.created_unix_ms += 1;
        agent.state = CommandState::Accepted;
        agent.agent_spec.as_mut().unwrap().prompt = format!("{MERGE_PARENT_PREFIX}{git_id}");
        let agent_id = agent.id;
        snapshot.tickets[0].execution_command = Some(agent_id);
        snapshot.commands.extend([git, agent.clone()]);
        assert_eq!(intent_stage_attempt(snapshot, &snapshot.tickets[0], &agent, "Integrator"), Some(1));
        assert!(!crate::overview::intent_status_label(snapshot, &snapshot.tickets[0]).contains("Versuch 2"));

        app.view_intent_run(ticket, Some(agent_id));
        // Inspect the complete timeline from the beginning, not the live tail.
        app.tabs[app.active_tab - 1].follow = false;
        app.tabs[app.active_tab - 1].scroll_to_end = false;
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = draw(&mut app, vec![]);
        let mut text = Vec::new();
        for shape in draw(&mut app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
        assert!(!text.iter().any(|text| text == "Git Merge"));
        assert!(text.iter().any(|text| text == "Integrator"));
        assert!(!text.iter().any(|text| text.contains("Versuch 2")));
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-role", "Git Merge")))).is_none());
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-attempt-menu"))).is_none());
        let tab = &mut app.tabs[app.active_tab - 1];
        for (sequence, command, time, text) in [(1, git_id, 2, "Submission archive"), (2, agent_id, 4, "OpenCode repair")] {
            tab.archives.insert(command, vec![Arc::new(ArchivedMessage { sequence, sample_revision: 1,
                captured_unix_ms: time, message: json!({"type":"assistant","id":command.to_string(),"text":text}) })]);
        }
        tab.follow = false;
        tab.scroll_to_end = false;

        let integration = serde_json::from_value(serde_json::json!({
            "progress":{"integration":1,"status":"integrated","target_confirmed":false,"working":false},
            "steps":[],
            "timeline":{
                "root":agent_id,"preparing":false,"blocker":null,
                "tasks":[{"integration":1,"source":"intent/source","title":"Test integration","intent_key":"TEST-625",
                    "commands":[agent_id],"progress":{"integration":1,"status":"integrated",
                        "commit":"candidate","branch":"main","target_confirmed":false,"working":false,"blocker":null}}],
                "git_operations":[],
                "integration_events":[{"sequence":1,"integration":1,"at_ms":3,"step":"conflict",
                    "commit":"candidate","branch":null,"directory":null,"blocker":null}]
            }
        })).unwrap();
        assert_eq!(crate::project_merger_view::intent_result(Some(TicketState::IntegrationQueued), Some(&integration)),
            Some((crate::tr!("Integration abgeschlossen: im Factory-Stand übernommen."), crate::app::GREEN)));
        assert_eq!(crate::project_merger_view::intent_result(Some(TicketState::WaitingAcceptance), None),
            Some((crate::tr!("Ergebnis an die Abnahme übergeben."), crate::app::GREEN)));
        app.intent_integrations.insert(ticket,Arc::new(integration));
        // A newly received timeline replaces stale preparation/blocker flags
        // left by the previously loaded view.
        app.tabs[app.active_tab-1].merger_preparing=true;
        app.tabs[app.active_tab-1].merger_blocker=Some("target_checkout".into());
        Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::TargetMainConfirmed;
        let visible_text = |output: egui::FullOutput| {
            let mut text = Vec::new();
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let _ = draw(&mut app, vec![]);
        let text=visible_text(draw(&mut app,vec![]));
        assert_eq!(text.iter().filter(|line|line.contains("OpenCode repair")).count(),1,
            "owned native history is visible without expanding a parent: {text:?}");
        assert!(!text.iter().any(|line|line.contains("Submission archive")),
            "the submission's historical source is not owned by this integration");
        let conflict=text.iter().position(|line|line.contains("Git-Konflikt auflösen"))
            .expect("the Factory event is visible in the flat timeline");
        let repair=text.iter().position(|line|line.contains("OpenCode repair")).unwrap();
        assert!(conflict<repair,"the native answer follows the conflict event: {text:?}");
        assert!(!text.iter().any(|line|line.contains("Integrator wird vorbereitet.")));
        let project=app.tabs[app.active_tab-1].project;
        assert!(ctx.data(|d|d.get_temp::<egui::Rect>(
            egui::Id::new(("test-integrator-task",project,"integration/1")))).is_none(),
            "Intent history must not be hidden behind an integration parent");
        assert!(!app.tabs[app.active_tab-1].merger_preparing);
        assert!(app.tabs[app.active_tab-1].merger_blocker.is_none());
        assert_eq!(app.tabs[app.active_tab-1].merger_tasks.len(),1);
        assert!(crate::project_agents::integrator_log(&app,ticket).is_none(),"no parallel Factory event-log request");

        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        agent.id = CommandId::new();
        agent.created_unix_ms += 1;
        agent.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: agent_id, previous_command_id: agent_id,
        });
        snapshot.commands.push(agent.clone());
        assert_eq!(intent_stage_attempt(snapshot, &snapshot.tickets[0], &agent, "Integrator"), Some(2));
        assert!(!app.tabs[app.active_tab - 1].archive_in_phase(Some(snapshot), agent.id),
            "a shared-session continuation is not owned until assigned to this integration");
        let mut unrelated = agent;
        unrelated.id = CommandId::new();
        unrelated.stream_id = StreamId::new();
        snapshot.commands.push(unrelated.clone());
        assert!(!app.tabs[app.active_tab - 1].archive_in_phase(Some(snapshot), unrelated.id));
    }
}

#[test]
fn opencode_tab_switches_runs_without_opening_another_tab() {
    for (size, wraps) in [(egui::vec2(820.0, 560.0), true), (egui::vec2(1440.0, 1000.0), false)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        let intent = snapshot.tickets[0].id;
        snapshot.tickets[0].key = "PARITY-42".into();
        snapshot.tickets[0].intent_title = Some("Vorschau verbessern".into());
        let mut discussion = snapshot.commands[0].clone();
        discussion.id = CommandId::new();
        let discussion_id = discussion.id;
        let spec = discussion.agent_spec.as_mut().unwrap();
        spec.discussion = true;
        spec.read_only = true;
        let mut git = snapshot.commands[0].clone();
        git.id = CommandId::new();
        let spec = git.agent_spec.as_mut().unwrap();
        spec.role = MERGER_ROLE.into();
        spec.prompt = format!("{DIRECT_MERGE_PREFIX}{root}");
        let mut merger = git.clone();
        merger.id = CommandId::new();
        merger.created_unix_ms += 1;
        let merger_id = merger.id;
        merger.agent_spec.as_mut().unwrap().prompt = format!("{MERGE_PARENT_PREFIX}{}", git.id);
        snapshot.commands.extend([discussion, git, merger]);
        let mut review = snapshot.commands[0].clone();
        review.id = CommandId::new();
        review.created_unix_ms = 1;
        let spec = review.agent_spec.as_mut().unwrap();
        spec.role = "reviewer".into();
        spec.read_only = true;
        spec.review_of = Some(intent);
        let first_review = review.id;
        snapshot.commands.push(review.clone());
        review.id = CommandId::new();
        review.created_unix_ms = 2;
        let latest_review = review.id;
        snapshot.commands.push(review.clone());
        review.id = CommandId::new();
        review.created_unix_ms = 3;
        let latest_turn = review.id;
        let spec = review.agent_spec.as_mut().unwrap();
        spec.review_source = Some(CommandId::new());
        spec.continuation = Some(SessionContinuation {
            root_command_id: latest_review, previous_command_id: latest_review,
        });
        snapshot.commands.push(review);

        let ctx = app.backend.context().clone();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| {
            if app.active_tab > 0 { app.draw_shell(ctx); }
            app.draw_dialog(ctx);
        });
        let rect = |id| ctx.data(|data| data.get_temp::<egui::Rect>(id)).unwrap();
        let toggle = egui::Id::new("test-intent-sidebar-toggle");
        let close = egui::Id::new("test-dialog-close-rect");
        let more = egui::Id::new("test-session-more");
        let roles = ["Discussion", "Implementer", "Reviewer", "Integrator"]
            .map(|role| egui::Id::new(("test-session-role", role)));
        let reviewer = roles[2];
        let transcript = || ctx.data(|data| data.get_temp::<(egui::Id, egui::Rect)>(
            egui::Id::new("test-opencode-scroll"),
        )).unwrap().1;
        let assert_header_fill = |output: &egui::FullOutput, action| {
            let bounds = rect(egui::Id::new("test-page-header"));
            let header = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == ctx.style().visuals.panel_fill && rect.rect == bounds =>
                    Some(rect.rect.intersect(shape.clip_rect)),
                _ => None,
            }).expect("OpenCode should paint a separate header background");
            assert!((header.left() - rect(egui::Id::new("test-sidebar-panel")).right()).abs() <= 1.0, "{header:?}");
            assert!(header.contains_rect(rect(action)));
            assert!(roles.iter().all(|&id| header.contains_rect(rect(id))));
            assert_eq!(rect(roles[0]).top() < rect(roles[3]).top(), wraps);
            let last_row_bottom = roles.iter().map(|&id| rect(id).bottom()).fold(f32::NEG_INFINITY, f32::max);
            assert!((last_row_bottom - header.bottom()).abs() <= 1.0,
                "Phase tabs end at {last_row_bottom}, but the header ends at {}", header.bottom());
            let transcript = transcript();
            let body = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == egui::Color32::BLACK && rect.rect.contains_rect(transcript) =>
                    Some(rect.rect.intersect(shape.clip_rect)),
                _ => None,
            }).expect("OpenCode should paint a separate transcript background");
            assert!((body.top() - header.bottom()).abs() <= 1.0, "{header:?} / {body:?}");
        };
        let sidebar_drawn = |output: &egui::FullOutput| {
            let mut text = Vec::new();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            text.iter().any(|text| text == "PARITY-42")
        };

        app.view_intent(intent);
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|text| text.contains("PARITY-42") && text.contains("Vorschau verbessern")));
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        assert_header_fill(&output, more);
        assert!(!sidebar_drawn(&output), "The tab has no separate intent sidebar");
        assert!(ctx.data(|data| data.get_temp::<egui::Rect>(close)).is_none());
        let pill = rect(egui::Id::new("test-intent-title-pill"));
        let title = rect(egui::Id::new("test-intent-title"));
        assert!(title.right() < pill.left() && pill.right() < rect(more).left());
        assert!(ctx.data(|data| data.get_temp::<egui::Rect>(toggle)).is_none());
        for id in roles {
            let bounds = rect(id);
            assert!(bounds.top() >= rect(more).bottom());
            assert!(bounds.bottom() <= transcript().top() + 1.0);
            assert!(bounds.right() < size.x);
        }
        let _ = draw(&mut app, vec![]);
        let more = rect(egui::Id::new("test-session-more"));
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        assert!(rect(egui::Id::new("test-intent-history-button")).is_positive());
        for run in [first_review, latest_review, latest_turn] {
            assert!(ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(("test-session-attempt", run)))).is_none());
        }
        let _ = draw(&mut app, click_events(more.center()));
        let _ = draw(&mut app, vec![]);
        let _ = draw(&mut app, click_events(rect(reviewer).center()));
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs[0].root, latest_review);
        assert_eq!(app.tabs[0].selected_execution, None);
        let _ = draw(&mut app, vec![]);
        let attempts = rect(egui::Id::new("test-session-attempt-menu"));
        let _ = draw(&mut app, click_events(attempts.center()));
        let _ = draw(&mut app, vec![]);
        assert!(rect(egui::Id::new(("test-session-attempt", latest_turn))).is_positive());
        assert!(ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(("test-session-attempt", latest_review)))).is_none());
        let first = rect(egui::Id::new(("test-session-attempt", first_review)));
        let _ = draw(&mut app, click_events(first.center()));
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.active_tab, 1);
        assert_eq!(app.tabs[0].root, first_review);
        assert_eq!(app.tabs[0].selected_execution, None);

        for (role, run) in [(0, discussion_id), (3, merger_id), (1, root)] {
            let _ = draw(&mut app, vec![]);
            let _ = draw(&mut app, click_events(rect(roles[role]).center()));
            assert_eq!(app.tabs.len(), 1);
            assert_eq!(app.active_tab, 1);
            assert_eq!(app.tabs[0].root, run);
            assert_eq!(app.tabs[0].selected_execution, Some(run));
        }
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn intent_tab_title_does_not_expose_other_legacy_intents() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 1000.0)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        let root = snapshot.commands[0].id;
        snapshot.commands[0].state = CommandState::Succeeded;
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
        let first = &mut snapshot.tickets[0];
        first.key = "YOLO-25".into();
        first.status = TicketState::Done;
        let first_id = first.id;
        let mut next = first.clone();
        next.id = TicketId::new();
        next.key = "YOLO-26".into();
        next.title = "Ein sehr langer Intent-Titel für die linke Liste ".repeat(8);
        next.status = TicketState::Ready;
        next.created_unix_ms = first.created_unix_ms + 1;
        next.execution_command = None;
        next.requested_session = Some(root);
        snapshot.tickets.push(next);

        let ctx = app.backend.context().clone();
        ctx.style_mut(|style| style.animation_time = 0.0);
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        app.view_intent(first_id);
        let _ = draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|entry| entry.contains("YOLO-25")), "{text:?}");
        assert!(!text.iter().any(|entry| entry.contains("YOLO-26")));
        assert_eq!(app.tabs[app.active_tab - 1].root, root);
        assert_eq!(app.tabs[0].intent, Some(first_id));
    }
}

#[test]
fn read_only_task_dialog_preserves_private_drafts_and_journal_and_rejects_drops() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let ticket = &mut s.tickets[0];
    ticket.prompt = Some("Gespeicherter Auftrag\nGrüße 界".into());
    ticket.intent_title = Some("Gespeicherter Auftrag".into());
    ticket
        .files
        .push(PromptFile::from_bytes("original.txt".into(), "Dateiinhalt".as_bytes()).unwrap());
    let ticket = ticket.clone();
    let mut local = Dialog::task(app.server.clone(), ticket.project_id, Some(&ticket));
    if let Dialog::Task(task) = &mut local {
        task.draft.prompt = "Mein ungespeicherter Entwurf".into();
        task.draft.edit_token = Some(RequestId::new());
    }
    local.persist_drafts(&mut app);
    app.settings.pending.push(crate::persistence::PendingWrite {
        import_existing: false,
        local_copy_path: None,
        id: 77,
        server: app.server.clone(),
        method: "POST".into(),
        path: "/v1/tasks/submit".into(),
        body: json!({"task":{"id":ticket.id,"project_id":ticket.project_id}}),
        label: "Vorhandene Zustellung".into(),
    });
    app.responses.insert(77, Ok(json!(ticket)));
    app.settings_dirty = false;
    let before = serde_json::to_value(&app.settings).unwrap();
    let ctx = app.backend.context().clone();
    app.view_task(ticket.id);
    let _ = ctx.run(
        egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some("/tmp/opencode/not-imported.txt".into()),
                ..Default::default()
            }],
            ..Default::default()
        },
        |ctx| app.handle_file_drop(ctx),
    );
    let mut dialog = app.dialog.take().unwrap();
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        ));
    }
    let mut text = vec![];
    for shape in &output.unwrap().shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(text
        .iter()
        .any(|t| t == "Gespeicherter Auftrag"));
    assert!(text.iter().any(|t| t == "Gespeicherter Auftrag\nGrüße 界"));
    for forbidden in [
        "Einreihen",
        "Entwurf speichern",
        "Entwurf korrigieren",
        "Anhang original.txt entfernen",
    ] {
        assert!(!text.iter().any(|t| t == forbidden), "{forbidden}");
    }
    assert!(ctx
        .data_mut(
            |d| d.get_temp::<egui::Rect>(egui::Id::new(("test-attachment-remove", "original.txt")))
        )
        .is_none());
    if let Dialog::Task(task) = &dialog {
        assert!(task.read_only && task.payloads_complete);
        assert_eq!(task.draft.prompt, ticket.prompt.clone().unwrap());
        assert_eq!(task.draft.files, ticket.files);
        assert!(task.request.is_none() && task.draft.edit_token.is_none());
    } else {
        panic!("Expected read-only task dialog");
    }
    dialog.persist_drafts(&mut app);
    assert_eq!(serde_json::to_value(&app.settings).unwrap(), before);
    assert!(!app.settings_dirty);
}

#[test]
fn read_only_task_shows_prompt_offline_and_loads_deferred_attachments_without_writes() {
    let mut app = fixture();
    app.online = false;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.payloads_deferred = true;
    let ticket = &mut s.tickets[0];
    ticket.files.push(PromptFile {
        name: "vollständig.txt".into(),
        mime: "text/plain".into(),
        data: String::new(),
    });
    let mut full = ticket.clone();
    full.files[0] =
        PromptFile::from_bytes("vollständig.txt".into(), "Grüße vollständig".as_bytes()).unwrap();
    let id = full.id;
    let before = serde_json::to_value(&app.settings).unwrap();
    app.view_task(id);
    let mut dialog = app.dialog.take().unwrap();
    let ctx = app.backend.context().clone();
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        dialog.show(ctx, &mut app);
    });
    assert!(
        matches!(&dialog,Dialog::Task(task) if task.read_only && !task.payloads_complete && task.draft.prompt==full.prompt.clone().unwrap_or(full.description.clone()))
    );
    assert!(app.task_loading.is_empty());
    app.task_payloads.insert(id, Arc::new(full.clone()));
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        dialog.show(ctx, &mut app);
    });
    assert!(
        matches!(&dialog,Dialog::Task(task) if task.payloads_complete && task.draft.files==full.files)
    );
    dialog.persist_drafts(&mut app);
    assert_eq!(serde_json::to_value(&app.settings).unwrap(), before);
}

#[test]
fn intent_title_shows_a_static_placeholder_until_generated_without_replacing_the_prompt() {
    let app = fixture();
    let snapshot = app.snapshot.as_ref().unwrap();
    let mut ticket = snapshot.tickets[0].clone();
    let original = "Grüße 界 und noch mehr Auftragstext".to_owned();
    ticket.prompt = Some(original.clone());
    assert_eq!(task_intent_text(&ticket), crate::tr!("Intent wird bearbeitet..."));
    ticket.intent_title_requested_unix_ms = Some(1_000);
    assert_eq!(task_intent_text(&ticket), crate::tr!("Intent wird bearbeitet..."));
    ticket.intent_title = Some("Grüße erfassen".into());
    assert_eq!(task_intent_text(&ticket), "Grüße erfassen");
    assert_eq!(task_summary(snapshot, &ticket), "Grüße erfassen");
    assert_eq!(ticket.prompt.as_deref(), Some(original.as_str()));
}

#[test]
fn intent_result_stays_out_of_the_overview_and_is_short_in_the_intent_history() {
    let mut app = fixture();
    app.settings.page = Page::Tasks;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let ticket = &mut snapshot.tickets[0];
    ticket.title = "Originalauftrag".into();
    ticket.intent_title = Some("Kurzer Auftrag".into());
    ticket.prompt = Some("Originalauftrag mit Details".into());
    let id = ticket.id;
    assert_eq!(task_text(snapshot, &snapshot.tickets[0]), "Kurzer Auftrag");

    let command = &mut snapshot.commands[0];
    let mut agent = command.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "\n Ergebnis der Arbeit\nEindeutiges Suchwort \n".into();
    command.state = CommandState::Succeeded;
    command.result = Some(CommandOutput::Agent { agent });
    let mut unrelated = snapshot.tickets[0].clone();
    unrelated.id = TicketId::new();
    unrelated.execution_command = None;
    snapshot.streams[0].ticket_ids.push(unrelated.id);
    assert_eq!(task_text(snapshot, &unrelated), "Kurzer Auftrag");

    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let mut text = Vec::new();
        for _ in 0..4 {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
                ..Default::default()
            }, |ctx| {
                app.draw_shell(ctx);
                if let Some(mut dialog) = app.dialog.take() {
                    if !dialog.show(ctx, app) {
                        app.dialog = Some(dialog);
                    }
                }
            });
            text.clear();
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        }
        text
    };
    app.query = "eindeutiges suchwort".into();
    assert!(!draw(&mut app).iter().any(|text| text.contains("Ergebnis der Arbeit") || text == "Kurzer Auftrag"));
    app.query = "mit details".into();
    let text = draw(&mut app);
    assert!(text.iter().any(|text| text == "Kurzer Auftrag"));
    assert!(!text.iter().any(|text| text.contains("Ergebnis der Arbeit")));
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let Some(CommandOutput::Agent { agent }) = &mut snapshot.commands[0].result else { unreachable!() };
    let result_summary = std::mem::replace(&mut agent.summary, format!("{PUBLICATION_CONFIRMED_PREFIX}\nGit: interne Details"));
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    let previous_status = std::mem::replace(&mut snapshot.tickets[0].status, TicketState::Done);
    let questions = std::mem::take(&mut snapshot.questions);
    app.task_filter = TaskBucket::Archive.index();
    let text = draw(&mut app);
    assert!(text.iter().any(|text| text == "Kurzer Auftrag"), "{text:?}");
    assert!(!text.iter().any(|text| text.contains(PUBLICATION_CONFIRMED_PREFIX) || text.contains("interne Details")));
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let Some(CommandOutput::Agent { agent }) = &mut snapshot.commands[0].result else { unreachable!() };
    agent.summary = result_summary;
    snapshot.tickets[0].status = previous_status;
    snapshot.questions = questions;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    app.query.clear();
    app.settings.page = Page::Overview;
    let text = draw(&mut app);
    assert!(text.iter().any(|text| text == "Kurzer Auftrag"));
    assert!(!text.iter().any(|text| text.contains("Ergebnis der Arbeit")
        || text.contains("Eindeutiges Suchwort")));
    app.view_task(id);
    let text = draw(&mut app);
    assert!(text.iter().any(|text| text.contains("Originalauftrag mit Details")));
    assert!(text.iter().any(|text| text == "Ergebnis der Arbeit…"));
    assert!(!text.iter().any(|text| text == "Ergebnis"
        || text.contains("Eindeutiges Suchwort")
        || text.contains("[yoloforge:")));
}

#[test]
fn intent_preview_ignores_status_only_empty_failed_and_controller_results() {
    let app = fixture();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    let ticket = snapshot.tickets[0].clone();
    let mut agent = snapshot.commands[0].agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Finalizing;
    agent.summary = "Final session archive pending".into();
    snapshot.commands[0].agent_progress = Some(agent.clone());
    assert_eq!(snapshot.task_result_summary(&ticket), None);
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "\n \t".into();
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].result = Some(CommandOutput::Agent { agent: agent.clone() });
    assert_eq!(snapshot.task_result_summary(&ticket), None);
    agent.phase = AgentPhase::Failed;
    agent.summary = "OpenCode execution failed".into();
    snapshot.commands[0].state = CommandState::Failed;
    snapshot.commands[0].result = Some(CommandOutput::Agent { agent: agent.clone() });
    assert_eq!(snapshot.task_result_summary(&ticket), None);
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "Controller decision".into();
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].result = Some(CommandOutput::Agent { agent });
    snapshot.commands[0].agent_spec.as_mut().unwrap().read_only = true;
    assert_eq!(snapshot.task_result_summary(&ticket), None);
}

#[test]
fn non_cancelled_task_archive_requires_confirmed_success_and_no_unresolved_question() {
    let app = fixture();
    let mut snapshot = (**app.snapshot.as_ref().unwrap()).clone();
    let mut ticket = snapshot.tickets[0].clone();
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Current);
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert_eq!(
        task_bucket(&snapshot, &ticket),
        TaskBucket::Current,
        "Success progress without confirmed completion is not archived"
    );
    snapshot.commands[0].state = CommandState::Succeeded;
    for state in [
        QuestionState::Pending,
        QuestionState::Rejected,
        QuestionState::Unknown,
        QuestionState::AnswerQueued,
    ] {
        for question in &mut snapshot.questions {
            question.state = state;
        }
        assert_eq!(
            task_bucket(&snapshot, &ticket),
            TaskBucket::Current,
            "{state:?}"
        );
    }
    for question in &mut snapshot.questions {
        question.state = QuestionState::Answered;
    }
    // Only the canonical server completion event archives the Intent.
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Current);
    ticket.status = TicketState::Done;
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Archive);
    snapshot.commands[0].state = CommandState::Failed;
    ticket.status = TicketState::RecoveryQueued;
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Current);
    snapshot.commands[0].state = CommandState::Succeeded;
    for phase in [
        AgentPhase::WaitingInput,
        AgentPhase::Running,
        AgentPhase::Unknown,
        AgentPhase::Failed,
        AgentPhase::Interrupted,
    ] {
        snapshot.commands[0].agent_progress.as_mut().unwrap().phase = phase;
        assert_eq!(
            task_bucket(&snapshot, &ticket),
            TaskBucket::Current,
            "{phase:?}"
        );
    }
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    ticket.draft = true;
    ticket.status = TicketState::Draft;
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Draft);
    ticket.draft = false;
    ticket.status = TicketState::RecoveryQueued;
    assert_eq!(task_bucket(&snapshot, &ticket), TaskBucket::Current);
    ticket.status = TicketState::Review;
    snapshot.commands[0].kind = CommandKind::PrepareWorkspace;
    assert_eq!(
        task_bucket(&snapshot, &ticket),
        TaskBucket::Current,
        "A successful preparation does not fulfill the task"
    );
}

#[test]
fn task_tabs_show_project_counts_active_selection_and_separate_lists() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut draft = snapshot.tickets[0].clone();
    draft.id = TicketId::new();
    draft.title = "Nur im Draft-Tab".into();
    draft.draft = true;
    draft.status = TicketState::Draft;
    draft.execution_command = None;
    snapshot.tickets.push(draft);
    let mut archived = snapshot.tickets[0].clone();
    archived.id = TicketId::new();
    archived.title = "Nur im Archiv-Tab".into();
    archived.status = TicketState::Done;
    let mut success = snapshot.commands[0].clone();
    success.id = CommandId::new();
    success.state = CommandState::Succeeded;
    success.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    archived.execution_command = Some(success.id);
    snapshot.commands.push(success);
    snapshot.tickets.push(archived);
    let mut failure = snapshot.tickets[0].clone();
    failure.id = TicketId::new();
    failure.title = "Fehler bleibt aktuell".into();
    failure.status = TicketState::HandoffBlocked;
    failure.execution_command = None;
    snapshot.tickets.push(failure);
    let mut foreign = snapshot.tickets[0].clone();
    foreign.id = TicketId::new();
    foreign.project_id = ProjectId::new();
    snapshot.tickets.push(foreign);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    let tab = |index: usize| {
        ctx.data_mut(|d| {
            d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new(("test-task-bucket-tab", index)))
        })
        .unwrap()
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    assert_eq!(app.task_filter, TaskBucket::Current.index());
    assert_eq!([tab(0).2, tab(1).2, tab(2).2], [Some(2), Some(1), Some(1)]);
    let controls = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-controls-row")))
        .unwrap();
    assert!((controls.right() - tab(2).0.right()).abs() < 1.0);
    assert!((controls.center().y - tab(0).0.center().y).abs() < 2.0);
    assert!(tab(0).0.right() < tab(1).0.left() && tab(1).0.right() < tab(2).0.left());
    for index in [0, 1, 2] {
        let pos = tab(index).0.center();
        let _ = draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let output = draw(&mut app, vec![]);
        assert!(tab(index).1);
        for other in [0, 1, 2] {
            assert_eq!(tab(other).1, other == index);
        }
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        for expected in ["Queue (2)", "Entwurf (1)", "Archiv (1)"] {
            assert!(text.iter().any(|t| t == expected));
        }
        assert_eq!(text.iter().any(|t| t == "Nur im Draft-Tab"), index == 1);
        assert_eq!(text.iter().any(|t| t == "Nur im Archiv-Tab"), index == 2);
        assert_eq!(
            text.iter().any(|t| t == "Fehler bleibt aktuell"),
            index == 0
        );
        assert!(!text
            .iter()
            .any(|t| t == "Aktiv / wartend" || t == "Erledigt / Fehler" || t == "Alle"));
        let rect = tab(index).0;
        assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::epaint::Shape::Rect(r) if r.fill==crate::app::BLUE && r.rect.left()==rect.left() && (r.rect.bottom()-rect.bottom()).abs()<1.0)),"Active tab must have an accent underline");
    }
    app.query = "Kein Treffer".into();
    let _ = draw(&mut app, vec![]);
    assert_eq!(
        [tab(0).2, tab(1).2, tab(2).2],
        [Some(2), Some(1), Some(1)],
        "Tab counts must not shrink with the search query"
    );
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let completed = snapshot
        .tickets
        .iter()
        .find(|t| t.title == "Nur im Archiv-Tab")
        .unwrap()
        .execution_command
        .unwrap();
    snapshot.questions[0].command_id = completed;
    snapshot.questions[0].state = QuestionState::Pending;
    snapshot.tickets.iter_mut().find(|t| t.title == "Nur im Archiv-Tab").unwrap().status =
        TicketState::ImplementationNeedsReply;
    let _ = draw(&mut app, vec![]);
    assert_eq!(
        [tab(0).2, tab(1).2, tab(2).2],
        [Some(3), Some(1), Some(0)],
        "A canonical NeedsReply server event must move the task back to current without a write"
    );
    assert!(
        app.settings.pending.is_empty(),
        "Archiving is a read-only grouping, not a workflow mutation"
    );
}

#[test]
fn task_search_and_tabs_share_one_row_at_small_and_large_sizes() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for _ in 0..4 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            );
        }
        let search = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-task-search")))
            .unwrap();
        let first = ctx
            .data_mut(|d| {
                d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new((
                    "test-task-bucket-tab",
                    0_usize,
                )))
            })
            .unwrap()
            .0;
        let last = ctx
            .data_mut(|d| {
                d.get_temp::<(egui::Rect, bool, Option<usize>)>(egui::Id::new((
                    "test-task-bucket-tab",
                    2_usize,
                )))
            })
            .unwrap()
            .0;
        assert!(
            search.right() < first.left(),
            "{size:?}: {search:?} {first:?}"
        );
        assert!((search.center().y - first.center().y).abs() < 2.0);
        assert!(last.right() <= size.x - 20.0, "{size:?}: {last:?}");
    }
}

#[test]
fn question_archive_contains_only_answered_questions_and_sessions_close_only_on_evidence() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let project = s.projects[0].id;
    s.questions[0].state = QuestionState::Answered;
    for state in [
        QuestionState::Pending,
        QuestionState::Rejected,
        QuestionState::AnswerQueued,
        QuestionState::Unknown,
    ] {
        s.questions[1].state = state;
        let current = question_groups_for_tab(&s, project, false);
        let archived = question_groups_for_tab(&s, project, true);
        assert_eq!(current.values().flatten().count(), 1, "{state:?}");
        assert_eq!(archived.values().flatten().count(), 1);
        assert_eq!(current.values().next().unwrap()[0].state, state);
        assert_eq!(
            archived.values().next().unwrap()[0].state,
            QuestionState::Answered
        );
    }
    let mut command = s.commands[0].clone();
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    assert!(
        !session_closed(&s, &command),
        "Finishing a task must not close a reusable session"
    );
    s.runtime_terminations.push(RuntimeTermination {
        automatic_failover: false,
        binding: None,
        request_id: RequestId::new(),
        command_id: command.id,
        stream_id: command.stream_id,
        runner_id: command.runner_id,
        ownership_epoch: command.ownership_epoch,
        runtime: RuntimeRef {
            container_id: "container".into(),
            started_at: "time".into(),
        },
        previous_request: None,
        reason: "Test".into(),
        state: TerminationState::Requested,
        summary: String::new(),
        proof: None,
        result: None,
        archive_may_be_incomplete: false,
    });
    for state in [
        TerminationState::Requested,
        TerminationState::Unknown,
        TerminationState::Stopped,
    ] {
        s.runtime_terminations[0].state = state;
        assert_eq!(
            session_closed(&s, &command),
            state == TerminationState::Stopped
        );
    }
    s.runtime_terminations.clear();
    s.session_closures.push(SessionClosure {
        request_id: RequestId::new(),
        root_command_id: command.session_root(),
        last_command_id: command.id,
        session_id: command.session_id(),
        reason: "Geschlossen".into(),
        closed_unix_ms: 1,
    });
    assert!(session_closed(&s, &command));
}

#[test]
fn session_rows_use_the_latest_assigned_task_and_real_activity_across_continuations() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    s.questions.clear();
    s.commands[0].created_unix_ms = 10;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    s.tickets[0].created_unix_ms = 50;
    s.tickets[0].updated_unix_ms = 80;
    let root = s.commands[0].id;
    let mut next = s.commands[0].clone();
    next.id = CommandId::new();
    next.created_unix_ms = 20;
    next.state = CommandState::Pending;
    next.agent_progress = None;
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    let mut task = s.tickets[0].clone();
    task.id = TicketId::new();
    task.title = "Letzte tatsächlich zugewiesene Aufgabe".into();
    task.execution_command = Some(next.id);
    task.created_unix_ms = 1;
    task.updated_unix_ms = 200;
    s.commands.push(next.clone());
    s.tickets.push(task.clone());
    let mut unrelated = s.commands[0].clone();
    unrelated.id = CommandId::new();
    unrelated.created_unix_ms = 999;
    let mut unrelated_task = task.clone();
    unrelated_task.id = TicketId::new();
    unrelated_task.execution_command = Some(unrelated.id);
    unrelated_task.updated_unix_ms = 999;
    s.commands.push(unrelated);
    s.tickets.push(unrelated_task);
    assert_eq!(session_last_task(&s, &next).unwrap().id, task.id);
    assert_eq!(
        session_row_status(&s, &next),
        "Working",
        "A queued continuation must not hide an already running execution"
    );
    s.session_activity_unix_ms.insert(next.session_id(), 250);
    assert_eq!(session_last_activity(&s, &next), 250);
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::WaitingInput;
    assert_eq!(session_row_status(&s, &next), "Offen");
    s.session_closures.push(SessionClosure {
        request_id: RequestId::new(),
        root_command_id: root,
        last_command_id: next.id,
        session_id: next.session_id(),
        reason: "Geschlossen".into(),
        closed_unix_ms: 300,
    });
    assert_eq!(session_row_status(&s, &next), "Geschlossen");
    assert_eq!(session_last_activity(&s, &next), 300);
}

#[test]
fn session_list_index_preserves_activity_and_last_task_semantics() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    s.questions.clear();
    let template = s.commands[0].clone();
    let ticket = s.tickets[0].clone();
    for i in 0..32 {
        let root = CommandId::new();
        for turn in 0..4 {
            let mut command = template.clone();
            command.id = if turn == 0 { root } else { CommandId::new() };
            command.created_unix_ms = i * 10 + turn;
            command.agent_spec.as_mut().unwrap().continuation = (turn != 0).then_some(SessionContinuation {
                root_command_id: root, previous_command_id: root,
            });
            let mut assigned = ticket.clone();
            assigned.id = TicketId::new();
            assigned.execution_command = Some(command.id);
            assigned.created_unix_ms = (turn % 2) * 10; // Exercise ties and creation vs assignment order.
            assigned.updated_unix_ms = i * 20 + turn;
            s.tickets.push(assigned);
            s.commands.push(command);
        }
        s.session_activity_unix_ms.insert(agent_session_id(root), i * 30);
        s.session_closures.push(SessionClosure {
            request_id: RequestId::new(), root_command_id: root, last_command_id: root,
            session_id: agent_session_id(root), reason: String::new(), closed_unix_ms: i * 40,
        });
    }
    let mut unassigned = ticket.clone();
    unassigned.id = TicketId::new();
    unassigned.execution_command = None;
    unassigned.created_unix_ms = 9_999;
    unassigned.updated_unix_ms = 99_999; // Unassigned tickets must not become session activity.
    s.streams[0].ticket_ids.push(unassigned.id);
    s.tickets.push(unassigned.clone());
    let mut missing = unassigned;
    missing.id = TicketId::new();
    missing.execution_command = Some(CommandId::new());
    s.tickets.push(missing);
    let mut reviewer = template.clone();
    reviewer.id = CommandId::new();
    reviewer.agent_spec.as_mut().unwrap().review_of = Some(ticket.id);
    s.commands.push(reviewer);
    let index = SessionListIndex::new(&s);
    for command in &s.commands {
        assert_eq!(index.activity(command), session_last_activity(&s, command));
        assert_eq!(index.last_task(command).map(|t| t.id), session_last_task(&s, command).map(|t| t.id));
    }
    let mut missing_review = template.clone();
    missing_review.agent_spec.as_mut().unwrap().review_of = Some(TicketId::new());
    assert!(index.last_task(&missing_review).is_none());
    let mut direct = factory_protocol::directs::Direct { queue_wait: None, decision_pending: false,
        reference: None,
        id: CommandId::new(), project_id: s.projects[0].id, release_agent: false,
        state: factory_protocol::directs::DirectState::Open, created_unix_ms: 42,
        stream_id: None, selection: None, root_command_id: None, current_command_id: None, preparation_failed: false,
    };
    assert_eq!(index.direct_activity(&direct), 42);
    direct.root_command_id = Some(CommandId::new());
    assert_eq!(index.direct_activity(&direct), 42);
    direct.root_command_id = Some(template.id);
    assert_eq!(index.direct_activity(&direct), session_last_activity(&s, &template));
}

fn large_session_list_snapshot(sessions: usize) -> Snapshot {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let template = s.commands[0].clone();
    let ticket = s.tickets[0].clone();
    let stream = s.streams[0].clone();
    s.commands.clear();
    s.tickets.clear();
    s.streams.clear();
    s.questions.clear();
    s.directs.clear();
    for i in 0..sessions {
        let root = CommandId::new();
        let mut owner = stream.clone();
        owner.id = StreamId::new();
        let mut assigned = ticket.clone();
        assigned.id = TicketId::new();
        assigned.title = format!("Session {i}");
        assigned.created_unix_ms = i as u64;
        assigned.updated_unix_ms = i as u64 + 100_000;
        owner.ticket_ids = vec![assigned.id];
        for turn in 0..4 {
            let mut command = template.clone();
            command.id = if turn == 0 { root } else { CommandId::new() };
            command.stream_id = owner.id;
            command.created_unix_ms = (i * 4 + turn) as u64;
            command.state = CommandState::Succeeded;
            command.agent_progress = None;
            command.result = None;
            command.agent_spec.as_mut().unwrap().continuation = (turn != 0).then_some(SessionContinuation {
                root_command_id: root, previous_command_id: root,
            });
            assigned.execution_command = Some(command.id);
            s.commands.push(command);
        }
        s.streams.push(owner);
        s.tickets.push(assigned);
    }
    s
}

#[test]
fn session_list_index_scales_to_ten_thousand_sessions() {
    let s = large_session_list_snapshot(10_000);
    let started = std::time::Instant::now();
    let index = SessionListIndex::new(&s);
    let mut rows: Vec<_> = s.commands.iter().step_by(4).collect();
    rows.sort_by_cached_key(|command| std::cmp::Reverse(index.activity(command)));
    for (position, command) in rows.iter().enumerate() {
        let expected = 9_999 - position;
        assert_eq!(index.activity(command), expected as u64 + 100_000);
        assert_eq!(index.last_task(command).unwrap().title, format!("Session {expected}"));
    }
    let elapsed = started.elapsed();
    eprintln!("Indexing, sorting and metadata for 10,000 sessions / 40,000 commands: {elapsed:?}");
    assert!(elapsed < std::time::Duration::from_secs(3), "Snapshot joins must not become nested row scans: {elapsed:?}");
}

#[test]
fn direct_list_large_snapshot_only_renders_visible_rows() {
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut app = fixture();
        let mut snapshot = large_session_list_snapshot(300);
        for command in snapshot.commands.iter().step_by(4) {
            snapshot.directs.push(factory_protocol::directs::Direct { queue_wait: None, decision_pending: false,
                id: command.id, reference: None, release_agent: false, project_id: snapshot.projects[0].id,
                state: factory_protocol::directs::DirectState::Open,
                created_unix_ms: command.created_unix_ms, stream_id: Some(command.stream_id), selection: None,
                root_command_id: Some(command.id), current_command_id: Some(command.id), preparation_failed: false,
            });
        }
        app.snapshot = Some(Arc::new(snapshot));
        app.settings.project = Some(app.snapshot.as_ref().unwrap().projects[0].id);
        app.settings.page = Page::Sessions;
        let oldest = app.snapshot.as_ref().unwrap().commands[0].session_root();
        let newest = app.snapshot.as_ref().unwrap().commands.last().unwrap().session_root();
        let ctx = app.backend.context().clone();
        let started = std::time::Instant::now();
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let elapsed = started.elapsed();
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(!text.is_empty());
        let row = |root| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-manual-session-card", root))));
        assert!(row(newest).is_some(), "Latest activity remains first");
        assert!(row(oldest).is_none(), "Offscreen rows must not be rendered");
        let range = ctx.data(|data| data.get_temp::<std::ops::Range<usize>>(
            egui::Id::new("test-session-list-range"))).unwrap();
        assert!(range.len() < 30, "Only the viewport and a small overscan should be rendered: {range:?}");
        eprintln!("Session list frame at {size:?}, 300 sessions / 1,200 commands: {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_secs(3), "Session list must return control to the event loop: {elapsed:?}");
    }
}

#[test]
fn direct_row_opens_its_session_without_legacy_intent_actions() {
    let mut app = fixture();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].status = TicketState::ImplementationNeedsReply;
    app.settings.page = Page::Sessions;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = s.commands[0].clone();
    let root = command.session_root();
    s.directs.push(factory_protocol::directs::Direct { queue_wait: None, decision_pending: false,
        id: root, reference: Some("DEMO-17".into()), release_agent: false, project_id: s.projects[0].id,
        state: factory_protocol::directs::DirectState::Open, created_unix_ms: 10,
        stream_id: Some(command.stream_id), selection: None, root_command_id: Some(root),
        current_command_id: Some(command.id), preparation_failed: false,
    });
    s.session_titles
        .insert(command.session_id(), "Titel aus OpenCode".into());
    let activity = 1_700_000_000_000;
    s.session_activity_unix_ms
        .insert(command.session_id(), activity);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, size, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    let rect = |name| {
        ctx.data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new((name, root))))
            .unwrap()
    };
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for _ in 0..4 {
            let _ = draw(&mut app, size, vec![]);
        }
        let output = draw(&mut app, size, vec![]);
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert!(text.iter().any(|t| t == "Titel aus OpenCode"));
        assert!(text.iter().any(|t| t.starts_with("DEMO-17: ")));
        assert!(!text.iter().any(|t| t.starts_with("Letzter Intent:")));
        assert!(text
            .iter()
            .any(|t| t == &format!("Manuell · Zuletzt aktiv {}", timestamp(activity))));
        for removed in [
            "Verwaltung …",
            "Rolle:",
            "Runtime-Beendigung:",
            "Runner:",
            "Metadaten und Ausführung",
            "OpenCode-Präsenz unbekannt",
        ] {
            assert!(
                !text.iter().any(|t| t.contains(removed)),
                "{removed} must not clutter the row"
            );
        }
        let card = rect("test-manual-session-card");
        let title = rect("test-manual-session-title");
        assert!(card.contains_rect(title) && title.left() > card.left() + f32::from(design::FLOW_CARD_INSET));
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-row-close", root)))).is_none());
        assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,egui::epaint::Shape::Text(t) if t.galley.job.text=="Titel aus OpenCode" && t.galley.job.sections.iter().all(|s|s.format.font_id.size==14.0))));
    }
    let _ = draw(&mut app, egui::vec2(1360.0, 900.0), click_events(rect("test-manual-session-title").center()));
    assert_eq!(app.tabs[app.active_tab - 1].direct_id, Some(root));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn opening_a_draft_blocks_the_full_window_until_the_edit_response() {
    for size in [egui::vec2(600.0, 400.0), egui::vec2(1440.0, 900.0)] {
        let mut app = fixture();
        app.online = true;
        let ticket = &mut Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0];
        ticket.draft = true;
        ticket.status = TicketState::Draft;
        let ticket = ticket.clone();
        let ctx = app.backend.context().clone();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let scrim = egui::Color32::from_black_alpha(200);
        let button = std::cell::Cell::new(egui::Rect::NOTHING);
        let clicks = std::cell::Cell::new(0);
        let draw = |app: &mut App, events| {
            ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let response = ui.button("Underlying action");
                    button.set(response.rect);
                    if response.clicked() { clicks.set(clicks.get() + 1); }
                });
                app.draw_dialog(ctx);
            })
        };
        draw(&mut app, vec![]);
        app.edit_task(ticket.id);
        let request = app.settings.pending[0].clone();
        let output = draw(&mut app, vec![]);
        let cover = output.shapes.iter().position(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.rect == screen && rect.fill == scrim
        )).expect("the scrim covers the window on the first frame");
        assert!(output.shapes[cover + 1..].iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Path(path) if !path.points.is_empty() && path.points.iter().all(|point|
                (point.distance(screen.center()) - 14.0).abs() < 0.1)
        )), "the spinner is centered in the window");
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert_eq!(text, ["Underlying action"], "no loading dialog or inline text");

        let mut events = click_events(button.get().center());
        events.push(egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        draw(&mut app, events);
        assert!(matches!(app.dialog, Some(Dialog::TaskEditing { .. })));

        let detail = "Technical reservation failure";
        app.backend.emit_for_test(crate::backend::Event::Request(request.id, Err(crate::backend::Failure {
            message: detail.into(), uncertain: true,
        })));
        app.receive();
        let output = draw(&mut app, vec![]);
        assert!(app.dialog.is_none());
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Rect(rect) if rect.fill == scrim
        )));
        assert!(app.notices.is_empty(), "Automatic request recovery needs no toast");
        assert!(app.action_errors.iter().any(|(_, message)| message.contains(detail)));
        assert_eq!(clicks.get(), 0, "the action behind the overlay must not receive the click");
        draw(&mut app, click_events(button.get().center()));
        assert_eq!(clicks.get(), 1, "the window is interactive again after a failure");

        app.edit_task(ticket.id);
        assert_eq!(app.settings.pending.len(), 1);
        assert_eq!(app.settings.pending[0].id, request.id);
        let edit_token = serde_json::from_value(request.body["request_id"].clone()).unwrap();
        app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(TaskEdit {
            ticket, edit_token, local_mcps: vec![], include_project_knowledge: false, grill_me: false,
        }))));
        app.receive();
        assert!(matches!(app.dialog, Some(Dialog::Task(_))));
    }
}

#[test]
fn intent_edit_loading_overlay_explains_why_the_window_is_blocked() {
    let mut app = fixture();
    let id = app.snapshot.as_ref().unwrap().tickets[0].id;
    let request = 42;
    app.in_flight.insert(request);
    let mut dialog = Dialog::TaskEditing { id, request, enqueue: false };
    let ctx = app.backend.context().clone();
    assert_hover_tooltip(&ctx, egui::pos2(160.0, 180.0),
        crate::tr!("Der Intent wird zur Bearbeitung geladen."), |events| {
            ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                events, ..Default::default()
            }, |ctx| assert!(!dialog.show(ctx, &mut app)))
        });
}

#[test]
fn editing_waits_for_admission_and_keeps_full_payload_and_ownership_when_closed() {
    let mut app = fixture();
    app.online = true;
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.payloads_deferred = true;
    s.commands.clear();
    s.streams.clear();
    s.questions.clear();
    let ticket = &mut s.tickets[0];
    ticket.execution_command = None;
    ticket.status = TicketState::Backlog;
    let id = ticket.id;
    s.editable_tasks.insert(id, ticket.revision);
    let mut full = ticket.clone();
    full.draft = true;
    full.status = TicketState::Draft;
    full.revision.0 += 1;
    full.files
        .push(PromptFile::from_bytes("notizen.txt".into(), "Grüße".as_bytes()).unwrap());
    app.take_out_of_queue(id);
    let request = match app.dialog {
        Some(Dialog::TaskEditing { request, .. }) => request,
        _ => panic!("Must wait for server admission"),
    };
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].path, format!("/v1/tasks/{id}/edit"));
    assert!(app.settings.task_drafts.is_empty());
    let token = RequestId::new();
    // Closing before the response must not lose the reservation.
    app.dialog = None;
    app.accept_task_edit(
        request,
        TaskEdit {
            include_project_knowledge: false,
            grill_me: false,
            ticket: full.clone(),
            edit_token: token,
            local_mcps: vec!["blender".into()],
        },
    );
    assert!(app.dialog.is_none());
    let saved = &app.settings.task_drafts[0];
    assert_eq!(saved.edit_token, Some(token));
    assert_eq!(saved.local_mcps.as_deref(), Some(&["blender".into()][..]));
    assert_eq!(saved.files, full.files);
    assert!(app.snapshot.as_ref().unwrap().tickets[0].files[0]
        .data
        .is_empty());
    app.dialog = Some(Dialog::TaskEditing { id, request, enqueue: false });
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0]
        .revision
        .0 += 1;
    app.accept_task_edit(
        request,
        TaskEdit {
            include_project_knowledge: false,
            grill_me: false,
            ticket: full,
            edit_token: token,
            local_mcps: Vec::new(),
        },
    );
    let mut dialog = app.dialog.take().unwrap();
    assert_eq!(
        app.snapshot.as_ref().unwrap().tickets[0].revision.0,
        app.settings.task_drafts[0].revision.0 + 1,
        "A late edit receipt must not roll back newer snapshot metadata"
    );
    if let Dialog::Task(task) = &mut dialog {
        task.draft.prompt.clear();
        task.draft.images.clear();
        task.draft.files.clear();
    } else {
        panic!("Expected task composer");
    }
    dialog.persist_drafts(&mut app);
    assert_eq!(
        app.settings.task_drafts[0].edit_token,
        Some(token),
        "Even an emptied local draft must retain its server reservation"
    );
}

#[test]
fn queueing_a_draft_updates_the_list_without_waiting_for_a_snapshot() {
    use crate::backend::{Event, Failure};

    for (success, scenario) in [(false, "reservation"), (true, "reservation"),
        (true, "server-only"), (true, "local-only"), (true, "same-legacy"), (true, "conflict")] {
        let mut app = fixture();
        app.set_page(Page::Tasks);
        app.task_filter = TaskBucket::Draft.index();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.payloads_deferred = true;
        snapshot.commands.clear();
        snapshot.streams.clear();
        snapshot.questions.clear();
        let draft = &mut snapshot.tickets[0];
        draft.draft = true;
        draft.status = TicketState::Draft;
        draft.execution_command = None;
        draft.prompt = Some("Einzureihender Testentwurf".into());
        let mut draft = draft.clone();
        let file = PromptFile::from_bytes("test.txt".into(), b"Anhang").unwrap();
        let local_prompt = "Lokal fortgesetzter Entwurf";
        let token = RequestId::new();
        let Dialog::Task(mut saved) = Dialog::task(app.server.clone(), draft.project_id, Some(&draft)) else { unreachable!() };
        saved.draft.edit_token = Some(token);
        saved.draft.files.push(file.clone());
        saved.draft.local_mcps = Some(vec![]);
        saved.draft.base = Some(crate::persistence::TaskDraftBase {
            content: saved.draft.content_digest(), model_known: false, implementer: None,
        });
        if scenario != "server-only" { saved.draft.prompt = local_prompt.into(); }
        if scenario == "same-legacy" { saved.draft.base = None; }
        if scenario != "reservation" {
            draft.revision.0 += 1;
            match scenario {
                "local-only" => {},
                "same-legacy" => draft.prompt = Some(local_prompt.into()),
                _ => draft.prompt = Some("Neu auf dem Server".into()),
            }
            if scenario != "server-only" {
                Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].revision = draft.revision;
            }
        }
        saved.persist(&mut app);
        let ctx = app.backend.context().clone();
        let input = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            events, ..Default::default()
        };
        let draw = |app: &mut App, events| ctx.run(input(events), |ctx| app.draw_shell(ctx));
        let draft_list_is_empty = |app: &mut App| {
            let mut text = Vec::new();
            for shape in draw(app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
            text.iter().any(|line| line == crate::tr!("Keine Entwürfe"))
        };
        for _ in 0..3 { assert!(!draft_list_is_empty(&mut app)); }
        let open_draft = |app: &mut App| {
            let card: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-row-title", draft.id)))).unwrap();
            let _ = draw(app, click_events(card.center()));
            let _ = draw(app, vec![]);
            assert_eq!(app.detail, Some(draft.id));
        };
        app.enqueue_draft(draft.id);
        let Some(Dialog::TaskEditing { request, enqueue: true, .. }) = app.dialog else {
            panic!("Queue action must reserve the draft first");
        };
        assert!(draft_list_is_empty(&mut app), "Hide the draft before the server responds");
        assert!(app.snapshot.as_ref().unwrap().tickets[0].draft);

        let request = if scenario == "server-only" {
            Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].revision = draft.revision;
            app.backend.emit_for_test(Event::Request(request, Err(Failure {
                message: "Aggregate changed; reload before editing".into(), uncertain: false,
            })));
            app.receive();
            let Some(Dialog::TaskEditing { request, enqueue: true, .. }) = app.dialog else {
                panic!("The same click must retry admission when a newer draft is known");
            };
            assert_eq!(app.settings.pending[0].body["expected_revision"], json!(draft.revision));
            request
        } else { request };

        // Reacquiring an expired reservation increments the revision without touching
        // the draft content. A previously saved edit token must not block enqueueing.
        assert_eq!(app.settings.pending[0].body["edit_token"], json!(token));
        draft.revision.0 += 1;
        draft.files.push(file.clone());
        app.backend.emit_for_test(Event::Request(request, Ok(json!(TaskEdit {
            ticket: draft.clone(), edit_token: token, local_mcps: vec![], include_project_knowledge: false, grill_me: false,
        }))));
        app.receive();
        assert!(draft_list_is_empty(&mut app), "Keep it hidden between reservation and submission");
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        if scenario == "conflict" {
            assert!(app.dialog.is_none());
            assert!(app.settings.pending.is_empty(), "A newer server revision must not be overwritten");
            assert!(!draft_list_is_empty(&mut app));
            assert_eq!(app.settings.task_drafts[0].prompt, local_prompt);
            assert_eq!(app.notices.last().unwrap().0, crate::tr!(
                "Serverentwurf und lokale Änderungen lassen sich nicht sicher zusammenführen. Wähle „Lokale Änderungen separat sichern“ und danach erneut „Einreihen“."
            ));
            open_draft(&mut app);
            let separate: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-detail-separate", draft.id)))).unwrap();
            let _ = draw(&mut app, click_events(separate.center()));
            assert!(app.dialog.is_none());
            let copy = app.settings.offline_tasks[0].edit.as_ref().unwrap();
            assert_eq!(copy.prompt, local_prompt);
            assert_eq!(copy.files, [file.clone()]);
            assert!(copy.ticket.is_none());
            let _ = draw(&mut app, vec![]);
            let queue: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-task-detail-queue", draft.id)))).unwrap();
            let _ = draw(&mut app, click_events(queue.center()));
            let Some(Dialog::TaskEditing { request, enqueue: true, .. }) = app.dialog else {
                panic!("Retry must reserve the server draft without opening the editor");
            };
            app.backend.emit_for_test(Event::Request(request, Ok(json!(TaskEdit {
                ticket: draft.clone(), edit_token: token, local_mcps: vec![], include_project_knowledge: false, grill_me: false,
            }))));
            app.receive();
            let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        }
        let Some(Dialog::TaskQueue(task)) = &app.dialog else { panic!("Queue action must not open the editor"); };
        assert!(task.request.is_none(), "Wait for current MCP grants before submitting");
        let mcp_read = app.next_request - 1;
        assert!(app.in_flight.contains(&mcp_read));
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        assert!(matches!(&app.dialog, Some(Dialog::TaskQueue(task))
            if task.request.is_none()),
            "Keep the loading overlay open while MCP grants are loading");
        app.backend.emit_for_test(Event::Request(mcp_read, Ok(json!({
            "revision": 0, "required": [], "optional": [],
        }))));
        app.receive();
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        let Some(Dialog::TaskQueue(task)) = &app.dialog else { panic!("MCP response must continue queueing"); };
        let submit = task.request.expect("Queue action must submit automatically");
        let write = app.settings.pending.iter().find(|write| write.id == submit).unwrap();
        let (submission, _, _) = crate::model_settings::submitted(&write.path, &write.body).unwrap();
        let expected_prompt = if matches!(scenario, "server-only" | "conflict") { "Neu auf dem Server" } else { local_prompt };
        assert_eq!(submission.task.prompt, expected_prompt);
        assert_eq!(submission.task.expected_revision, draft.revision);
        assert_eq!(submission.files, [file]);
        assert!(draft_list_is_empty(&mut app));
        let stale = app.snapshot.as_ref().unwrap().as_ref().clone();
        let mut queued = draft.clone();
        queued.prompt = Some(expected_prompt.into());
        queued.draft = false;
        queued.status = TicketState::Backlog;
        queued.revision.0 += 1;
        app.backend.emit_for_test(Event::Request(submit, if success {
            Ok(json!(queued))
        } else {
            Err(Failure { message: "Revision conflict".into(), uncertain: false })
        }));
        app.receive();
        let _ = ctx.run(input(vec![]), |ctx| app.draw_dialog(ctx));
        assert!(app.dialog.is_none(), "Queue completion must not open the editor");
        assert_eq!(draft_list_is_empty(&mut app), success);
        let snapshot = app.snapshot.as_ref().unwrap();
        let ticket = &snapshot.tickets[0];
        assert_eq!(ticket.id, draft.id);
        assert_eq!(ticket.draft, !success);
        assert!(ticket.files[0].data.is_empty());
        if success {
            assert!(app.settings.task_drafts.is_empty());
            if scenario == "conflict" { assert_eq!(app.settings.offline_tasks[0].draft.prompt, local_prompt); }
            assert_eq!(task_bucket(snapshot, ticket), TaskBucket::Current);
            app.backend.emit_for_test(Event::Snapshot(Ok(stale.clone())));
            app.receive();
            assert!(draft_list_is_empty(&mut app), "An older snapshot must not resurrect the draft");
            let mut newer_draft = stale;
            newer_draft.tickets[0].revision.0 = queued.revision.0 + 1;
            app.backend.emit_for_test(Event::Snapshot(Ok(newer_draft)));
            app.receive();
            assert!(!draft_list_is_empty(&mut app), "A newer server draft remains visible");
        } else {
            assert_eq!(app.settings.task_drafts[0].prompt, local_prompt);
            assert_eq!(app.notices.last().unwrap().0, crate::tr!(
                "Intent konnte nicht eingereiht werden. Der Entwurf bleibt erhalten. Details stehen im Log."
            ));
        }
    }
}

#[test]
fn reopening_an_uncertain_task_save_reconciles_the_original_request_not_a_new_edit() {
    let mut app = fixture();
    app.online = true;
    let ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    let file = PromptFile::from_bytes("original.txt".into(), "Originalinhalt".as_bytes()).unwrap();
    let body = SubmitTask {
        runner_selection: None,
        include_project_knowledge: Some(false),
        grill_me: None,
        edit_token: Some(RequestId::new()),
        task: SaveTask {
            request_id: RequestId::new(),
            id: Some(ticket.id),
            expected_revision: ticket.revision,
            project_id: ticket.project_id,
            prompt: "Privater Entwurf".into(),
            images: vec![],
            requested_session: None,
        },
        draft: false,
        files: vec![file.clone()],
    };
    let request = app.write(
        "Aufgabe speichern",
        "POST",
        "/v1/tasks/submit".into(),
        json!(body),
    );
    app.edit_task(ticket.id);
    assert_eq!(app.settings.pending.len(), 1);
    if let Some(Dialog::Task(task)) = &app.dialog {
        assert_eq!(task.request, Some(request));
        assert_eq!(task.draft.prompt, "Privater Entwurf");
        assert_eq!(task.draft.files, vec![file]);
    } else {
        panic!("Expected locked reconciliation of the existing save");
    }
}

#[test]
fn offline_runner_keeps_its_routing_run_in_the_active_orchestrator_view() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.runners[0].connection = ConnectionState::Unreachable;
    let command = &mut snapshot.commands[0];
    command.runner_id = snapshot.runners[0].id;
    command.state = CommandState::Accepted;
    let root = command.id;
    let spec = command.agent_spec.as_mut().unwrap();
    spec.role = "orchestrator".into();
    spec.read_only = true;
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::Backlog;
    ticket.execution_command = None;
    let id = ticket.id;
    snapshot.intent_routing_commands.insert(id, root);
    assert_eq!(task_display_status(snapshot, &snapshot.tickets[0]), crate::tr!("Wartet auf Runner"));
    assert_eq!(snapshot.tickets[0].status, TicketState::Backlog,
        "the offline routing run does not mutate the canonical queued state");
    app.view_intent(id);
    assert!(app.dialog.is_none());
    let active = app.active_tab - 1;
    assert_eq!(app.tabs[active].root, root);
    assert_eq!(app.tabs[active].selected_execution, Some(root));
    assert!(app.tabs[active].awaiting_session, "The default view follows the Orchestrator log until implementation is assigned");
    assert_eq!(crate::project_agents::log_role(&app, active), Some("orchestrator"));
    app.view_intent_run(id, Some(root));
    assert_eq!(app.tabs.len(), 1);
    let tab = &app.tabs[app.active_tab - 1];
    assert_eq!(tab.root, root);
    assert_eq!(tab.selected_execution, Some(root));
    assert!(!tab.awaiting_session, "An explicit execution link still selects the known run");
}

#[test]
fn a_snapshot_in_flight_cannot_resurrect_a_deleted_intent() {
    let mut app = fixture();
    let before = app.snapshot.as_ref().unwrap().as_ref().clone();
    let ticket = before.tickets[0].id;
    let request = app.write("Intent löschen", "DELETE", format!("/v1/tasks/{ticket}"),
        json!({"request_id": RequestId::new()}));
    app.backend.emit_for_test(crate::backend::Event::Request(request,
        Ok(json!({"id": ticket, "status": "cancelled"}))));
    app.receive();
    assert!(!app.snapshot.as_ref().unwrap().tickets.iter().any(|t| t.id == ticket));
    let mut after = before.clone();
    after.tickets.retain(|t| t.id != ticket);
    after.event_cursor += 1;
    for snapshot in [before.clone(), after, before] {
        app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
        app.receive();
        assert!(!app.snapshot.as_ref().unwrap().tickets.iter().any(|t| t.id == ticket));
    }
}

#[test]
fn navigation_restores_project_scoped_search_and_filter_without_stale_details() {
    let mut app = fixture();
    let project = app.settings.project;
    app.settings.page = Page::Tasks;
    app.query = "Grüße".into();
    app.task_filter = 1;
    app.set_page(Page::Sessions);
    assert!(app.query.is_empty());
    app.set_page(Page::Tasks);
    assert_eq!(app.query, "Grüße");
    assert_eq!(app.task_filter, 1);
    app.set_project(Some(ProjectId::new()));
    assert!(app.query.is_empty());
    assert_eq!(app.task_filter, 0);
    app.set_project(project);
    assert_eq!(app.query, "Grüße");
}

#[test]
fn every_page_and_dialog_renders_at_small_and_large_sizes_without_writes() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let pages = [
        Page::Tasks,
        Page::Sessions,
        Page::Orchestrator,
        Page::Supervisor,
        Page::Diagnostics,
        Page::Overview,
        Page::Infrastructure,
    ];
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for page in pages {
            app.settings.page = page;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            );
            assert!(!output.shapes.is_empty());
        }
        let project = app.settings.project.unwrap();
        for mut dialog in [
            Dialog::task(app.server.clone(), project, None),
            Dialog::FactorySettings,
            Dialog::connection(app.server.clone()),
            Dialog::ConnectionInfo,
            Dialog::project_settings(project),
        ] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    dialog.show(ctx, &mut app);
                },
            );
            assert!(!output.shapes.is_empty());
        }
    }
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn pages_keep_the_breadcrumb_without_repeating_the_page_heading() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let repeated = [
        "Intents",
        "Fragen",
        "Sessions",
        "Orchestrator",
        "Supervisor",
        "Runner · alle Projekte",
        "Diagnose",
        "Benachrichtigungen · alle Projekte",
        "Factory Overview",
        "Einstellungen",
    ];
    for page in [
        Page::Tasks,
        Page::Sessions,
        Page::Orchestrator,
        Page::Supervisor,
        Page::Overview,
        Page::Infrastructure,
        Page::Diagnostics,
    ] {
        app.settings.page = page;
        let mut output = None;
        for _ in 0..4 {
            output = Some(ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1360.0, 900.0),
                    )),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            ));
        }
        let output = output.unwrap();
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert!(
            text.iter()
                .any(|text| text.contains(&format!("›  {}", page.title()))),
            "{page:?}: breadcrumb missing"
        );
        fn has_repeated_heading(shape: &egui::epaint::Shape, titles: &[&str]) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    titles.contains(&t.galley.job.text.as_str())
                        && t.galley
                            .job
                            .sections
                            .iter()
                            .any(|s| s.format.font_id.size == 27.0)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().any(|s| has_repeated_heading(s, titles))
                }
                _ => false,
            }
        }
        assert!(
            !output
                .shapes
                .iter()
                .any(|s| has_repeated_heading(&s.shape, &repeated)),
            "{page:?} repeats its title in the content"
        );
    }
}

#[test]
fn overview_header_has_no_integrator_action() {
    use factory_protocol::project_sync::FACTORY_MERGER_CAPABILITY;

    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
        let mut app = fixture();
        app.settings.page = Page::Overview;
        Arc::make_mut(app.snapshot.as_mut().unwrap()).server_capabilities.push(FACTORY_MERGER_CAPABILITY.into());
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let rect = |name| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(name))).unwrap();

        draw(&mut app, vec![]);
        let output = draw(&mut app, vec![]);
        let header = rect("test-page-header");
        let title = format!("Projekt 界  ›  {}", Page::Overview.title());
        let breadcrumb = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.job.text == title => Some(t.galley.rect.translate(t.pos.to_vec2())),
            _ => None,
        }).expect("overview breadcrumb");
        assert!(header.contains_rect(breadcrumb));
        let mut text = vec![];
        for shape in &output.shapes {
            shape_text(&shape.shape, &mut text);
        }
        assert!(!text.iter().any(|text| text == crate::tr!("Integrator öffnen")));
        assert_eq!(app.active_tab, 0);
    }
}

#[test]
fn draft_cards_open_the_prefilled_editor_without_optional_editable_task_metadata() {
    for target in ["test-task-row-title", "test-task-row-prompt", "test-task-card"] {
        assert_draft_card_opens_editor(target);
    }
}

fn assert_draft_card_opens_editor(target: &str) {
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    snapshot.streams.clear();
    snapshot.questions.clear();
    snapshot.editable_tasks.clear();
    snapshot.server_capabilities.push(DELETE_TASK_CAPABILITY.into());
    let ticket = &mut snapshot.tickets[0];
    ticket.draft = true;
    ticket.status = TicketState::Draft;
    ticket.execution_command = None;
    ticket.prompt = Some("This is the draft prompt".into());
    let mut ticket = ticket.clone();
    let id = ticket.id;
    app.task_filter = TaskBucket::Draft.index();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| { app.draw_shell(ctx); app.draw_dialog(ctx); },
        )
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let rect: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new((target, id)))).unwrap();
    let pos = if target == "test-task-card" { rect.left_center() + egui::vec2(6.0, 0.0) } else { rect.center() };
    let _ = draw(&mut app, click_events(pos));
    assert!(app.detail.is_none());
    let Some(Dialog::TaskEditing { id: edited, request, enqueue: false }) = app.dialog else {
        panic!("{target} must reserve the draft for editing");
    };
    assert_eq!(edited, id);
    assert!(app.tabs.is_empty());
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].path, format!("/v1/tasks/{id}/edit"));
    assert!(
        app.settings.task_drafts.is_empty(),
        "Never bypass the server reservation"
    );
    let file = PromptFile::from_bytes("draft.txt".into(), b"Full attachment").unwrap();
    ticket.files.push(file.clone());
    ticket.revision.0 += 1;
    let edit_token = serde_json::from_value(app.settings.pending[0].body["request_id"].clone()).unwrap();
    app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(TaskEdit {
        ticket: ticket.clone(), edit_token, local_mcps: vec![], include_project_knowledge: true, grill_me: true,
    }))));
    app.receive();
    let Some(Dialog::Task(task)) = &app.dialog else { panic!("Expected the shared intent composer"); };
    assert!(!task.read_only);
    assert_eq!(task.draft.ticket, Some(id));
    assert_eq!(task.draft.prompt, "This is the draft prompt");
    assert_eq!(task.draft.files, [file.clone()]);
    assert!(task.draft.include_project_knowledge);
    assert_eq!(task.draft.grill_me, Some(true));
    assert!(app.settings.pending.is_empty(), "Opening a draft does not submit it");
    if target != "test-task-card" { return; }
    let editor = task.id;
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let delete: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new(("test-draft-delete", editor)))).unwrap();
    let _ = draw(&mut app, click_events(delete.center()));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    assert!(app.settings.pending.is_empty(), "Opening confirmation must not delete");
    let _ = draw(&mut app, vec![egui::Event::Key { key: egui::Key::Escape,
        physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    assert!(matches!(&app.dialog, Some(Dialog::Task(task)) if task.id == editor && task.draft.files == [file]));
    assert!(app.settings.pending.is_empty(), "Cancelling confirmation must not delete");
    let _ = draw(&mut app, click_events(delete.center()));
    for _ in 0..3 { let _ = draw(&mut app, vec![]); }
    let confirm: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-task-delete-confirm"))).unwrap();
    let _ = draw(&mut app, click_events(confirm.center()));
    let [pending] = app.settings.pending.as_slice() else { panic!("expected one delete request"); };
    assert_eq!(pending.method, "DELETE");
    assert_eq!(pending.path, format!("/v1/tasks/{id}/intent"));
    ticket.status = TicketState::Cancelled;
    ticket.draft = false;
    app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(ticket))));
    app.receive();
    let _ = draw(&mut app, vec![]);
    assert!(app.dialog.is_none());
    assert!(app.settings.task_drafts.is_empty());
}

pub(crate) fn shape_text(shape: &egui::epaint::Shape, text: &mut Vec<String>) {
    match shape {
        egui::epaint::Shape::Text(value) => text.push(value.galley.job.text.clone()),
        egui::epaint::Shape::Vec(shapes) => {
            for shape in shapes {
                shape_text(shape, text);
            }
        }
        _ => {}
    }
}

#[test]
fn diagnostics_keep_action_errors_visible_with_an_unrelated_event_filter() {
    let mut app = fixture();
    app.set_page(Page::Diagnostics);
    app.query = "unrelated event query".into();
    app.action_errors.push((1, "Runner confirmation timed out".into()));
    let ctx = app.backend.context().clone();
    let mut text = vec![];
    for _ in 0..4 {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 760.0))),
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        );
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
    }
    assert!(text.iter().any(|line| line.contains("Runner confirmation timed out")));
}

#[test]
fn log_filters_gui_factory_and_individual_runners() {
    let mut app = fixture();
    app.set_page(Page::Diagnostics);
    let runner = app.snapshot.as_ref().unwrap().runners[0].id;
    let other = RunnerId::new();
    app.action_errors.push((1, "GUI error fixture".into()));
    app.events = [
        FactoryEvent { sequence: 2, kind: "command.created".into(), aggregate_id: "scheduled-fixture".into(),
            created_unix_ms: 2, payload: json!({"runner_id": runner, "state": "pending"}) },
        FactoryEvent { sequence: 3, kind: "command.updated".into(), aggregate_id: "runner-fixture".into(),
            created_unix_ms: 3, payload: json!({"runner_id": runner, "state": "failed", "detail": "raw-private-fixture"}) },
        FactoryEvent { sequence: 4, kind: "command.updated".into(), aggregate_id: "other-fixture".into(),
            created_unix_ms: 4, payload: json!({"runner_id": other, "state": "succeeded"}) },
    ].into_iter().collect();
    use crate::views::LogSource;
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for (filter, expected) in [(None, [true; 4]),
            (Some(LogSource::Gui), [true, false, false, false]),
            (Some(LogSource::Factory), [false, true, false, false]),
            (Some(LogSource::Runner(runner)), [false, false, true, false])]
        {
            app.log_source = filter;
            let mut text = vec![];
            for _ in 0..3 {
                let frame = ctx.run(egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                }, |ctx| app.draw_shell(ctx));
                let area = ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new("test-log-area"))).unwrap();
                assert!(frame.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(rect) if rect.fill == egui::Color32::BLACK
                        && (rect.rect.min - area.min).length() <= 1.0
                        && (rect.rect.right() - area.right()).abs() <= 1.0)));
                text.clear();
                for shape in &frame.shapes { shape_text(&shape.shape, &mut text); }
            }
            for (needle, expected) in ["GUI error fixture", "scheduled-fixture", "runner-fixture", "other-fixture"].into_iter().zip(expected) {
                assert_eq!(text.iter().any(|line| line.contains(needle)), expected, "{needle}: {text:?}");
            }
            assert!(!text.iter().any(|line| line.contains("raw-private-fixture")));
        }
    }
}

#[test]
fn saved_runner_page_opens_infrastructure_instead() {
    assert_eq!(serde_json::from_value::<Page>(json!("Runners")).unwrap(), Page::Infrastructure);
}

#[test]
fn empty_project_lists_center_the_matching_icon_and_short_message_below_the_toolbar() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets.clear();
    snapshot.commands.clear();
    snapshot.questions.clear();
    let ctx = app.backend.context().clone();
    for (page, expected) in [
        (Page::Tasks, crate::tr!("Keine Aufgaben")),
        (Page::Sessions, "Keine Sessions"),
        (Page::Orchestrator, "Keine Orchestrator-Läufe"),
        (Page::Supervisor, "Keine Supervisor-Läufe"),
        (Page::Memorizer, "Keine Memorizer-Läufe"),
    ] {
        app.set_page(page);
        for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
            let draw = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let _ = ctx.run(draw(), |ctx| app.draw_shell(ctx));
            let output = ctx.run(draw(), |ctx| app.draw_shell(ctx));
            let mut text = Vec::new();
            for shape in &output.shapes {
                shape_text(&shape.shape, &mut text);
            }
            assert!(text.iter().any(|value| value == expected), "{page:?}: {text:?}");
            assert!(text.iter().any(|value| value == page.icon()), "{page:?}: {text:?}");
            let (bounds, state): (egui::Rect, egui::Rect) =
                ctx.data_mut(|d| d.get_temp(egui::Id::new("test-list-empty-state"))).unwrap();
            assert!(bounds.height() > 200.0);
            assert!((bounds.center() - state.center()).length() < 1.0, "{bounds:?} {state:?}");
        }
    }
}

#[test]
fn overview_menu_shows_activity_only_for_the_selected_project() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets[0].status = TicketState::ImplementationNeedsReply;
    let mut other = snapshot.projects[0].clone();
    other.id = ProjectId::new();
    app.settings.project = Some(other.id);
    app.settings.page = Page::Tasks;
    snapshot.projects.push(other);

    let ctx = app.backend.context().clone();
    let mut time = 0.5;
    let mut draw = |app: &mut App| {
        time += 0.03;
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            time: Some(time),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let row = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-project-navigation", Page::Overview)))).unwrap();
        let spinner = output.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else { return None };
            (text.galley.job.text == egui_phosphor::regular::GEAR_SIX
                && row.contains(text.pos)).then_some(text.angle)
        });
        (row, spinner)
    };
    let _ = draw(&mut app);
    let (idle_row, spinner) = draw(&mut app);
    assert!(spinner.is_none(), "Waiting for input is not active work");

    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    snapshot.tickets[0].status = TicketState::InProgress;
    let busy_project = snapshot.tickets[0].project_id;
    assert!(draw(&mut app).1.is_none(), "Work in another project must not show the spinner");
    app.set_project(Some(busy_project));
    let (busy_row, spinner) = draw(&mut app);
    assert!((busy_row.width() - idle_row.width()).abs() <= 2.0);
    let spinner = spinner.expect("Active work in the selected project must show the spinner");
    assert_ne!(draw(&mut app).1.unwrap(), spinner, "The spinner should animate");
    assert_eq!(app.settings.page, Page::Tasks);

    app.online = false;
    assert!(draw(&mut app).1.is_none(), "Cached work must not animate offline");
}

#[test]
fn sidebar_scrollbar_fills_panel_edges_without_moving_menu_content() {
    for scale in [1.0, 1.25, 1.5, 1.75] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        ctx.set_pixels_per_point(scale);
        for height in [360.0, 900.0] {
            let draw = |app: &mut App, time| ctx.run(egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO, egui::vec2(1360.0, height),
                )),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            // Settle zoom, scrollbar animation, and cached widget sizes.
            let _ = draw(&mut app, 0.0);
            let _ = draw(&mut app, 1.0);
            let output = draw(&mut app, 2.0);
            let rect = |key| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(key))).unwrap();
            let panel = rect("test-sidebar-panel");
            let viewport = rect("test-sidebar-viewport");
            assert!((panel.width() - 300.0).abs() < 1.0);
            assert!((viewport.left() - panel.left()).abs() < 1.0);
            let toggle = rect("test-sidebar-toggle");
            assert!(rect("test-global-header").contains_rect(toggle));
            assert!(viewport.top() >= toggle.bottom() - 1.0);
            assert!((viewport.bottom() - panel.bottom()).abs() < 1.0);
            let (selector, menu) = ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect)>(
                egui::Id::new("test-project-controls"))).unwrap();
            assert!((selector.left() - panel.left() - 18.0).abs() < 1.0);
            assert!((selector.height() - 44.0).abs() < 1.0);
            let scroll = ctx.style().spacing.scroll;
            let reserved = if height < 900.0 {
                scroll.bar_width + scroll.bar_inner_margin + scroll.bar_outer_margin
            } else { 0.0 };
            let selector_width = panel.width() - 36.0 - reserved
                - 44.0 - ctx.style().spacing.item_spacing.x;
            assert!((selector.width() - selector_width).abs() < 1.0,
                "Project selector width changed at {scale}×: {selector:?}");
            assert!((menu.width() - 44.0).abs() < 1.0);
            assert!((menu.center().y - selector.center().y).abs() < 1.0);
            if height < 900.0 {
                assert!(output.shapes.iter().any(|shape| matches!(&shape.shape,
                    egui::Shape::Rect(bar)
                    if (bar.rect.right() - panel.right()).abs() < 1.0
                        && (bar.rect.top() - viewport.top()).abs() < 1.0
                        && (bar.rect.bottom() - panel.bottom()).abs() < 1.0
                        && (bar.rect.width() - scroll.bar_width).abs() < 1.0
                        && shape.clip_rect.contains_rect(bar.rect)
                )), "Scrollbar must touch the top, right and bottom edges at {scale}×");
            }
        }
    }
}

#[test]
fn sidebar_settings_and_version_stay_bottom_left_or_scroll_after_the_menu() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let draw = |app: &mut App, height, events| ctx.run(egui::RawInput {
        time: Some({ let next = time.get() + 1.0 / 60.0; time.set(next); next }),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, height))),
        events,
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    let version = || rect(egui::Id::new("test-sidebar-version"));
    let settings = || rect(egui::Id::new(("test-icon-button", Page::Settings.title())));
    let viewport = || rect(egui::Id::new("test-sidebar-viewport"));
    let content_height = || ctx.data(|d| d.get_temp::<f32>(egui::Id::new("test-sidebar-content-height"))).unwrap();
    let last = || rect(egui::Id::new(("test-factory-navigation", Page::Diagnostics)));
    for scale in [1.0, 1.25, 1.5, 1.75] {
        ctx.set_pixels_per_point(scale);
        // egui rescales the input rectangle in the frame that applies the zoom.
        let _ = draw(&mut app, 900.0, vec![]);
        for height in [899.6, 900.0, 900.4] {
            let _ = draw(&mut app, height, vec![]);
            assert!(content_height() <= viewport().height(),
                "Unexpected sidebar overflow at {scale}× and {height} pt: {} > {}",
                content_height(), viewport().height());
        }
    }
    ctx.set_pixels_per_point(1.0);
    let _ = draw(&mut app, 900.0, vec![]);
    let output = draw(&mut app, 900.0, vec![]);
    assert!(version().top() > last().bottom());
    assert_eq!(settings().left(), last().left());
    assert!(settings().right() < version().left());
    assert!((settings().center().y - version().center().y).abs() < 1.0);
    assert!((viewport().bottom() - settings().bottom() - 18.0).abs() < 1.0, "{:?} {:?}", viewport(), settings());
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(
        egui::Id::new(("test-factory-navigation", Page::Settings)))).is_none());
    let mut text = Vec::new();
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(!text.iter().any(|value| value == Page::Settings.title()));
    assert!(text.iter().any(|value| value == Page::Settings.icon()));
    assert!((900.0 - viewport().bottom()).abs() < 1.0);
    assert!(output.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if version().contains(t.pos) && t.galley.job.text == concat!("YoloForge GUI ", env!("CARGO_PKG_VERSION")))));

    let _ = draw(&mut app, 360.0, vec![]);
    assert!(content_height() > viewport().height());
    assert!(version().bottom() > viewport().bottom());
    let relative_y = version().top() - last().bottom();
    let _ = draw(&mut app, 360.0, vec![
        egui::Event::PointerMoved(viewport().center()),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -1000.0),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    for _ in 0..30 { let _ = draw(&mut app, 360.0, vec![]); }
    assert!(viewport().contains_rect(version()));
    assert!(viewport().contains_rect(settings()));
    assert!((version().top() - last().bottom() - relative_y).abs() < 1.0);

    let pos = settings().center();
    let _ = draw(&mut app, 360.0, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
    app.dialog = None;

    let _ = draw(&mut app, 900.0, vec![]);
    let _ = draw(&mut app, 900.0, vec![]);
    let pos = version().center();
    let _ = draw(&mut app, 900.0, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    assert!(matches!(app.dialog, Some(Dialog::About)));
}

#[test]
fn project_menu_is_an_adjacent_icon_with_only_basic_actions() {
    let mut app = fixture();
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(128, 128).write_to(&mut png, image::ImageFormat::Png).unwrap();
    Arc::make_mut(app.snapshot.as_mut().unwrap()).projects[0].logo =
        Some(ProjectLogo::from_png(png.get_ref()).unwrap());
    let ctx = app.backend.context().clone();
    let size = egui::vec2(1360.0, 900.0);
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let (select, menu) = ctx
        .data_mut(|d| {
            d.get_temp::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"))
        })
        .unwrap();
    assert!(
        menu.left() >= select.right(),
        "{select:?} {menu:?}"
    );
    assert_eq!((menu.top(), menu.bottom()), (select.top(), select.bottom()));
    assert!(menu.width() < 50.0);
    let pos = menu.center();
    let _ = draw(
        &mut app,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    let mut output = draw(&mut app, vec![]);
    for _ in 0..2 {
        output = draw(&mut app, vec![]);
    }
    let mut text = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    for expected in [
        "Neues Projekt …",
        crate::tr!("Projekteinstellungen …"),
        "Intent-Verarbeitung pausieren",
        "Verbrauch …",
        "Projekt löschen …",
    ] {
        assert!(text.iter().any(|v| v == expected), "{expected}: {text:?}");
    }
    for removed in [
        "Projekt verwalten …",
        "Verwaltung …",
        "Letzter Serverabgleich",
        "Einrichtung / Runner / Harness …",
        "Wissen anzeigen",
        "Projekt editieren",
        "Erweiterte Projekteinstellungen",
    ] {
        assert!(!text.iter().any(|v| v.contains(removed)), "{removed}");
    }
    let rows = ctx
        .data_mut(|d| d.get_temp::<[egui::Rect; 5]>(egui::Id::new("test-project-menu-rows")))
        .unwrap();
    assert!(rows.windows(2).all(|pair| pair[0].top() < pair[1].top()));
    for row in rows {
        assert!(
            (row.width() - 310.0).abs() < 1.0,
            "Menu row too wide: {row:?}"
        );
    }
    let _ = draw(&mut app, vec![egui::Event::PointerMoved(rows[0].center())]);
    let hovered = draw(&mut app, vec![]);
    fn has_hover(shape: &egui::epaint::Shape, rect: egui::Rect) -> bool {
        match shape {
            egui::epaint::Shape::Rect(s) => {
                s.rect == rect && s.fill.r() >= 50 && s.fill.g() >= 60 && s.fill.b() >= 75
            }
            egui::epaint::Shape::Vec(shapes) => shapes.iter().any(|s| has_hover(s, rect)),
            _ => false,
        }
    }
    assert!(
        hovered.shapes.iter().any(|s| has_hover(&s.shape, rows[0])),
        "Menu hover must have a clearly contrasting full-width background"
    );
    let project = app.project().unwrap().id;
    let _ = draw(&mut app, click_events(rows[3].center()));
    assert!(matches!(&app.dialog, Some(Dialog::Read { title, path, .. })
        if title.starts_with("Verbrauch - ") && path == &format!("/v1/projects/{project}/usage")));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn intent_delete_dialog_fits_its_content_and_only_scrolls_on_overflow() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let ticket = app.snapshot.as_ref().unwrap().tickets[0].id;
    let active_help = crate::tr!("Intent „{}“ löschen? Die Factory fordert bei einem laufenden Intent einen Stopp an. Geteilte Arbeit, OpenCode-Verlauf und Dateien bleiben erhalten.", "Fehlgeschlagene Orchestrator-Läufe archivieren");
    let inactive_help = crate::tr!("Intent „{}“ löschen? Der OpenCode-Verlauf und Dateien bleiben erhalten.", "fehlgeschlagene Orchestrator-Läufe nach einiger Zeit ins Archiv verschie…");
    let long_help = inactive_help.repeat(10);
    let render = |app: &mut App, suffix: &str, help: &str, size: egui::Vec2, scrolls: bool| {
        let mut dialog = Dialog::form(crate::tr!("Intent löschen"), help, "DELETE",
            format!("/v1/tasks/{ticket}{suffix}"), json!(DeleteTask { request_id: RequestId::new() }));
        let Dialog::Form(form) = &dialog else { unreachable!() };
        let modal_id = egui::Id::new(("factory-form", form.id));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut modal = egui::Rect::NOTHING;
        for pass in 0..4 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            }, |ctx| { assert!(!dialog.show(ctx, app)); });
            modal = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
            let (body, did_scroll): (egui::Rect, bool) = ctx.data(|d|
                d.get_temp(modal_id.with("test-confirmation-body"))).unwrap();
            let button: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-task-delete-confirm"))).unwrap();
            let close: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-dialog-close-rect"))).unwrap();
            assert_eq!(did_scroll, scrolls, "{modal:?} {body:?}");
            assert!(modal.width() <= 490.0 && modal.contains_rect(button), "{modal:?} {button:?}");
            assert!(modal.contains_rect(close) && close.bottom() < body.top(), "{modal:?} {close:?} {body:?}");
            assert!((12.0..=44.0).contains(&(button.top() - body.bottom())), "{body:?} {button:?}");
            assert!((20.0..=36.0).contains(&(modal.bottom() - button.bottom())), "{modal:?} {button:?}");
            if !scrolls {
                assert!(modal.height() < if size.x > 500.0 { 265.0 } else { 300.0 }, "{suffix} pass {pass}: {modal:?} {body:?} {button:?}");
            }
        }
        assert!(screen.shrink(crate::design::DIALOG_OUTER_GAP - 2.0).contains_rect(modal), "{screen:?} {modal:?}");
        modal.height()
    };
    let desktop = egui::vec2(889.0, 1047.0);
    let small = egui::vec2(420.0, 360.0);
    for (suffix, help) in [("/intent", &active_help), ("/inactive", &inactive_help), ("", &inactive_help)] {
        let height = render(&mut app, suffix, help, desktop, false);
        let taller = render(&mut app, suffix, help, desktop + egui::vec2(0.0, 350.0), false);
        assert!((taller - height).abs() <= 1.0, "{height} vs {taller}");
        render(&mut app, suffix, help, small, false);
    }
    render(&mut app, "/inactive", &long_help, small, true);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn offline_intent_restart_is_only_in_the_session_header_menu() {
    use factory_protocol::desktop_reads::{IntentContext, IntentRow, CAPABILITY};
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(CAPABILITY.into());
    snapshot.runners[0].connection = ConnectionState::Unreachable;
    let ticket = snapshot.tickets[0].id;
    let mut row = IntentRow::from_ticket(&snapshot.tickets[0]);
    let revision = row.revision;
    let context = IntentContext {
        intent: row.clone(), runner_offline: true,
        commands: snapshot.commands.clone(), streams: snapshot.streams.clone(), questions: snapshot.questions.clone(),
        review_outcomes: Default::default(), integration: None, problem: None, next_before: None,
    };
    app.view_intent(ticket);
    let receive_context = |app: &mut App, context| {
        app.backend.emit_for_test(crate::backend::Event::IntentContext(ticket, Ok(context)));
        app.receive();
    };
    receive_context(&mut app, context.clone());
    assert_eq!(app.offline_restart_revisions.get(&ticket), Some(&revision));
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let label = crate::tr!("Auf anderem Runner neu starten …");
    let button = egui::Id::new("test-session-offline-restart");
    for _ in 0..3 {
        let text = draw(&mut app, vec![]);
        assert!(!text.iter().any(|line| line.contains(crate::tr!("Auf anderem Runner neu starten"))));
    }
    let more: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-session-more"))).unwrap();
    row.revision = Revision(revision.0 + 1);
    Arc::make_mut(app.snapshot.as_mut().unwrap()).tickets[0].revision = row.revision;
    draw(&mut app, click_events(more.center()));
    assert!(!draw(&mut app, vec![]).iter().any(|line| line == label));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(button)).is_none());

    let revision = row.revision;
    receive_context(&mut app, IntentContext { intent: row, ..context });
    draw(&mut app, vec![]);
    assert!(draw(&mut app, vec![]).iter().any(|line| line == label));
    let restart: egui::Rect = ctx.data(|d| d.get_temp(button)).unwrap();
    draw(&mut app, click_events(restart.center()));
    assert!(matches!(app.dialog, Some(Dialog::RestartOfflineIntent { ticket: id, revision: rev, .. })
        if id == ticket && rev == revision));
    assert!(app.settings.pending.is_empty(), "Opening the dialog must not request a restart");
}

#[test]
fn older_runs_are_loaded_only_from_the_session_header_menu() {
    for intent_session in [false, true] {
        let mut app = fixture();
        let snapshot = app.snapshot.as_ref().unwrap();
        let (project, root, ticket) = (snapshot.projects[0].id, snapshot.commands[0].id, snapshot.tickets[0].id);
        let mut tab = App::new_session_tab(project, root, "Integrator".into(), None);
        tab.intent = intent_session.then_some(ticket);
        tab.merger = !intent_session;
        app.tabs.push(tab);
        app.active_tab = 1;

        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))),
                events, ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let mut text = Vec::new();
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text.iter().any(|line| line == crate::tr!("Ältere Läufe laden"))
        };
        let item = || ctx.data(|d| d.get_temp::<(egui::Rect, bool)>(egui::Id::new("test-session-older-runs")));
        for _ in 0..3 { assert!(!draw(&mut app, vec![])); }
        let more: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::new("test-session-more"))).unwrap();
        draw(&mut app, click_events(more.center()));
        assert!(!draw(&mut app, vec![]));
        assert!(item().is_none());
        draw(&mut app, click_events(more.center()));

        app.session_context_next.insert(root, 10);
        if intent_session { app.intent_context_next.insert(ticket, 20); }
        assert!(!draw(&mut app, vec![]), "The action must not appear above the transcript");
        draw(&mut app, click_events(more.center()));
        draw(&mut app, vec![]);
        assert!(draw(&mut app, vec![]));
        let (rect, enabled) = item().unwrap();
        assert!(enabled);
        draw(&mut app, click_events(rect.center()));
        assert_eq!(app.intent_context_pending.contains(&ticket), intent_session);
        assert_eq!(app.session_context_loading.contains(&root), !intent_session);
        assert!(!draw(&mut app, vec![]), "Selecting the action must close the menu");

        draw(&mut app, click_events(more.center()));
        assert!(draw(&mut app, vec![]));
        assert!(!item().unwrap().1, "A second request must be disabled while loading");
    }
}

#[test]
fn offline_intent_restart_is_compact_and_requires_confirmation() {
    for size in [egui::vec2(420.0, 360.0), egui::vec2(1200.0, 900.0)] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        let ticket = TicketId::new();
        let revision = app.snapshot.as_ref().unwrap().tickets[0].revision;
        let id = egui::Id::new(("factory-offline-intent-restart", ticket));
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let mut dialog = Dialog::RestartOfflineIntent { ticket, revision, summary:
            "Der Runner ist offline. Die bisherige OpenCode-Session bleibt auf dem Original-Runner.".into() };
        let mut draw = |app: &mut App, events| {
            let mut closed = false;
            let _ = ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() },
                |ctx| closed = dialog.show(ctx, app));
            closed
        };
        for _ in 0..3 {
            assert!(!draw(&mut app, vec![]));
            let modal = ctx.memory(|m| m.area_rect(id)).unwrap();
            let (body, confirm): (egui::Rect, egui::Rect) = ctx.data(|d| (
                d.get_temp(id.with("test-restart-body")).unwrap(),
                d.get_temp(id.with("test-restart-confirm")).unwrap()));
            assert!(modal.width() <= 490.0 && modal.height() <= 260.0, "{modal:?}, {body:?}, {confirm:?}");
            assert!(modal.contains_rect(confirm) && (12.0..=44.0).contains(&(confirm.top() - body.bottom())),
                "{modal:?}, {body:?}, {confirm:?}");
            assert!((20.0..=36.0).contains(&(modal.bottom() - confirm.bottom())), "{modal:?}, {confirm:?}");
        }
        assert!(app.settings.pending.is_empty());
        let confirm: egui::Rect = ctx.data(|d| d.get_temp(id.with("test-restart-confirm")).unwrap());
        assert!(draw(&mut app, click_events(confirm.center())));
        assert_eq!(app.settings.pending[0].path, format!("/v1/tasks/{ticket}/restart-offline"));
        assert_eq!(app.settings.pending[0].body["expected_revision"], json!(revision));
    }
}

#[test]
fn confirmed_project_is_available_in_the_dropdown_without_a_snapshot_refresh() {
    let mut app = fixture();
    let selected = app.settings.project;
    let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
    project.id = ProjectId::new();
    project.name = "Neu angelegtes Projekt".into();
    let request = app.write("Neues Projekt", "POST", "/v1/projects".into(), json!({
        "request_id": RequestId::new(), "name": project.name,
        "repository": "factory:managed", "base_branch": "main",
    }));
    assert!(!app.available_projects().iter().any(|p| p.id == project.id));
    for _ in 0..2 {
        app.backend.emit_for_test(crate::backend::Event::Request(request, Ok(json!(project))));
        app.receive();
        assert_eq!(app.available_projects().iter().filter(|p| p.id == project.id).count(), 1);
        assert_eq!(app.settings.project, selected);
    }
}

#[test]
fn project_delete_dialog_keeps_its_action_close_to_the_content() {
    let mut app = fixture();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.clear();
    let project = app.project().unwrap().clone();
    let mut dialog = Dialog::form(
        "Projekt löschen",
        "Zum Bestätigen den vollständigen Projektnamen eingeben.",
        "DELETE",
        format!("/v1/projects/{}", project.id),
        json!(DeleteProject {
            request_id: RequestId::new(),
            expected_revision: project.revision,
            confirm_name: String::new(),
        }),
    );
    let Dialog::Form(form) = &dialog else { unreachable!() };
    let modal_id = egui::Id::new(("factory-form", form.id));
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, size: egui::Vec2| {
        for _ in 0..4 {
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            }, |ctx| { assert!(!dialog.show(ctx, app)); });
        }
        let (body, content): (egui::Rect, egui::Vec2) = ctx.data_mut(|data|
            data.get_temp(modal_id.with("test-body-scroll"))).unwrap();
        let (button, enabled): (egui::Rect, bool) = ctx.data_mut(|data|
            data.get_temp(egui::Id::new("test-project-delete-button"))).unwrap();
        let modal = ctx.memory(|memory| memory.area_rect(modal_id)).unwrap();
        // egui reports the pre-shrink scroll rectangle, so use the visible content height.
        let body_end = body.top() + content.y.min(body.height());
        assert!((12.0..=40.0).contains(&(button.top() - body_end)), "{body:?} {content:?} {button:?}");
        assert!((0.0..=36.0).contains(&(modal.bottom() - button.bottom())), "{modal:?} {button:?}");
        assert!(modal.top() >= 0.0 && modal.bottom() <= size.y);
        (body, content, modal, enabled)
    };

    let (body, content, modal, enabled) = render(&mut dialog, &mut app, egui::vec2(1100.0, 900.0));
    assert!(!enabled);
    assert!(modal.height() < 300.0);
    assert!(content.y <= body.height() + 1.0);

    let Dialog::Form(form) = &mut dialog else { unreachable!() };
    form.body["confirm_name"] = json!(project.name);
    form.help = "Zum Bestätigen den vollständigen Projektnamen eingeben.\n".repeat(20);
    let (body, content, _, enabled) = render(&mut dialog, &mut app, egui::vec2(450.0, 320.0));
    assert!(enabled);
    assert!(content.y > body.height());
}

#[test]
fn orchestrator_settings_live_in_project_settings_not_above_the_list() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    app.set_page(Page::Orchestrator);
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let mut output = None;
        for _ in 0..4 {
            output = Some(ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| app.draw_shell(ctx),
            ));
        }
        let mut text = vec![];
        for shape in &output.unwrap().shapes {
            shape_text(&shape.shape, &mut text);
        }
        for removed in [
            "Verteilung konfigurieren", "Sessionlimit ändern", "Supervisor-Konfiguration",
            "Supervisorhistorie", "erreichbare Orchestrator-Instanzen",
            "Aktuell kein Modellauftrag in Bearbeitung",
        ] {
            assert!(!text.iter().any(|t| t.contains(removed)), "{removed}");
        }
        assert!(text.iter().any(|t| t == "Aktiv (0)"));
        assert!(text.iter().any(|t| t == "Verlauf (0)"));

        let mut dialog = Dialog::project_settings(project);
        for (section, method, suffix) in [
            (ProjectSection::Limits, "POST", "session-limit"),
            (ProjectSection::Supervisor, "GET", "supervisor"),
        ] {
            assert!(ProjectSection::ALL.contains(&section));
            if let Dialog::ProjectSettings(settings) = &mut dialog {
                settings.selected = section;
            }
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| { dialog.show(ctx, &mut app); },
            );
            if let Dialog::ProjectSettings(settings) = &dialog {
                let pane = settings.panes[&section].last().unwrap();
                let expected = format!("/v1/projects/{project}/{suffix}");
                match pane {
                    Dialog::Form(form) => {
                        assert_eq!(form.path, expected);
                        assert_eq!(form.method, method);
                        assert_eq!(form.body["expected_revision"], 1);
                    }
                    Dialog::Read { path, .. } => {
                        assert_eq!(method, "GET");
                        assert_eq!(path, &expected);
                    }
                    _ => panic!("Unexpected settings pane"),
                }
            } else {
                panic!("Project settings must stay open");
            }
        }
    }
    assert!(app.settings.pending.is_empty(), "Navigation must not submit settings");
}

#[test]
fn queued_intent_list_keeps_routing_metadata_out_of_the_row() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands.clear();
    snapshot.streams.clear();
    snapshot.questions.clear();
    let ticket = &mut snapshot.tickets[0];
    ticket.execution_command = None;
    ticket.status = TicketState::Ready;
    ticket.routing_note = "Wartet auf verfügbaren Runner mit den freigegebenen MCPs".into();
    app.set_page(Page::Tasks);
    app.task_filter = 0;
    let ctx = app.backend.context().clone();
    for _ in 0..4 {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(!text.iter().any(|line| line.contains("freigegebenen MCPs")));
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn queued_intent_explains_an_unavailable_assigned_runner_even_with_another_online() {
    let app = fixture();
    let mut s = (**app.snapshot.as_ref().unwrap()).clone();
    let mut ticket = s.tickets[0].clone();
    ticket.status = TicketState::WaitingRunner;
    ticket.execution_command = None;
    s.commands.clear();
    ticket.routing_note = "Wartet auf verfügbaren Runner mit den freigegebenen MCPs".into();
    assert_eq!(task_routing_level(&ticket.routing_note), TaskHistoryLevel::Warning);
    s.scheduler_policies = vec![SchedulerPolicy {
        project_id: ticket.project_id, revision: Revision(1), enabled: true,
        runner_ids: vec![RunnerId::new()], max_parallel: 6,
    }];
    assert_eq!(task_status(&s, &ticket), TicketState::WaitingRunner.label_de());
    assert_eq!(crate::views::status_color(task_status(&s, &ticket)), crate::app::AMBER);
    s.tickets[0] = ticket.clone();
    assert!(crate::views::project_navigation_badges(&s, ticket.project_id, Page::Tasks).0.is_empty());
    assert_eq!(task_runner_blocker(&s, &ticket),
        Some(crate::tr!("Kein zugeordneter Runner ist online. Prüfe die Runner-Zuordnung im Projekt.")));
    s.scheduler_policies[0].runner_ids = vec![s.runners[0].id];
    assert_eq!(task_runner_blocker(&s, &ticket),
        Some(crate::tr!("Kein zugeordneter Runner ist für die ausgewählten MCPs bereit.")));
}

#[test]
fn project_limits_only_expose_one_value_and_save_with_the_revision_internally() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    app.online = true;
    let project = app.project().unwrap().id;
    let mut dialog = Dialog::project_settings(project);
    let Dialog::ProjectSettings(settings) = &mut dialog else { unreachable!() };
    settings.selected = ProjectSection::Limits;
    let ctx = app.backend.context().clone();
    let mut draw = |events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(950.0, 650.0))),
        events, ..Default::default()
    }, |ctx| { dialog.show(ctx, &mut app); });
    let click = |id| {
        let rect: egui::Rect = ctx.data_mut(|d| d.get_temp(id)).unwrap();
        click_events(rect.center())
    };
    let _ = draw(vec![]);
    let _ = draw(vec![]);
    let output = draw(vec![]);
    let mut text = Vec::new();
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert_eq!(text.iter().filter(|t| *t == crate::tr!("Gleichzeitig arbeitende Factory-Sessions")).count(), 1);
    assert_eq!(text.iter().filter(|t| *t == "Limits").count(), 2, "{text:?}");
    for forbidden in ["Serverrevision", "Anfragedaten", "Request-ID", "Startbudget", "Verteilung", "Sessionlimit",
        "Tokenbudget", "Nutzung und Kosten", "Projektwissen", "Wissenskontext", "Wissen hinzufügen"] {
        assert!(!text.iter().any(|t| t.contains(forbidden)), "{text:?}");
    }
    assert!(text.iter().any(|t| t == "2"), "{text:?}");
    let picker = egui::Id::new("test-project-limit-picker");
    let picker_rect: egui::Rect = ctx.data_mut(|d| d.get_temp(picker)).unwrap();
    assert!(picker_rect.width() > 300.0, "{picker_rect:?}");
    let _ = draw(click(picker));
    for _ in 0..3 {
        let _ = draw(vec![]);
    }
    let _ = draw(click(egui::Id::new(("test-project-limit-option", 3_u64))));
    let _ = draw(vec![]);
    let _ = draw(click(egui::Id::new("test-settings-save")));
    assert_eq!(app.settings.pending.len(), 1);
    let request = &app.settings.pending[0];
    assert_eq!(request.path, format!("/v1/projects/{project}/session-limit"));
    assert_eq!(request.body["max_sessions"], 3);
    assert_eq!(request.body["expected_revision"], 1);
}

#[test]
fn project_settings_keep_general_and_limit_drafts_without_runner_mapping() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let project = app.settings.project.unwrap();
    let title = crate::tr!("Projekteinstellungen - {}", app.project().unwrap().name);
    let mut dialog = Dialog::project_settings(project);
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for section in [ProjectSection::General, ProjectSection::Limits] {
            if let Dialog::ProjectSettings(settings) = &mut dialog {
                settings.selected = section;
            }
            for frame in 0..5 {
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        dialog.show(ctx, &mut app);
                    },
                );
                let mut text = Vec::new();
                for shape in &output.shapes {
                    shape_text(&shape.shape, &mut text);
                }
                if frame == 4 {
                    assert!(text.contains(&title), "{text:?}");
                    assert!(!text.iter().any(|label| label == crate::tr!("Runner-Zuordnung")), "{text:?}");
                    // In Allgemein the existing name is still painted inside its text field.
                    let name_count = text.iter().filter(|item| *item == &app.project().unwrap().name).count();
                    assert!(name_count <= usize::from(section == ProjectSection::General), "{text:?}");
                    assert!(!text.iter().any(|item| item == "Einrichtung" || item == "Modell und Ausführung"));
                }
            }
            let rect = ctx
                .memory(|m| m.area_rect(egui::Id::new(("factory-project-settings", Some(project)))))
                .unwrap();
            assert!(
                rect.left() >= 30.0
                    && rect.top() >= 30.0
                    && rect.right() <= size.x - 30.0
                    && rect.bottom() <= size.y - 30.0,
                "{size:?}: {rect:?} {:?}",
                ctx.data_mut(
                    |data| data.get_temp::<(f32, egui::Rect, egui::Rect)>(egui::Id::new(
                        "test-settings-geometry"
                    ))
                )
            );
            if let Dialog::ProjectSettings(settings) = &mut dialog {
                if let Dialog::Form(form) = settings
                    .panes
                    .get_mut(&section)
                    .unwrap()
                    .last_mut()
                    .unwrap()
                {
                    match section {
                        ProjectSection::General => form.body["name"] = json!("Mein Projekt"),
                        _ => form.body["max_sessions"] = json!(3),
                    }
                }
            }
        }
    }
    dialog.persist_drafts(&mut app);
    assert!(app
        .settings
        .form_drafts
        .iter()
        .any(|d| d.path == format!("/v1/projects/{project}/session-limit") && d.body["max_sessions"] == 3));
    assert!(app
        .settings
        .form_drafts
        .iter()
        .any(|d| d.path == format!("/v1/projects/{project}") && d.body["name"] == "Mein Projekt" && d.body.get("runner_mapping").is_none()));
    assert!(!app.settings.form_drafts.iter().any(|d| d.path == format!("/v1/projects/{project}")
        && d.body.get("runner_mapping").is_some()));
    let mut restored = Dialog::project_settings(project);
    if let Dialog::ProjectSettings(settings) = &mut restored {
        settings.selected = ProjectSection::Limits;
    }
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        restored.show(ctx, &mut app);
    });
    if let Dialog::ProjectSettings(settings) = restored {
        if let Dialog::Form(form) = settings.panes[&ProjectSection::Limits].last().unwrap() {
            assert_eq!(form.body["max_sessions"], 3);
        }
    }
    assert!(app.settings.pending.is_empty());
}

#[test]
fn internet_globe_marks_public_or_tunnel_connections_in_details_but_not_overview() {
    let mut app = fixture();
    app.settings.page = Page::Overview;
    app.server = "http://127.0.0.1:17432".into();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::ConnectionInfo;
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        ..Default::default()
    };
    for (peer, tunnel, online, expected) in [
        (Some("8.8.8.8"), None, true, true),
        (Some("2001:4860::8844"), None, true, true),
        (Some("::ffff:192.168.1.1"), None, true, false),
        (Some("100.64.0.1"), None, true, false),
        (Some("127.0.0.1"), None, true, false),
        (Some("127.0.0.1"), Some("http://127.0.0.1:17432"), true, true),
        (Some("127.0.0.1"), Some("http://127.0.0.1:17433"), true, false),
        (Some("127.0.0.1"), Some("http://127.0.0.1:17432"), false, false),
        (Some("8.8.8.8"), None, false, false),
        (None, None, true, false),
    ] {
        app.server_peer = peer.map(|ip| ip.parse().unwrap());
        app.internet_tunnel_endpoint = tunnel.map(str::to_owned);
        app.online = online;
        let overview = ctx.run(input(), |ctx| app.draw_shell(ctx));
        let mut details = egui::FullOutput::default();
        for _ in 0..3 {
            details = ctx.run(input(), |ctx| { dialog.show(ctx, &mut app); });
        }
        for (output, expected) in [(overview, false), (details, expected)] {
            let mut text = vec![];
            for shape in &output.shapes {
                shape_text(&shape.shape, &mut text);
            }
            assert_eq!(
                text.iter().any(|v| v == crate::connection_info::INTERNET_ICON),
                expected, "{peer:?}, {tunnel:?}, online={online}",
            );
        }
    }
}

#[test]
fn disconnected_connection_overview_uses_only_onboarding_tiles() {
    let mut app = fixture();
    app.online = false;
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::ConnectionInfo;
    for _ in 0..3 {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        );
    }
    let output = ctx.run(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1360.0, 900.0),
            )),
            ..Default::default()
        },
        |ctx| {
            dialog.show(ctx, &mut app);
        },
    );
    let mut text = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    for expected in [
        "Willkommen bei YoloForge",
        "Lokale Factory starten",
        "Mit laufender Factory verbinden",
    ] {
        assert!(text.iter().any(|v| v == expected), "{expected}: {text:?}");
    }
    assert!(!text.iter().any(|v| v.contains("OpenCode") || v.contains("Präsenz")));
    assert!(!text.iter().any(|v| v == "Verbinden…" || v == "Lokale Factory" || v == "Dieser Desktop"));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn factory_settings_sections_have_equal_width_and_do_not_submit_requests() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    app.set_page(Page::Settings);
    app.factory_settings = Some(crate::project_settings::ProjectSettings::factory());
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        for section in ProjectSection::FACTORY {
            if let Some(settings) = &mut app.factory_settings {
                settings.selected = section;
                assert!(settings.project.is_none());
            }
            for _ in 0..4 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        app.draw_shell(ctx);
                        if let Some(mut dialog) = app.dialog.take() {
                            if !dialog.show(ctx, &mut app) {
                                app.dialog = Some(dialog);
                            }
                        }
                    },
                );
            }
            assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
            let (_, nav, pane) = ctx
                .data_mut(|d| {
                    d.get_temp::<(f32, egui::Rect, egui::Rect)>(egui::Id::new(
                        "test-settings-geometry",
                    ))
                })
                .unwrap();
            assert!(nav.left() >= 32.0 && pane.left() > nav.right());
            assert!(pane.right() <= size.x, "{section:?}: {nav:?} {pane:?}");
            let rows: Vec<egui::Rect> = ProjectSection::FACTORY
                .iter()
                .map(|s| {
                    ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-project-section", s.title()))))
                        .unwrap()
                })
                .collect();
            for row in &rows {
                assert!((row.width() - rows[0].width()).abs() < 1.0);
                assert_eq!(row.height(), crate::design::LIST_ROW_HEIGHT);
            }
            assert!(app.settings.pending.is_empty());
        }
    }
}

#[test]
fn managed_factory_offers_setup_upfront_and_retains_new_task_model_override() {
    use factory_protocol::models::ModelSelection;
    let mut app = fixture();
    crate::model_settings::seed(&mut app, false);
    app.new_task();
    assert!(matches!(app.dialog, Some(Dialog::ModelSetupRequired)));
    assert!(app.factory_settings.is_none());
    assert!(app.settings.pending.is_empty());
    crate::model_settings::seed(&mut app, true);
    app.new_task();
    let Some(Dialog::Task(mut task)) = app.dialog.take() else { panic!("expected task"); };
    assert!(task.draft.implementer.is_none(), "new tasks inherit Default");
    let model = ModelSelection { access_id: "factory-test".into(), model_id: "demo".into() };
    task.draft.implementer = Some(model.clone());
    task.persist(&mut app);
    app.new_task();
    let Some(Dialog::Task(task)) = &app.dialog else { panic!("expected restored task"); };
    assert_eq!(task.draft.implementer, Some(model));
}

#[test]
fn empty_factory_has_one_primary_project_action_and_disables_all_project_navigation() {
    for default_model in [true, false] {
        let mut app = fixture();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).projects.clear();
        app.settings.project = None;
        app.settings.cached_projects.clear();
        app.access = Some(AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
        crate::model_settings::seed(&mut app, default_model);
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let _ = render(&mut app, vec![]);
        let output = render(&mut app, vec![]);
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|text| text == "Noch kein Projekt angelegt"));
        assert_eq!(text.iter().filter(|text| text.as_str() == "Projekt anlegen").count(), 1);
        assert!(!text.iter().any(|text| text == "Projekt auswählen" || text == "Projekt anlegen …"));
        assert!(ctx.data_mut(|data| data.get_temp::<(egui::Rect, egui::Rect)>(
            egui::Id::new("test-project-controls"))).is_none());
        for page in [Page::Sessions, Page::Tasks, Page::Overview, Page::Releases, Page::ProjectActivity, Page::Synchronization] {
            let enabled = ctx.data_mut(|data| data.get_temp::<bool>(
                egui::Id::new(("test-project-navigation-enabled", page)))).unwrap();
            assert!(!enabled, "{page:?}");
            let row: egui::Rect = ctx.data_mut(|data| data.get_temp(
                egui::Id::new(("test-project-navigation", page)))).unwrap();
            let before = app.page();
            let _ = render(&mut app, click_events(row.center()));
            assert_eq!(app.page(), before);
        }
        let (create, enabled): (egui::Rect, bool) = ctx.data_mut(|data| data.get_temp(
            egui::Id::new("test-create-first-project"))).unwrap();
        assert!(enabled);
        let _ = render(&mut app, click_events(create.center()));
        if default_model {
            assert!(matches!(app.dialog, Some(Dialog::Form(ref form)) if form.path == "/v1/projects"));
        } else {
            assert!(matches!(app.dialog, Some(Dialog::ModelSetupRequired)));
        }
    }
}

#[test]
fn connection_without_default_starts_the_provider_wizard_without_opening_settings() {
    let mut app = fixture();
    app.online = true;
    app.access = Some(AccessView { role: DeviceRole::Admin, device_id: None, runner_id: None });
    crate::model_settings::seed(&mut app, false);
    crate::model_settings::tick(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::ModelSetupRequired)));
    let ctx = app.backend.context().clone();
    let mut dialog = app.dialog.take().unwrap();
    let draw = |app: &mut App, dialog: &mut Dialog, events| {
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 1050.0))),
            events,
            ..Default::default()
        }, |ctx| { dialog.show(ctx, app); })
    };
    let _ = draw(&mut app, &mut dialog, vec![]);
    let mut text = vec![];
    for shape in draw(&mut app, &mut dialog, vec![]).shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert!(text.iter().any(|s| s == "Schritt 1: Modellprovider hinzufügen"));
    assert!(!text.iter().any(|s| s == "Später" || s == "Zu den Model Providern"));
    assert!(app.factory_settings.is_none());
    let (button, enabled): (egui::Rect, bool) = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-model-setup-next"))).unwrap();
    assert!(enabled);
    let modal: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-model-setup-rect"))).unwrap();
    assert!(modal.height() < 440.0, "{modal:?}");
    assert!(modal.bottom() - button.bottom() < 40.0, "{modal:?} {button:?}");
    let pos = button.center();
    let _ = draw(&mut app, &mut dialog, vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
    ]);
    assert!(app.factory_settings.is_none());
    assert_ne!(app.page(), Page::Settings);
    assert!(ctx.memory(|memory| memory.area_rect(egui::Id::new("name-model-access"))).is_some());
    crate::model_settings::tick(&mut app);
    assert!(app.dialog.is_none(), "don't repeat the reminder for the same connection");
}

#[test]
fn project_pause_submits_directly_and_waits_for_confirmed_state() {
    let mut app = fixture();
    app.online = true;
    let mut project = app.project().unwrap().clone();
    app.toggle_project_pause(&project);
    app.toggle_project_pause(&project);
    assert!(app.dialog.is_none());
    assert_eq!(app.settings.pending.len(), 1);
    let request = &app.settings.pending[0];
    assert_eq!(request.path, format!("/v1/projects/{}/pause", project.id));
    assert_eq!(request.body["paused"], true);
    assert!(!app.project().unwrap().paused);
    let id = request.id;
    project.paused = true;
    project.revision.0 += 1;
    app.backend.emit_for_test(crate::backend::Event::Request(id, Ok(json!(project))));
    app.receive();
    assert!(app.project().unwrap().paused);
    assert!(app.settings.pending.is_empty());
    app.toggle_project_pause(&project);
    assert_eq!(app.settings.pending[0].body["paused"], false);
    assert!(app.dialog.is_none());
}

#[test]
fn devices_show_only_active_accesses_and_revoke_without_raw_management_forms() {
    use crate::project_settings::{ProjectSection, ProjectSettings};
    let mut app = fixture();
    app.online = true;
    let desktop = Device {
        id: DeviceId::new(), name: "Mein Desktop".into(), role: DeviceRole::Admin,
        runner_id: None, revoked: false, created_unix_ms: 1,
    };
    let mut runner = Device {
        id: DeviceId::new(), name: "Lokaler Test-Runner".into(), role: DeviceRole::Runner,
        runner_id: Some(RunnerId::new()), revoked: false, created_unix_ms: 2,
    };
    let old = Device {
        id: DeviceId::new(), name: "Bereits entfernter Zugang".into(), role: DeviceRole::Operator,
        runner_id: None, revoked: true, created_unix_ms: 0,
    };
    app.access = Some(AccessView { role: DeviceRole::Admin, device_id: Some(desktop.id), runner_id: None });
    let read = 900;
    app.responses.insert(read, Ok(json!([desktop, runner, old])));
    let mut settings = ProjectSettings::factory();
    settings.selected = ProjectSection::Devices;
    settings.panes.insert(ProjectSection::Devices, vec![Dialog::Read {
        title: "Geräte und Zugänge".into(), request: read, path: "/v1/devices".into(),
    }]);
    app.factory_settings = Some(settings);
    let mut dialog = Dialog::FactorySettings;
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
        events, ..Default::default()
    }, |ctx| { assert!(!dialog.show(ctx, app)); });
    for _ in 0..3 { let _ = render(&mut dialog, &mut app, vec![]); }
    let output = render(&mut dialog, &mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|t| t == "Mein Desktop"));
    assert!(text.iter().any(|t| t == "Dieser Desktop"));
    assert!(text.iter().any(|t| t == "Lokaler Test-Runner"));
    assert_eq!(text.iter().filter(|t| t.as_str() == ProjectSection::Devices.title()).count(), 2,
        "Devices needs both a sidebar entry and a heading above its list");
    assert!(!text.iter().any(|t| t.contains("Bereits entfernter Zugang") || t.contains(&runner.id.to_string()) || t == "Exportieren …"));
    app.access.as_mut().unwrap().device_id = None;
    let mut shared_access_text = vec![];
    for shape in render(&mut dialog, &mut app, vec![]).shapes {
        shape_text(&shape.shape, &mut shared_access_text);
    }
    assert!(!shared_access_text.iter().any(|t| [
        crate::tr!("Vollständige Daten"), crate::tr!("Aktualisieren"),
        crate::tr!("Dieser Desktop: gemeinsamer Factory-Zugang, nicht einzeln widerrufbar."),
    ].contains(&t.as_str())));
    app.access.as_mut().unwrap().device_id = Some(desktop.id);
    let revoke: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-device-revoke", runner.id)))).unwrap();
    let click = |dialog: &mut Dialog, app: &mut App, pos| {
        let _ = render(dialog, app, vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE },
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE },
        ]);
        render(dialog, app, vec![])
    };
    let output = click(&mut dialog, &mut app, revoke.center());
    assert!(app.settings.pending.is_empty(), "Revocation requires explicit confirmation");
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|t| t.contains("Vollständige Anfragedaten") || t == "null"));
    let confirm: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new("test-device-revoke-confirm"))).unwrap();
    let _ = click(&mut dialog, &mut app, confirm.center());
    assert_eq!(app.settings.pending.len(), 1);
    let request = app.settings.pending[0].clone();
    assert_eq!(request.path, format!("/v1/devices/{}/revoke", runner.id));
    runner.revoked = true;
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(runner))));
    app.receive();
    for _ in 0..3 { let _ = render(&mut dialog, &mut app, vec![]); }
    let output = render(&mut dialog, &mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|t| t == "Lokaler Test-Runner"));
    assert!(text.iter().any(|t| t == "Mein Desktop"));
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.notices.last().unwrap().0, "Gerätezugang widerrufen.");
}

#[test]
fn project_delete_only_asks_for_name_and_closes_with_a_toast_after_confirmation() {
    let mut app = fixture();
    std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap()).commands.clear();
    let mut project = app.snapshot.as_ref().unwrap().projects[0].clone();
    let mut dialog = Dialog::form(
        crate::tr!("Projekt löschen"), "Projekt entfernen.", "DELETE",
        format!("/v1/projects/{}", project.id),
        json!(DeleteProject { request_id: RequestId::new(), expected_revision: project.revision, confirm_name: String::new() }),
    );
    let ctx = app.backend.context().clone();
    let render = |dialog: &mut Dialog, app: &mut App, events| {
        let mut closed = false;
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
            events, ..Default::default()
        }, |ctx| { closed = dialog.show(ctx, app); });
        (output, closed)
    };
    for _ in 0..3 { let _ = render(&mut dialog, &mut app, vec![]); }
    let (output, closed) = render(&mut dialog, &mut app, vec![]);
    assert!(!closed);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|text| text == crate::tr!("Projektname zur Bestätigung")));
    assert!(!text.iter().any(|text| text.contains("Serverrevision") || text.contains("Anfragedaten") || text == crate::tr!("Schließen")));
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm"))).unwrap();
    let right: f32 = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-right"))).unwrap();
    assert!((button.right() - right).abs() < 1.0, "Delete action must align with the content's right edge");
    let _ = render(&mut dialog, &mut app, click_events(button.center()));
    assert!(app.settings.pending.is_empty(), "The full project name is required");
    let Dialog::Form(form) = &mut dialog else { unreachable!() };
    form.body["confirm_name"] = json!(project.name);
    let _ = render(&mut dialog, &mut app, vec![]);
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm"))).unwrap();
    let (_, closed) = render(&mut dialog, &mut app, click_events(button.center()));
    assert!(!closed, "Do not close before the server confirms deletion");
    let request = app.settings.pending.last().unwrap().clone();
    assert_eq!(request.body["expected_revision"], json!(project.revision));
    assert_eq!(request.body["confirm_name"], json!(project.name));
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Err(crate::backend::Failure {
        message: "HTTP technical diagnostic".into(), uncertain: false,
    })));
    app.receive();
    let (output, closed) = render(&mut dialog, &mut app, vec![]);
    assert!(!closed, "A rejected deletion must keep the confirmation draft");
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(!text.iter().any(|text| text.contains("HTTP technical diagnostic")));
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Projekt konnte nicht gelöscht werden. Bitte den aktuellen Projektstand prüfen."));
    let Dialog::Form(form) = &dialog else { unreachable!() };
    assert_eq!(form.body["confirm_name"], json!(project.name));
    let button: egui::Rect = ctx.data_mut(|data| data.get_temp(egui::Id::new("test-project-delete-confirm"))).unwrap();
    let _ = render(&mut dialog, &mut app, click_events(button.center()));
    let retry = app.settings.pending.last().unwrap().clone();
    assert_ne!(retry.body["request_id"], request.body["request_id"]);
    project.deleted = true;
    project.revision.0 += 1;
    app.backend.emit_for_test(crate::backend::Event::Request(retry.id, Ok(json!(project))));
    app.receive();
    assert!(render(&mut dialog, &mut app, vec![]).1);
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Projekt gelöscht."));
    assert!(app.settings.pending.is_empty());
    assert!(!app.snapshot.as_ref().unwrap().projects.iter().any(|current| current.id == project.id));
}

#[test]
fn settings_menu_and_copy_use_normal_body_size_and_sidebar_hover_style() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                app.draw_shell(ctx);
                if let Some(mut dialog) = app.dialog.take() {
                    if !dialog.show(ctx, app) { app.dialog = Some(dialog); }
                }
            },
        )
    };
    for _ in 0..4 {
        let _ = draw(&mut app, vec![]);
    }
    let title = crate::tr!("Factory-Einstellungen");
    let count_title = |output: &egui::FullOutput| {
        let mut text = vec![];
        for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
        text.iter().filter(|label| label.as_str() == title).count()
    };
    let background_titles = count_title(&draw(&mut app, vec![]));
    assert_eq!(background_titles, 0, "The shell uses an icon-only Settings button");
    app.set_page(Page::Settings);
    for _ in 0..4 { let _ = draw(&mut app, vec![]); }
    let row = ctx
        .data_mut(|d| {
            d.get_temp::<egui::Rect>(egui::Id::new((
                "test-project-section",
                ProjectSection::Devices.title(),
            )))
        })
        .unwrap();
    let _ = draw(&mut app, vec![egui::Event::PointerMoved(row.center())]);
    let output = draw(&mut app, vec![]);
    fn collect(
        shape: &egui::epaint::Shape,
        fonts: &mut Vec<f32>,
        hover: &mut bool,
        row: egui::Rect,
    ) {
        match shape {
            egui::epaint::Shape::Text(t)
                if (t.pos.x < row.right()
                    && ProjectSection::FACTORY
                        .iter()
                        .any(|s| s.title() == t.galley.job.text))
                    =>
            {
                fonts.extend(t.galley.job.sections.iter().map(|s| s.format.font_id.size));
            }
            egui::epaint::Shape::Rect(r)
                if r.rect == row && r.fill.r() >= 50 && r.fill.g() >= 60 && r.fill.b() >= 75 =>
            {
                *hover = true
            }
            egui::epaint::Shape::Vec(shapes) => {
                for s in shapes {
                    collect(s, fonts, hover, row);
                }
            }
            _ => {}
        }
    }
    let mut fonts = vec![];
    let mut hover = false;
    for shape in &output.shapes {
        collect(&shape.shape, &mut fonts, &mut hover, row);
    }
    assert!(fonts.len() >= ProjectSection::FACTORY.len());
    assert!(fonts.iter().all(|size| *size == 16.0), "{fonts:?}");
    let mut text = vec![];
    for shape in &output.shapes {
        shape_text(&shape.shape, &mut text);
    }
    assert_eq!(
        text.iter().filter(|t| t.as_str() == ProjectSection::Devices.title()).count(),
        1,
        "Section name belongs in the sidebar only"
    );
    // The Settings title belongs only to the dialog's shared header.
    let modal = ctx.memory(|m| m.area_rect(egui::Id::new("factory-settings-dialog"))).unwrap();
    assert_eq!(
        output.shapes.iter().filter(|shape| matches!(&shape.shape,
            egui::Shape::Text(t) if modal.contains(t.pos) && t.galley.job.text == crate::tr!("Factory-Einstellungen")))
            .count(),
        1,
        "Settings dialog needs one shared header"
    );
    assert!(
        hover,
        "Settings must retain the sidebar hover color through the modal fade-in"
    );
}

#[test]
fn sidebar_settings_open_a_trimmed_dialog_and_keep_navigation_when_reopened() {
    use crate::project_settings::ProjectSection;
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1360.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                app.draw_shell(ctx);
                if let Some(mut dialog) = app.dialog.take() {
                    if !dialog.show(ctx, app) { app.dialog = Some(dialog); }
                }
            },
        )
    };
    for _ in 0..3 {
        let _ = draw(&mut app, vec![]);
    }
    let nav = |page| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-factory-navigation", page)))).unwrap();
    let row = ctx.data(|d| d.get_temp::<egui::Rect>(
        egui::Id::new(("test-icon-button", Page::Settings.title())))).unwrap();
    let infrastructure = nav(Page::Infrastructure);
    assert!(infrastructure.bottom() < nav(Page::Diagnostics).top());
    assert!(nav(Page::Diagnostics).bottom() < row.top());
    assert_eq!(row.left(), infrastructure.left());
    assert_eq!(row.size(), egui::Vec2::splat(design::ICON_BUTTON_SIZE));
    let pos = row.center();
    let _ = draw(
        &mut app,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    assert_eq!(app.page(), Page::Tasks);
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
    app.factory_settings.as_mut().unwrap().selected = ProjectSection::Devices;
    let _ = draw(&mut app, vec![]);
    let _ = draw(&mut app, vec![egui::Event::Key {
        key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::NONE,
    }]);
    assert!(app.dialog.is_none());
    assert_eq!(app.factory_settings.as_ref().unwrap().selected, ProjectSection::Devices);
    app.set_page(Page::Settings);
    let _ = draw(&mut app, vec![]);
    assert!(matches!(app.dialog, Some(Dialog::FactorySettings)));
    assert_eq!(app.factory_settings.as_ref().unwrap().selected, ProjectSection::Devices);
    let output = draw(&mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    for removed in ["Gerät einladen", "Gerät widerrufen", "Desktop-Meldungen", "Offene Zustellungen"] {
        assert!(!text.iter().any(|t| t == removed), "{removed}: {text:?}");
    }
    assert!(app.settings.pending.is_empty());
    app.dialog=None;
    app.settings.page=Page::Settings;
    let _=draw(&mut app,vec![]);
    assert_eq!(app.page(),Page::Tasks,"Legacy stored settings page must migrate to a dialog");
    assert!(matches!(app.dialog,Some(Dialog::FactorySettings)));
}

#[test]
fn retried_git_intent_is_only_archived_after_user_acceptance() {
    let mut app = fixture();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    s.tickets[0].status = TicketState::RecoveryQueued;
    s.commands[0].kind = CommandKind::TargetGit;
    s.commands[0].state = CommandState::Failed;
    s.commands[0].agent_spec = None;
    s.commands[0].agent_progress = None;
    assert!(retryable_task(s, &s.tickets[0]));
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.commands[0].state = CommandState::Pending;
    assert!(!retryable_task(s, &s.tickets[0]));
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.commands[0].state = CommandState::Succeeded;
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.commands[0].result = Some(CommandOutput::TargetGit { git_succeeded: true, git_summary: "Published".into() });
    s.tickets[0].status = TicketState::TargetMainConfirmed;
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Current);
    s.tickets[0].status = TicketState::Accepted;
    assert_eq!(task_bucket(s, &s.tickets[0]), TaskBucket::Archive);
}

#[test]
fn failed_intent_can_be_requeued_from_its_dialog_without_duplicate_writes() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    snapshot.commands[0].kind = CommandKind::TargetGit;
    snapshot.commands[0].state = CommandState::Failed;
    snapshot.commands[0].agent_spec = None;
    snapshot.commands[0].agent_progress = None;
    snapshot.commands[0].result = Some(CommandOutput::TargetGit {
        git_succeeded: false, git_summary: "No staged changes".into(),
    });
    let ticket = snapshot.tickets[0].clone();
    let mut dialog = Dialog::task_read_only(app.server.clone(), ticket.project_id, &ticket, true);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, dialog: &mut Dialog, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 900.0))),
        events, ..Default::default()
    }, |ctx| { assert!(!dialog.show(ctx, app)); });
    for _ in 0..3 { let _ = render(&mut app, &mut dialog, vec![]); }
    let button: egui::Rect = ctx.data_mut(|d| d.get_temp(egui::Id::new(("test-task-retry", ticket.id)))).unwrap();
    let _ = render(&mut app, &mut dialog, click_events(button.center()));
    let request = app.settings.pending.last().unwrap().clone();
    assert_eq!(request.path, format!("/v1/tasks/{}/retry", ticket.id));
    assert_eq!(request.body["expected_revision"], json!(ticket.revision));
    assert_eq!(request.body["previous_command"], json!(ticket.execution_command));
    let count = app.settings.pending.len();
    app.requeue_task(&ticket);
    assert_eq!(app.settings.pending.len(), count);
    let mut requeued = ticket.clone();
    requeued.revision.0 += 1;
    requeued.execution_command = Some(CommandId::new());
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Ok(json!(requeued))));
    app.receive();
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Intent erneut eingereiht."));
    assert_eq!(app.snapshot.as_ref().unwrap().tickets[0].execution_command, requeued.execution_command);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn retry_failures_are_toasts_and_active_or_offline_intents_are_not_requeued() {
    let mut app = fixture();
    let mut ticket = app.snapshot.as_ref().unwrap().tickets[0].clone();
    assert!(!retryable_task(app.snapshot.as_ref().unwrap(), &ticket));
    app.requeue_task(&ticket);
    assert!(app.settings.pending.is_empty());
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Failed;
    ticket.status = TicketState::RecoveryQueued;
    app.online = false;
    app.requeue_task(&ticket);
    assert!(app.settings.pending.is_empty());
    app.online = true;
    app.requeue_task(&ticket);
    let request = app.settings.pending.last().unwrap().clone();
    app.backend.emit_for_test(crate::backend::Event::Request(request.id, Err(crate::backend::Failure {
        message: "HTTP diagnostic".into(), uncertain: false,
    })));
    app.receive();
    assert_eq!(app.notices.last().unwrap().0, crate::tr!("Intent konnte nicht erneut eingereiht werden. Details stehen im Log."));
    assert!(app.action_errors.iter().any(|(_, text)| text.contains("HTTP diagnostic")));
}

#[test]
fn fresh_retry_receipt_replaces_the_failed_preview_with_the_queue() {
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].state = CommandState::Failed;
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    let mut ticket = snapshot.tickets[0].clone();
    app.view_intent(ticket.id);
    app.requeue_task(&ticket);
    let request = app.settings.pending.last().unwrap().id;
    ticket.revision.0 += 1;
    ticket.status = TicketState::Backlog;
    ticket.execution_command = None;
    ticket.requested_session = None;
    ticket.routing_note = "Wartet auf Orchestrator".into();
    app.backend.emit_for_test(crate::backend::Event::Request(request,
        Ok(serde_json::to_value(ticket).unwrap())));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert!(app.dialog.is_none());
    assert!(app.tabs[app.active_tab - 1].awaiting_session);
}

#[test]
fn opencode_session_view_shows_automatic_answers_without_native_messages() {
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.questions.truncate(1);
    snapshot.questions[0].state = QuestionState::Answered;
    snapshot.questions[0].answer = Some(json!({"color":"blue"}));
    snapshot.questions[0].orchestration_note = "answer queued: automatic response".into();
    app.open_session(app.settings.project.unwrap(), root);
    assert!(app.tabs[0].archives.is_empty());
    let ctx = app.backend.context().clone();
    let mut text = vec![];
    for _ in 0..3 {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        text.clear();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    }
    assert!(text.iter().any(|line| line == crate::tr!("Beantwortet")), "{text:?}");
    assert!(text.iter().any(|line| line == "Blau"), "{text:?}");
    assert!(!text.iter().any(|line| line == crate::tr!("Starte mit prompten ...")));
}

#[test]
fn opencode_prompt_only_question_leaves_a_blank_line_before_the_editor() {
    const QUESTION_TEXT: &str = "What should happen next?";
    fn measure(shape: &egui::Shape, question_bottom: &mut Option<f32>, prompt_top: &mut Option<f32>) {
        match shape {
            egui::Shape::Text(text) if text.galley.job.text == QUESTION_TEXT => {
                *question_bottom = Some(text.pos.y + text.galley.size().y);
            }
            egui::Shape::Rect(rect) if rect.fill == crate::app::BLUE && (rect.rect.width() - 6.0).abs() < 0.1 => {
                *prompt_top = Some(rect.rect.top());
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    measure(shape, question_bottom, prompt_top);
                }
            }
            _ => {}
        }
    }

    let mut app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.payload = json!({"fields":[{
        "key":"response", "type":"string", "required":true, "description":QUESTION_TEXT
    }]});
    let ctx = app.backend.context().clone();
    let mut line_height = 0.0;
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            line_height = crate::conversation::line_height(ui);
            crate::conversation::question(ui, &question, Some(&mut app));
        });
    });
    let (mut question_bottom, mut prompt_top) = (None, None);
    for shape in &output.shapes {
        measure(&shape.shape, &mut question_bottom, &mut prompt_top);
    }
    let gap = prompt_top.unwrap() - question_bottom.unwrap();
    assert!((gap - line_height).abs() < 1.0, "Expected one blank line ({line_height} pt), got {gap} pt");
}

#[test]
fn opencode_question_layout_separates_headings_options_and_followup_questions() {
    fn text_rects(shape: &egui::Shape, text: &str, rects: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Text(shape) if shape.galley.job.text == text => {
                rects.push(egui::Rect::from_min_size(shape.pos, shape.galley.size()));
            }
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    text_rects(shape, text, rects);
                }
            }
            _ => {}
        }
    }

    let mut app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    let detail = "Fetch the published project state in the background even if there is no queued task yet.";
    question.external.payload = json!({"fields":[{
        "key":"sync", "title":"Sync timing", "type":"string", "description":"When should the runner sync?",
        "options":[{"value":"now", "label":"Sync now", "description":detail},
                   {"value":"later", "label":"Sync later"}]
    }]});
    let mut followup = question.clone();
    followup.external.payload = json!({"fields":[{"key":"note", "title":"Follow-up details", "type":"string"}]});
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(420.0, 480.0), egui::vec2(900.0, 760.0)] {
        let mut followup_start = 0.0;
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::conversation::transcript_style(ui);
                ui.push_id("first question", |ui| crate::conversation::question(ui, &question, Some(&mut app)));
                followup_start = ui.next_widget_position().y;
                ui.push_id("next question", |ui| crate::conversation::question(ui, &followup, Some(&mut app)));
            });
        });
        let rects = |text| {
            let mut rects = vec![];
            for shape in &output.shapes {
                text_rects(&shape.shape, text, &mut rects);
            }
            rects
        };
        let rect = |text| rects(text)[0];
        let title = rect("Sync timing");
        let description = rect("When should the runner sync?");
        let first = rect("Sync now");
        let detail = rect(detail);
        let second = rect("Sync later");
        let captions = rects(crate::tr!("Frage"));
        let [first_caption, second_caption] = captions.as_slice() else {
            panic!("Expected two question captions at {size:?}, first found at {captions:?}, follow-up starts at {followup_start}");
        };
        assert!(title.top() - first_caption.bottom() >= 19.0);
        assert!(description.top() - title.bottom() >= 9.0);
        assert!(first.top() - description.bottom() >= 13.0);
        assert!(detail.top() - first.bottom() >= 3.0);
        assert!((detail.left() - first.left()).abs() < 1.0);
        assert!(second.top() - detail.bottom() >= 13.0);
        assert!(second_caption.top() - followup_start >= 9.0);
    }
}

#[test]
fn opencode_bounds_extra_layout_passes_while_the_transcript_end_moves() {
    let ctx = egui::Context::default();
    let draw = |height: Option<f32>| {
        let mut offset_delta = 0.0;
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 160.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let scroll = egui::ScrollArea::vertical().auto_shrink([false, false])
                    .stick_to_bottom(true).show_viewport(ui, |ui, viewport| {
                        // Model an unstable estimate: at either offset the next
                        // virtual layout measures a different transcript height.
                        ui.set_min_height(height.unwrap_or(if viewport.top() > 230.0 { 300.0 } else { 500.0 }));
                        viewport.top()
                    });
                offset_delta = (scroll.inner - scroll.state.offset.y).abs();
                crate::conversation::settle_transcript_end(ctx, &scroll, true, true);
            });
        });
        (output.platform_output, offset_delta)
    };

    assert_eq!(draw(None).0.num_completed_passes, 2);
    for _ in 0..8 {
        let (output, offset_delta) = draw(None);
        assert!(offset_delta > 0.5, "The layout must still be unstable");
        assert_eq!(output.num_completed_passes, 1);
        assert!(output.request_discard_reasons.is_empty());
    }
    draw(Some(500.0));
    draw(Some(500.0));
    // After a stable frame, legitimate growth can be corrected immediately again.
    let (output, offset_delta) = draw(Some(600.0));
    assert_eq!(output.num_completed_passes, 2);
    assert!(offset_delta <= 0.5);
}

#[test]
fn opencode_keeps_an_open_question_pinned_during_archive_updates() {
    for (size, from_intent) in [(egui::vec2(820.0, 560.0), true), (egui::vec2(1100.0, 800.0), false)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let root = snapshot.commands[0].session_root();
        let ticket = snapshot.tickets[0].id;
        snapshot.tickets[0].execution_command = Some(root);
        snapshot.questions.truncate(1);
        snapshot.questions[0].external.payload = json!({"fields":[{
            "key":"response", "title":"Pick an answer", "type":"string",
            "options":[{"value":"first", "label":"First answer"}, {"value":"second", "label":"Second answer"}]
        }]});
        if from_intent { app.view_intent(ticket); } else { app.open_session(app.settings.project.unwrap(), root); }
        let message = |sequence, revision, text: String| Arc::new(ArchivedMessage {
            sequence, sample_revision: revision, captured_unix_ms: sequence,
            message: json!({"id":format!("message-{sequence}"),"type":"assistant","text":text}),
        });
        app.tabs[0].archives.insert(root, (1..=40).map(|n| message(n, 1, format!("Antwort {n}"))).collect());
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let pane = || ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let answer_gap = |output: &egui::FullOutput| {
            let (_, viewport) = pane();
            let answer = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option", "Second answer")))).unwrap();
            let mut text = vec![];
            for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
            assert!(viewport.contains_rect(answer) && text.iter().any(|label| label == "Second answer"),
                "Question option {answer:?} must be visible in {viewport:?}");
            viewport.bottom() - answer.bottom()
        };
        for _ in 0..4 { let _ = draw(&mut app, vec![]); }
        let gap = answer_gap(&draw(&mut app, vec![]));
        for revision in 2..6 {
            *app.tabs[0].archives.get_mut(&root).unwrap().last_mut().unwrap() =
                message(40, revision, "Zusätzliche Zeile\n\n".repeat(revision as usize));
            let current = answer_gap(&draw(&mut app, vec![]));
            assert!((current - gap).abs() <= 1.0, "The question jumped: {gap} -> {current} at {size:?}");
        }

        let (id, viewport) = pane();
        let _ = draw(&mut app, vec![egui::Event::PointerMoved(viewport.center()), egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 250.0), modifiers: egui::Modifiers::NONE,
        }]);
        // Let egui's wheel smoothing finish before comparing the reading offset.
        for _ in 0..40 { let _ = draw(&mut app, vec![]); }
        assert!(!app.tabs[0].follow, "Scrolling back must stop following the question");
        let reading_offset = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
        *app.tabs[0].archives.get_mut(&root).unwrap().last_mut().unwrap() = message(40, 6, "Neue Zeile\n\n".repeat(8));
        let _ = draw(&mut app, vec![]);
        assert_eq!(egui::scroll_area::State::load(&ctx, id).unwrap().offset.y, reading_offset);
    }
}

#[test]
fn opencode_question_controls_follow_the_whole_virtual_history() {
    for from_intent in [false, true] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let root = snapshot.commands[0].session_root();
        let ticket = snapshot.tickets[0].id;
        snapshot.tickets[0].execution_command = Some(root);
        snapshot.questions.truncate(1);
        snapshot.questions[0].external.payload = json!({"title":"Android-SDK","fields":[{
            "key":"response","title":"Android-SDK","description":"Wo liegt das Android SDK auf diesem Runner?",
            "type":"string","required":true,"custom":true,"options":[
                {"value":"install","label":"SDK im Worktree bereitstellen","description":"SDK unter .test-toolchain einrichten; erforderliche Lizenzannahmen vorher konkret abfragen."},
                {"value":"skip","label":"Kein SDK installieren","description":"Android-Prüfung bleibt mit SDK location not found blockiert."}
            ]
        }]});
        if from_intent { app.view_intent(ticket); }
        else { app.open_session(app.settings.project.unwrap(), root); }
        app.tabs[0].archives.insert(root, (1..=100).map(|sequence| Arc::new(ArchivedMessage {
            sequence, sample_revision:1, captured_unix_ms:sequence,
            message:json!({"id":format!("history-{sequence}"),"type":"assistant",
                "text":"Historie\n".repeat(if sequence > 95 { 1 } else { 10 })}),
        })).collect());
        let ctx = app.backend.context().clone();
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.0,650.0))),
            events,..Default::default()
        }, |ctx| app.draw_shell(ctx));
        for _ in 0..5 { render(&mut app,vec![]); }
        let own = crate::tr!("Eigene Antwort");
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option",own)))).unwrap();
        let (_, viewport) = ctx.data(|d| d.get_temp::<(egui::Id,egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        assert!(viewport.contains_rect(rect), "Custom answer must be reachable: {rect:?} in {viewport:?}");
        render(&mut app,click_events(rect.left_center()+egui::vec2(6.0,0.0)));
        render(&mut app,vec![]);
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-radio-editor-enabled",root)))),Some(true));
        app.tabs[0].follow = false;
        let (scroll, _) = ctx.data(|d| d.get_temp::<(egui::Id,egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let mut state = egui::scroll_area::State::load(&ctx,scroll).unwrap();
        state.offset.y = 0.0;
        state.store(&ctx,scroll);
        render(&mut app,vec![]);
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option",own)))).unwrap();
        let history = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-history-layout",root)))).unwrap();
        assert!(history.bottom() > viewport.bottom() && rect.top() >= history.bottom(),
            "The question belongs after the entire reserved history: {rect:?} after {history:?}");
        app.tabs[0].follow = true;
        app.tabs[0].scroll_to_end = true;
        for _ in 0..5 { render(&mut app,vec![]); }
        let rect = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-question-option",own)))).unwrap();
        assert!(viewport.contains_rect(rect), "Returning to the end must reveal the question");
        let editor = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-radio-editor",root)))).unwrap();
        render(&mut app,click_events(editor.center()));
        render(&mut app,vec![egui::Event::Text("C:\\SDK".into())]);
        render(&mut app,enter_events(egui::Modifiers::NONE));
        let [pending] = app.settings.pending.as_slice() else { panic!("Expected one custom answer"); };
        assert_eq!(pending.body["answer"],json!({"response":"C:\\SDK"}));
    }
}

#[test]
fn opencode_radio_question_previews_choices_and_keeps_a_separate_custom_draft() {
    for (size, submit_custom) in [(egui::vec2(620.0, 570.0), true), (egui::vec2(1100.0, 800.0), false)] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let root = snapshot.commands[0].session_root();
        snapshot.manual_sessions.push(root);
        snapshot.questions.truncate(1);
        let profile = &mut snapshot.commands[0].agent_spec.as_mut().unwrap().profile;
        profile.model_id = "test-model".into();
        profile.provider_id = "test-provider".into();
        let question = &mut snapshot.questions[0];
        question.external.payload = json!({"fields":[{
            "key":"response", "title":"Pick an answer", "type":"string", "required":true, "custom":true,
            "options":[{"value":"first", "label":"First answer"}, {"value":"second", "label":"Second answer"}]
        }]});
        let mut question = question.clone();
        let project = app.settings.project.unwrap();
        let mut composer = crate::dialogs::TaskDialog::session(&app, project, root);
        composer.draft.prompt = "Unsent session prompt".into();
        app.session_prompts.insert(root, composer);
        app.navigate(Target::Questions(project, question.session_id.clone()));
        let ctx = app.backend.context().clone();
        let submit_rect = egui::Id::new(("test-session-prompt-submit", root));
        let editor_rect = egui::Id::new(("test-session-radio-editor", root));
        let panel_id = egui::Id::new(("test-session-prompt-panel", root));
        let inline_submit = egui::Id::new(("test-inline-question-submit", question.id));
        let render = |app: &mut App, events| {
            ctx.data_mut(|d| d.remove::<egui::Rect>(editor_rect));
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events, ..Default::default()
            }, |ctx| app.draw_shell(ctx));
            let mut text = vec![];
            for shape in output.shapes { shape_text(&shape.shape, &mut text); }
            text
        };
        let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
        let choose = |app: &mut App, label| {
            let point = rect(egui::Id::new(("test-question-option", label))).left_center() + egui::vec2(6.0, 0.0);
            render(app, click_events(point));
            render(app, vec![])
        };
        let enabled = || ctx.data(|d| (
            d.get_temp::<bool>(egui::Id::new(("test-session-radio-editor-enabled", root))).unwrap(),
            d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root))).unwrap(),
        ));
        for _ in 0..3 { render(&mut app, vec![]); }
        let text = render(&mut app, vec![]);
        assert_eq!(enabled(), (false, false));
        assert_eq!(text.iter().filter(|line| *line == "First answer").count(), 1, "At {size:?}: {text:?}");
        assert!(!text.iter().any(|line| line == "Unsent session prompt"));
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(inline_submit)).is_none());
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor"))).is_none());
        let panel = rect(panel_id);
        assert!(panel.contains_rect(rect(editor_rect)) && panel.contains_rect(rect(submit_rect)));
        let (dots, active) = opencode_indicator(&ctx);
        assert!(!active);
        assert!(rect(editor_rect).bottom() <= rect(submit_rect).top());
        assert!((panel.left() + f32::from(crate::conversation::SURFACE_INSET.left) - dots.left()).abs() <= 1.0);
        assert!(dots.y_range().intersects(rect(submit_rect).y_range()));
        assert!(text.iter().any(|line| line == "test-model / test-provider · Test-Runner"));
        assert!(rect(egui::Id::new(("test-question-option", "Second answer"))).bottom() < panel.top());
        assert!(app.clipboard_image_target().is_none());
        render(&mut app, click_events(rect(submit_rect).center()));
        assert!(app.settings.pending.is_empty());
        assert!(app.settings.question_drafts.is_empty());

        let text = choose(&mut app, "First answer");
        assert_eq!(enabled(), (false, true));
        assert_eq!(text.iter().filter(|line| *line == "First answer").count(), 2);
        assert!(app.settings.pending.is_empty(), "Selection must not submit an answer");
        render(&mut app, click_events(rect(editor_rect).center()));
        render(&mut app, vec![egui::Event::Text("Ignored input".into())]);
        assert_eq!(app.settings.question_drafts[0].values["response"], "first");

        let own = crate::tr!("Eigene Antwort");
        choose(&mut app, own);
        assert_eq!(enabled(), (true, false));
        assert_eq!(app.settings.question_drafts[0].values["response"], "");
        render(&mut app, click_events(rect(editor_rect).center()));
        // A custom answer equal to an option value must still be editable after switching back.
        render(&mut app, vec![egui::Event::Text("first".into())]);
        let text = choose(&mut app, "Second answer");
        assert_eq!(enabled(), (false, true));
        assert_eq!(text.iter().filter(|line| *line == "Second answer").count(), 2);

        let text = choose(&mut app, own);
        assert_eq!(enabled(), (true, true));
        assert!(text.iter().any(|line| line == "first"));
        if submit_custom {
            render(&mut app, click_events(rect(editor_rect).center()));
            render(&mut app, enter_events(egui::Modifiers::NONE));
        } else {
            choose(&mut app, "Second answer");
            render(&mut app, click_events(rect(submit_rect).center()));
        }
        let [pending] = app.settings.pending.as_slice() else { panic!("Expected one answer request"); };
        assert_eq!(opencode_indicator(&ctx), (dots, true), "Animate in the frame that sends the answer");
        assert_eq!(pending.path, format!("/v1/questions/{}/answer", question.id));
        assert_eq!(pending.body["answer"], json!({"response": if submit_custom { "first" } else { "second" }}));
        let pending = pending.clone();
        render(&mut app, vec![]);
        assert_eq!(enabled(), (false, false));
        render(&mut app, click_events(rect(submit_rect).center()));
        assert_eq!(app.settings.pending.len(), 1);

        question.state = QuestionState::Answered;
        question.update_seq.0 += 1;
        question.answer = Some(pending.body["answer"].clone());
        question.answer_request = serde_json::from_value(pending.body["request_id"].clone()).ok();
        app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(question))));
        app.receive();
        Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].state = CommandState::Succeeded;
        let text = render(&mut app, vec![]);
        assert!(!opencode_indicator(&ctx).1);
        assert!(ctx.data(|d| d.get_temp::<egui::Rect>(editor_rect)).is_none());
        assert!(text.iter().any(|line| line == "Unsent session prompt"));
        assert_eq!(app.session_prompts[&root].draft.prompt, "Unsent session prompt");
    }
}

#[test]
fn opencode_custom_answer_enter_submits_and_shift_enter_inserts_a_line() {
    fn answer_enter(modifiers: egui::Modifiers) -> Vec<egui::Event> {
        [true, false].into_iter().map(|pressed| egui::Event::Key {
            key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers,
        }).collect()
    }
    let mut app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.payload = json!({"fields":[{"key":"response","type":"string","required":true}]});
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| {
        ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::conversation::question(ui, &question, Some(app));
            });
        })
    };
    app.online = false;
    let _ = render(&mut app, vec![]);
    let input = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor"))).unwrap();
    let _ = render(&mut app, click_events(input.center()));
    let _ = render(&mut app, [vec![egui::Event::Text("Erste Zeile".into())], answer_enter(egui::Modifiers::SHIFT)].concat());
    let _ = render(&mut app, [vec![egui::Event::Text("Zweite Zeile".into())], answer_enter(egui::Modifiers::NONE)].concat());
    assert!(app.settings.pending.is_empty(), "Enter cannot send while offline");
    assert_eq!(app.settings.question_drafts[0].values["response"], "Erste Zeile\nZweite Zeile");

    app.online = true;
    let _ = render(&mut app, vec![egui::Event::Ime(egui::ImeEvent::Enabled)]);
    let _ = render(&mut app, answer_enter(egui::Modifiers::NONE));
    let mut events = answer_enter(egui::Modifiers::NONE);
    events.push(egui::Event::Ime(egui::ImeEvent::Disabled));
    let _ = render(&mut app, events);
    assert!(app.settings.pending.is_empty(), "Enter during IME composition must not send");
    let _ = render(&mut app, answer_enter(egui::Modifiers::NONE));
    assert_eq!(app.settings.pending.len(), 1);
    assert_eq!(app.settings.pending[0].body["answer"]["response"], "Erste Zeile\nZweite Zeile");
}

#[test]
fn opencode_session_answers_multiple_tabs_together_and_keeps_the_prompt_blocked_until_confirmation() {
    let mut app = fixture();
    app.online = true;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.server_capabilities.push(factory_protocol::QUESTION_ANSWER_IMAGES_CAPABILITY.into());
    let root = snapshot.commands[0].session_root();
    snapshot.manual_sessions.push(root);
    snapshot.commands[0].agent_spec.as_mut().unwrap().read_only = false;
    snapshot.questions.truncate(1);
    let mut question = snapshot.questions[0].clone();
    question.external.payload = json!({"title":"Questions","fields":[
        {"key":"color","title":"Pick a color","type":"string","required":true,
            "options":[{"value":"blue","label":"Blue option"}]},
        {"key":"size","title":"Pick a size","type":"multiselect","required":true,"custom":true,
            "options":[{"value":"small","label":"Small option"}]},
        {"key":"note","title":"Add a note","type":"string","required":true}
    ]});
    snapshot.questions[0] = question.clone();
    let project = app.settings.project.unwrap();
    let mut composer = crate::dialogs::TaskDialog::session(&app, project, root);
    composer.draft.prompt = "Nicht gesendeter Prompt".into();
    app.session_prompts.insert(root, composer);
    app.navigate(Target::Questions(project, question.session_id.clone()));
    let ctx = app.backend.context().clone();
    let submit_id = egui::Id::new(("test-session-prompt-submit", root));
    let inline_id = egui::Id::new(("test-inline-question-submit", question.id));
    let editor_id = egui::Id::new(("test-session-radio-editor", root));
    let enabled_id = egui::Id::new(("test-session-prompt-enabled", root));
    let prompt_id = egui::Id::new(("test-session-prompt-panel", root));
    let frame = |app: &mut App, events| {
        ctx.data_mut(|d| {
            d.remove::<egui::Rect>(submit_id);
            d.remove::<egui::Rect>(prompt_id);
        });
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            events, ..Default::default()
        }, |ctx| app.draw_shell(ctx))
    };
    let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
    for _ in 0..3 { let _ = frame(&mut app, vec![]); }
    assert!(app.dialog.is_none());
    assert!(!opencode_indicator(&ctx).1);
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert!(rect(prompt_id).contains_rect(rect(submit_id)));
    assert!(rect(prompt_id).contains_rect(rect(editor_id)));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(inline_id)).is_none());
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-question-text-editor"))).is_none());
    assert!(app.clipboard_image_target().is_none());
    assert!(app.settings.question_drafts.is_empty(), "Reading must not create an empty draft");
    assert!(app.native_attachment_target().is_none(), "Predefined answers cannot receive pasted images");
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    let output = frame(&mut app, vec![]);
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line.contains(crate::tr!("Antwort fehlt"))));
    assert!(text.iter().any(|line| line == egui_phosphor::regular::PAPERCLIP));
    assert!(app.settings.pending.is_empty(), "Opening the summary must not send");
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(false));

    let tab = |index: usize| rect(egui::Id::new(("test-inline-question-tab", question.id, index)));
    let _ = frame(&mut app, click_events(tab(0).center()));
    let option = rect(egui::Id::new(("test-question-option", "Blue option")));
    let _ = frame(&mut app, click_events(option.left_center() + egui::vec2(6.0, 0.0)));
    assert_eq!(app.settings.question_drafts[0].values["color"], "blue");
    let image = PromptImage::from_bytes("answer.png".into(), b"\x89PNG\r\n\x1a\n").unwrap();
    let _ = frame(&mut app, click_events(tab(1).center()));
    assert!(app.settings.pending.is_empty(), "Tab changes must not send a partial reply");
    let option = rect(egui::Id::new(("test-question-option", "Small option")));
    let _ = frame(&mut app, click_events(option.left_center() + egui::vec2(6.0, 0.0)));
    let own = rect(egui::Id::new(("test-question-option", crate::tr!("Eigene Antwort"))));
    let _ = frame(&mut app, click_events(own.left_center() + egui::vec2(6.0, 0.0)));
    let _ = frame(&mut app, vec![]);
    let target = app.native_attachment_target().expect("Custom answers accept clipboard images");
    assert_eq!(target, crate::backend::AttachmentTarget::Question(question.id));
    app.backend.emit_for_test(target.event(app.server.clone(),
        Ok(crate::backend::InputAttachment::Image(image.clone()))));
    app.receive();
    assert_eq!(app.settings.question_drafts[0].images, vec![image.clone()]);
    app.online = false;
    assert!(app.native_attachment_target().is_none());
    app.online = true;
    let _ = frame(&mut app, click_events(rect(editor_id).center()));
    let _ = frame(&mut app, vec![egui::Event::Text("Medium".into())]);
    let _ = frame(&mut app, click_events(tab(2).center()));
    let _ = frame(&mut app, vec![]);
    let _ = frame(&mut app, click_events(rect(editor_id).center()));
    let _ = frame(&mut app, vec![egui::Event::Text("Third answer".into())]);
    let _ = frame(&mut app, click_events(tab(0).center()));
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    let output = frame(&mut app, vec![]);
    assert!(app.native_attachment_target().is_none(), "The summary must not accept clipboard images");
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line.contains("Add a note: Third answer")), "{text:?}");
    assert!(app.settings.pending.is_empty());
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    assert!(app.dialog.is_none(), "Submitting must not open a separate dialog");
    assert!(opencode_indicator(&ctx).1, "The shared action starts the animation in the same frame");
    let [pending] = app.settings.pending.as_slice() else { panic!("Expected one answer request"); };
    let pending = pending.clone();
    assert_eq!(pending.path, format!("/v1/questions/{}/answer", question.id));
    assert_eq!(pending.body["answer"], json!({"color":"blue","size":["small","Medium"],"note":"Third answer"}));
    assert_eq!(pending.body["images"], json!([image.clone()]));
    assert!(app.native_attachment_target().is_none(), "Never append images to a submitted answer");
    assert!(app.session_prompts[&root].draft.images.is_empty());
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    assert_eq!(app.settings.pending.len(), 1, "Do not submit twice while awaiting confirmation");

    app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Err(crate::backend::Failure {
        message: "HTTP technical diagnostic".into(), uncertain: false,
    })));
    app.receive();
    assert!(app.settings.pending.is_empty());
    assert_eq!(app.settings.question_drafts[0].values["color"], "blue");
    let _ = frame(&mut app, vec![]);
    assert!(!opencode_indicator(&ctx).1, "A rejected request returns to waiting for the user");
    let _ = frame(&mut app, click_events(rect(submit_id).center()));
    let [pending] = app.settings.pending.as_slice() else { panic!("Expected one retried answer"); };
    assert_eq!(pending.body["answer"], json!({"color":"blue","size":["small","Medium"],"note":"Third answer"}));
    assert_eq!(pending.body["images"], json!([image]));

    question.state = QuestionState::AnswerQueued;
    question.update_seq.0 += 1;
    question.answer_request = serde_json::from_value(pending.body["request_id"].clone()).ok();
    question.answer = Some(pending.body["answer"].clone());
    app.backend.emit_for_test(crate::backend::Event::Request(pending.id, Ok(json!(question))));
    app.receive();
    let output = frame(&mut app, vec![]);
    assert!(opencode_indicator(&ctx).1, "A queued answer stays working even while the runner still reports WaitingInput");
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line == "Blue option"));
    assert!(text.iter().any(|line| line == question_status(QuestionState::AnswerQueued)));
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(enabled_id)), Some(false));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert!(visible_question(&app.snapshot.as_ref().unwrap().questions[0]));
    assert_eq!(app.settings.question_drafts.len(), 1);

    let mut snapshot = app.snapshot.as_ref().unwrap().as_ref().clone();
    snapshot.questions[0].state = QuestionState::Answered;
    snapshot.questions[0].update_seq.0 += 1;
    snapshot.commands[0].state = CommandState::Succeeded;
    app.backend.emit_for_test(crate::backend::Event::Snapshot(Ok(snapshot)));
    app.receive();
    let _ = frame(&mut app, vec![]);
    assert!(!opencode_indicator(&ctx).1);
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(prompt_id)).is_some());
    assert_eq!(app.session_prompts[&root].draft.prompt, "Nicht gesendeter Prompt");
    assert!(!visible_question(&app.snapshot.as_ref().unwrap().questions[0]));
    assert!(app.settings.question_drafts.is_empty());
}

#[test]
fn opencode_transcript_always_contains_human_and_automatic_question_answers_without_archives() {
    let mut app = fixture();
    app.online = false;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.questions.truncate(2);
    for (index, q) in snapshot.questions.iter_mut().enumerate() {
        q.state = QuestionState::Answered;
        q.answer = Some(json!({"color": if index == 0 { "blue" } else { "green" }}));
        q.orchestration_note = if index == 0 { String::new() } else { "answer queued: model selected green".into() };
    }
    let rows = crate::conversation::transcript_rows(vec![], Some(snapshot), root, None);
    assert_eq!(rows.len(), 2, "Snapshot questions must not depend on native archive output");
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            for row in &rows {
                let crate::conversation::TranscriptRow::Question(q) = row else { panic!("Expected a question"); };
                crate::conversation::question(ui, q, None);
            }
        });
    });
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert_eq!(text.iter().filter(|line| line.as_str() == crate::tr!("Frage")).count(), 2);
    assert_eq!(text.iter().filter(|line| line.as_str() == crate::tr!("Beantwortet")).count(), 2);
    assert!(text.iter().any(|line| line == "Blau"), "{text:?}");
    assert!(text.iter().any(|line| line == "green"), "{text:?}");
    assert!(!text.iter().any(|line| line.contains("answer queued:") || line.contains("external_id")));
    assert!(app.settings.pending.is_empty());
}

#[test]
fn opencode_keeps_answered_forms_before_the_response_even_when_tool_and_form_ids_differ() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let command = &snapshot.commands[0];
    let root = command.session_root();
    snapshot.questions.truncate(1);
    let question = &mut snapshot.questions[0];
    question.command_id = command.id;
    question.session_id = command.session_id();
    question.state = QuestionState::Answered;
    question.external.kind = QuestionKind::Form;
    question.external.external_id = "form_start".into();
    question.external.payload = json!({"title":"Questions","fields":[{"title":"Startordner"}]});
    let entry = |sequence, message| (command.id, Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message,
    }));
    let rows = crate::conversation::transcript_rows(vec![
        entry(1, json!({"id":"msg_question","type":"assistant","content":[
            {"id":"call_other_id","type":"tool","name":"question","state":{"input":{"questions":[{"header":"Startordner"}]}}}
        ]})),
        entry(2, json!({"id":"msg_reply","type":"assistant","text":"Jetzt geht es weiter."})),
    ], Some(snapshot), root, None);
    use crate::conversation::TranscriptRow;
    assert!(matches!(rows.as_slice(), [TranscriptRow::Message(_, _), TranscriptRow::Question(_), TranscriptRow::Message(_, _)]));
}

#[test]
fn opencode_places_historical_questions_before_implementation_in_continuation_archives() {
    use crate::conversation::{ordered_messages, transcript_rows, TranscriptRow};
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.questions.truncate(1);
    let question = &mut snapshot.questions[0];
    question.command_id = snapshot.commands[0].id;
    question.session_id = agent_session_id(root);
    question.state = QuestionState::Answered;
    question.external.kind = QuestionKind::Form;
    question.external.external_id = "frm_question".into();
    question.external.payload = json!({"title":"Questions","fields":[
        {"title":"Einsatzbereich","description":"Wo soll Claude verfügbar sein?"},
        {"title":"Auswahl","description":"Soll die Auswahl explizit sein?"}
    ]});
    let followup = CommandId::new();
    let row = |sequence, message| (followup, Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message,
    }));
    let implementation = row(3, json!({"id":"implementation","type":"assistant","time":{"created":30},"text":"Implementiert."}));
    let intro = row(1, json!({"id":"intro","type":"user","time":{"created":10},"text":"Plane die Integration."}));
    let ask = row(2, json!({"id":"ask","type":"assistant","content":[
        {"type":"tool","id":"call_question","name":"functions.question","state":{"input":{"questions":[
            {"header":"Einsatzbereich","question":"Wo soll Claude verfügbar sein?"},
            {"header":"Auswahl","question":"Soll die Auswahl explizit sein?"}
        ]}}}
    ]}));
    // Neither the continuation's archive owner nor a late receipt should
    // outrank the native question call. Without its page, use the receipt.
    for (observed, middle) in [(Some(99), Some(ask)), (Some(20), None)] {
        snapshot.questions[0].observed_unix_ms = observed;
        let entries = ordered_messages([Some(implementation.clone()), Some(intro.clone()), middle]
            .into_iter().flatten(), false, None);
        let rows = transcript_rows(entries, Some(snapshot), root, None);
        let keys = rows.iter().map(|row| match row {
            TranscriptRow::Message(_, message) => message.message["id"].as_str().unwrap(),
            TranscriptRow::Question(_) => "question",
            _ => panic!("unexpected row"),
        }).collect::<Vec<_>>();
        assert_eq!(keys, if observed == Some(99) { vec!["intro", "ask", "question", "implementation"] }
                         else { vec!["intro", "question", "implementation"] });
    }
}

#[test]
fn websearch_provider_consent_precedes_search_results_and_final_reply_after_archive_recovery() {
    use crate::conversation::{TranscriptRow,DisplayRow};
    use std::collections::BTreeMap;
    for collection in ["content","parts"] {
        let mut app=fixture();
        let snapshot=Arc::make_mut(app.snapshot.as_mut().unwrap());
        let command=snapshot.commands[0].clone();let root=command.session_root();
        snapshot.questions.truncate(1);
        let q=&mut snapshot.questions[0];
        q.command_id=command.id;q.session_id=command.session_id();
        q.state=QuestionState::Answered;q.external.kind=QuestionKind::Form;
        q.external.external_id="frm_provider_without_tool_id".into();
        q.external.payload=json!({"title":"Web Search","metadata":{"kind":"websearch.provider"},
            "fields":[{"key":"choice","type":"string","description":"Allow web search?",
                "options":[{"value":"allow","label":"Allow search"}]}]});
        q.answer=Some(json!({"choice":"allow"}));
        let question=q.clone();
        let entry=|sequence,message|(command.id,Arc::new(ArchivedMessage {
            sequence,sample_revision:1,captured_unix_ms:sequence,message,
        }));
        let search=json!({"id":"msg_search","type":"assistant",(collection):[
            {"id":"call_search","type":"tool","name":"websearch","state":{"status":"completed",
                "input":{"query":"Claude auth"},"metadata":{"provider":"parallel"},
                "content":[{"type":"text","text":"Original search result"}]}}]});
        let entries=vec![entry(1,json!({"id":"intro","type":"assistant","text":"I will check the docs."})),
            entry(2,search.clone()),entry(3,json!({"id":"final","type":"assistant","text":"Final answer"}))];
        for cached in [false,true] {
            let history=if cached {snapshot.questions.clear();BTreeMap::from([(question.id,question.clone())])}
                else {BTreeMap::new()};
            let rows=crate::conversation::transcript_rows_with_history(entries.clone(),Some(snapshot),root,None,&history);
            assert!(matches!(rows.as_slice(),[TranscriptRow::Message(_,intro),TranscriptRow::Question(q),
                TranscriptRow::Message(_,tool),TranscriptRow::Message(_,reply)]
                if intro.message["id"]=="intro" && q.id==question.id && tool.message==search && reply.message["id"]=="final"));
            let display=crate::conversation::display_rows(&rows,false);
            let consent=display.iter().position(|row|matches!(row,DisplayRow::Original(TranscriptRow::Question(_)))).unwrap();
            let tool=display.iter().position(|row|matches!(row,DisplayRow::Activity(_))).unwrap();
            let reply=display.iter().position(|row|matches!(row,DisplayRow::Original(TranscriptRow::Message(_,m))
                if m.message["id"]=="final")).unwrap();
            assert!(consent<tool && tool<reply);
        }
    }
}

#[test]
fn discussion_followup_archives_keep_answered_questions_before_the_agent_reply() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    snapshot.questions.truncate(1);
    let question = &mut snapshot.questions[0];
    question.state = QuestionState::Answered;
    question.external.kind = QuestionKind::Form;
    question.external.external_id = "form_id_different_from_call_id".into();
    question.external.payload = json!({
        "metadata": {"tool": {"messageID": "msg_question", "id": "call_question"}}
    });
    let followup = CommandId::new();
    // Both loading just the latest archive and merging overlapping archives must work.
    for overlapping in [false, true] {
        let entry = |sequence, message| Arc::new(ArchivedMessage {
            sequence, sample_revision: 1, captured_unix_ms: sequence, message,
        });
        let question_message = json!({"id":"msg_question","type":"assistant","content":[
            {"id":"call_question","type":"tool","name":"question","state":{"input":{}}}
        ]});
        let mut entries = Vec::new();
        if overlapping {
            entries.push((root, entry(1, question_message.clone())));
        }
        entries.push((followup, entry(2, question_message)));
        entries.push((followup, entry(3, json!({
            "id":"msg_reply","type":"assistant","text":"Keine weitere Frage. Bereit zur Umsetzung."
        }))));
        let entries = crate::conversation::ordered_messages(entries.into_iter(), false, None);
        let rows = crate::conversation::transcript_rows(entries, Some(snapshot), root, None);
        use crate::conversation::TranscriptRow;
        assert!(matches!(rows.as_slice(), [
            TranscriptRow::Message(_, _), TranscriptRow::Question(_), TranscriptRow::Message(_, _)
        ]), "Old answered questions must not appear after the latest reply");
    }
}

#[test]
fn opencode_question_rows_are_execution_scoped_stable_and_invalidate_on_answer_updates() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let root = snapshot.commands[0].session_root();
    let command = snapshot.commands[0].id;
    snapshot.questions.truncate(1);
    let question = snapshot.questions[0].clone();
    let mut foreign = question.clone();
    foreign.id = QuestionId::new();
    foreign.session_id = agent_session_id(CommandId::new());
    snapshot.questions.push(foreign);
    let entry = |sequence, body| Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message: body,
    });
    let entries = vec![
        (command, entry(1, json!({"id":"tool","type":"assistant","content":[
            {"type":"tool","id":question.external.external_id,"name":"question","state":{"input":{}}}
        ]}))),
        (command, entry(2, json!({"id":"after","type":"assistant","text":"After the answer"}))),
    ];
    let rows = crate::conversation::transcript_rows(entries.clone(), Some(snapshot), root, None);
    assert_eq!(rows.len(), 3);
    assert!(matches!(&rows[1], crate::conversation::TranscriptRow::Question(q) if q.id == question.id));
    let old_key = rows[1].key();
    snapshot.questions[0].update_seq.0 += 1;
    snapshot.questions[0].state = QuestionState::AnswerQueued;
    snapshot.questions[0].answer = Some(json!({"color":"blue"}));
    let updated = crate::conversation::transcript_rows(entries.clone(), Some(snapshot), root, Some(command));
    assert_ne!(updated[1].key(), old_key, "Answer changes must invalidate virtual row heights");
    let selected_other = crate::conversation::transcript_rows(vec![], Some(snapshot), root, Some(CommandId::new()));
    assert!(selected_other.is_empty());
    assert_eq!(crate::conversation::transcript_rows(entries, None, root, None).len(), 2);
}

#[test]
fn opencode_question_answers_show_pending_delivery_and_permissions_without_hidden_values() {
    let app = fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.external.payload = json!({"title":"Questions","fields":[
        {"key":"color","title":"Pick a color","options":[{"value":"blue","label":"Blue option"}]},
        {"key":"secret","title":"Hidden field","hidden":true}
    ]});
    question.answer = Some(json!({"color":"blue","secret":"HIDDEN_SECRET"}));
    let ctx = app.backend.context().clone();
    for state in [QuestionState::Pending, QuestionState::AnswerQueued, QuestionState::Answered,
        QuestionState::Rejected, QuestionState::Unknown] {
        question.state = state;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| crate::conversation::question(ui, &question, None));
        });
        let label = if state == QuestionState::Unknown { crate::tr!("Antwort gespeichert") } else { question_status(state) };
        if matches!(state, QuestionState::Answered | QuestionState::Unknown | QuestionState::Pending) {
            let color = if state == QuestionState::Pending { crate::app::PURPLE } else { crate::app::MUTED };
            assert!(output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.job.text == label && text.galley.job.sections[0].format.color == color)));
        }
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        assert!(text.iter().any(|line| line == "Pick a color"));
        assert!(text.iter().any(|line| line == "Blue option"));
        assert!(text.iter().any(|line| line == label), "{text:?}");
        assert!(!text.iter().any(|line| line == crate::tr!("Zustellung ungeklärt")));
        assert!(!text.iter().any(|line| line.contains("HIDDEN_SECRET") || line.contains("Hidden field")));
    }
    question.answer = None;
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| crate::conversation::question(ui, &question, None));
    });
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line == crate::tr!("Nicht mehr offen")), "{text:?}");
    assert!(text.iter().any(|line| line == crate::tr!("Keine Antwort gespeichert.")), "{text:?}");
    question.external.kind = QuestionKind::Permission;
    question.external.payload = json!({"title":"Run tests?","permission":"shell","metadata":{"command":"cargo test"}});
    question.answer = Some(json!({"decision":"once"}));
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| crate::conversation::question(ui, &question, None));
    });
    let mut text = vec![];
    for shape in output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|line| line == crate::tr!("Einmal erlaubt")));
    assert!(text.iter().any(|line| line.contains("cargo test")));
}

#[test]
fn opencode_shows_the_runner_failure_but_recovery_only_appears_in_intent_details() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    let root = command.session_root();
    let mut agent = command.agent_progress.clone().unwrap();
    agent.phase = AgentPhase::Failed;
    agent.summary = "Prepared workspace identity could not be verified".into();
    command.state = CommandState::Failed;
    command.result = Some(CommandOutput::Agent { agent });
    snapshot.tickets[0].execution_command = Some(root);
    snapshot.tickets[0].prompt = Some("Ursprünglicher Prompt trotz Startfehler".into());
    snapshot.tickets[0].status = TicketState::RecoveryQueued;
    let ticket = snapshot.tickets[0].id;
    let reason = "Die automatische Fortsetzung ist fehlgeschlagen.";
    snapshot.intent_problems.push(IntentProblem {
        ticket_id: ticket, command_id: root, reason: reason.into(), solution: None, mcp: None,
    });
    app.view_intent_run(ticket, Some(root));
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = vec![];
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let text = draw(&mut app);
    assert!(text.iter().any(|line| line.contains("Worktree dieser Session")), "{text:?}");
    assert!(text.iter().any(|line| line == "Factory · Fehlgeschlagen"), "{text:?}");
    assert!(text.iter().any(|line| line.contains("Ursprünglicher Prompt trotz Startfehler")), "{text:?}");
    let retry = crate::tr!("Erneut einreihen");
    assert!(!text.iter().any(|line| line == reason || line == retry), "{text:?}");
    assert!(app.dialog.is_none());

    app.navigate(Target::IntentProblem(project, ticket));
    assert_eq!(app.tabs[app.active_tab - 1].phase_log, Some("intent"));
    let text = draw(&mut app);
    assert!(text.iter().any(|line| line == reason), "{text:?}");
    assert!(text.iter().any(|line| line == retry), "{text:?}");
    assert!(app.dialog.is_none());
}

fn opencode_indicator(ctx: &egui::Context) -> (egui::Rect, bool) {
    ctx.data(|d| d.get_temp(egui::Id::new("test-opencode-working"))).unwrap()
}

#[test]
fn opencode_points_stay_visible_after_work_and_archived_errors_are_readable() {
    let mut app = fixture();
    app.online = true;
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    app.open_session(app.settings.project.unwrap(), command);
    let ctx = app.backend.context().clone();
    let time = std::cell::Cell::new(0.0);
    let frame = |app: &mut App, events| {
        time.set(time.get() + 0.25);
        ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 700.0))),
            events, time: Some(time.get()), ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            crate::conversation::show_transcript_dialog(ctx);
        })
    };
    let _ = frame(&mut app, vec![]);
    let _ = frame(&mut app, vec![]);
    let (dots, active) = opencode_indicator(&ctx);
    assert!(active);
    let progress = Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress.take();
    let _ = frame(&mut app, vec![]);
    assert_eq!(opencode_indicator(&ctx), (dots, true), "Missing progress does not prove completion");
    Arc::make_mut(app.snapshot.as_mut().unwrap()).commands[0].agent_progress = progress;
    let message = |sequence, body| Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence, message: body,
    });
    app.tabs[0].archives.insert(command, vec![
        message(1, json!({"id":"old-end","type":"idle","outcome":"succeeded"})),
        message(2, json!({"id":"current-prompt","type":"user","text":"Continue"})),
        message(3, json!({"id":"patch","type":"assistant","content":[
            {"type":"tool","name":"patch","state":{"status":"streaming"}}
        ]})),
    ]);
    let mut text = vec![];
    for shape in frame(&mut app, vec![]).shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|s| s == &format!("+ {}", crate::tr!("1 Änderung"))), "{text:?}");
    assert!(!text.iter().any(|s| s.starts_with("$ patch")), "{text:?}");
    assert_eq!(opencode_indicator(&ctx), (dots, true));
    app.tabs[0].archives.get_mut(&command).unwrap().extend([
        message(4, json!({"id":"empty","type":"assistant","content":[]})),
        message(5, json!({"id":"error","type":"assistant","error":{
            "message":"Model provider rejected the request (HTTP 200)",
            "response":{"body":"RAW_GATEWAY_JSON"}
        }})),
        message(6, json!({"id":"end","type":"idle","outcome":"failed"}))
    ]);
    let mut text = vec![];
    let output = frame(&mut app, vec![]);
    assert_eq!(opencode_indicator(&ctx), (dots, false));
    assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Rect(rect)
        if dots.contains_rect(rect.rect) && rect.rect.size() == egui::Vec2::splat(3.0)
            && rect.fill == egui::Color32::from_rgb(48, 64, 102))).count(), 8);
    for shape in &output.shapes { shape_text(&shape.shape, &mut text); }
    assert!(text.iter().any(|s| s.contains("ChatGPT hat keinen Model-Stream geliefert")), "{text:?}");
    assert!(!text.iter().any(|s| s.contains("RAW_GATEWAY_JSON")), "{text:?}");
    assert!(!text.iter().any(|s| s.contains("Noch kein Nachrichtentext") || s.contains("Ausführung mit Fehler beendet")));

    let click_label = |app: &mut App, output: &egui::FullOutput, label: &str| {
        let (pos, clip) = output.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some((t.pos + t.galley.size() * 0.5, s.clip_rect)),
            _ => None,
        }).unwrap_or_else(|| panic!("Missing {label}"));
        assert!(clip.contains(pos), "{label}: {pos:?} outside {clip:?}");
        for event in click_events(pos) { frame(app, vec![event]); }
        frame(app, vec![])
    };
    let notice = text.iter().find(|s| s.contains("ChatGPT hat keinen Model-Stream geliefert")).unwrap().clone();
    let details = click_label(&mut app, &output, &notice);
    let mut text = vec![];
    for shape in details.shapes { shape_text(&shape.shape, &mut text); }
    let header = text.iter().position(|s| s == crate::tr!("Technische Details"))
        .unwrap_or_else(|| panic!("Missing technical details dialog: {text:?}"));
    assert!(text[header + 1..].iter().any(|s| s.contains("Model provider rejected the request (HTTP 200)")
        && s.contains("body: RAW_GATEWAY_JSON")), "Original native errors remain readable: {text:?}");
}

#[test]
fn completed_intent_shows_its_result_without_the_followup_working_indicator() {
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    let root = command.id;
    let mut followup = command.clone();
    followup.id = CommandId::new();
    followup.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root, previous_command_id: root,
    });
    followup.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    let followup_id = followup.id;
    let answer = "Die vereinbarte Änderung ist umgesetzt.";
    // The terminal result can arrive before the final archive page, and the
    // cached progress can still say Running.
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    command.state = CommandState::Succeeded;
    command.result = Some(CommandOutput::Agent { agent: AgentProgress {
        phase: AgentPhase::Succeeded, summary: answer.into(),
        ..command.agent_progress.clone().unwrap()
    }});
    snapshot.commands.push(followup);
    app.open_intent_execution(project, root, root);
    let ctx = app.backend.context().clone();
    let frame = |app: &mut App| {
        let output = ctx.run(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 850.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx));
        let mut text = Vec::new();
        for shape in output.shapes { shape_text(&shape.shape, &mut text); }
        text
    };
    let text = frame(&mut app);
    assert!(!text.iter().any(|s| s == crate::tr!("Abgeschlossen")), "{text:?}");
    assert!(text.iter().any(|s| s == answer), "{text:?}");
    assert!(!opencode_indicator(&ctx).1);
    app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"answer","type":"assistant","finish":"stop","text":answer}),
    })]);
    app.tabs[0].archives.insert(followup_id, vec![Arc::new(ArchivedMessage {
        sequence: 2, sample_revision: 1, captured_unix_ms: 2,
        message: json!({"id":"followup-input","type":"user","text":"Ein weiterer Prompt derselben Session"}),
    })]);
    let text = frame(&mut app);
    // The sidebar is hidden; only the archived answer should be shown.
    assert_eq!(text.iter().filter(|s| s.as_str() == answer).count(), 1, "{text:?}");
    assert!(text.iter().any(|s| s == "Ein weiterer Prompt derselben Session"), "{text:?}");
    assert!(!text.iter().any(|s| s == "Gesamte Session anzeigen"));

    app.open_session(project, root);
    let _ = frame(&mut app);
    assert!(opencode_indicator(&ctx).1);
    app.tabs[0].statuses.insert(followup_id, ArchiveStatus {
        session_id: agent_session_id(root), revision: 1, captured_unix_ms: 1, final_scan_complete: true,
    });
    let _ = frame(&mut app);
    assert!(!opencode_indicator(&ctx).1);
}

#[test]
fn published_intent_opens_the_implementer_history_and_can_page_back() {
    use crate::backend::{ArchiveRead, Event};
    let mut app = fixture();
    let project = app.settings.project.unwrap();
    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.questions.clear();
    let root = s.commands[0].id;
    s.commands[0].state = CommandState::Succeeded;
    s.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    for n in 1..10 {
        let mut command = s.commands[0].clone();
        command.id = CommandId::new();
        command.created_unix_ms = n;
        command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: root, previous_command_id: s.commands.last().unwrap().id,
        });
        s.commands.push(command);
    }
    let mut delivery = s.commands[0].clone();
    delivery.id = CommandId::new();
    let last = s.commands.last_mut().unwrap();
    let source = last.id;
    let mut source_result = last.agent_progress.clone().unwrap();
    source_result.summary = format!("{PUBLICATION_PREPARED_PREFIX}\nSnapshot für den Review gesichert.\n\nAgentenergebnis:\nAntwort aus Ausführung 10.");
    last.result = Some(CommandOutput::Agent { agent: source_result });
    let spec = delivery.agent_spec.as_mut().unwrap();
    spec.role = MERGER_ROLE.into();
    spec.prompt = format!("{DIRECT_MERGE_PREFIX}{source}");
    let mut agent = delivery.agent_progress.clone().unwrap();
    agent.summary = format!("{PUBLICATION_CONFIRMED_PREFIX}\nGeprüfter Snapshot auf dem Zielbranch bestätigt.");
    delivery.result = Some(CommandOutput::Agent { agent });
    s.tickets[0].execution_command = Some(delivery.id);
    s.tickets[0].status = TicketState::Done;
    let ticket = s.tickets[0].id;
    let executions = s.commands.iter().map(|c| c.id).collect::<Vec<_>>();
    s.commands.push(delivery.clone());
    assert!(session_intents(s, root, None).iter().any(|t| t.id == ticket),
        "The published Intent belongs in the original session, not just in the Merger run");

    app.task_filter = TaskBucket::Archive.index();
    let ctx = app.backend.context().clone();
    let input = |events| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 1080.0))),
        events, ..Default::default()
    };
    let render = |app: &mut App, events| {
        let mut text = vec![];
        for shape in ctx.run(input(events), |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        }).shapes {
            shape_text(&shape.shape, &mut text);
        }
        text
    };
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let card = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-card", ticket)))).unwrap();
    let pos = card.left_center() + egui::vec2(6.0, 0.0);
    let _ = render(&mut app, click_events(pos));
    assert!(app.dialog.is_none());
    assert_eq!(app.tabs[app.active_tab - 1].root, root);
    assert_eq!(app.tabs[0].selected_execution, None);
    let before_archive = render(&mut app, vec![]);
    assert!(before_archive.iter().any(|s| s == "Antwort aus Ausführung 10."), "{before_archive:?}");
    assert!(!before_archive.iter().any(|s| s.contains(PUBLICATION_PREPARED_PREFIX)), "{before_archive:?}");

    app.tabs[0].next_poll = std::time::Instant::now();
    app.poll_tabs();
    for (index, &id) in executions.iter().rev().enumerate() {
            if index > 0 { app.load_older_archive(0); }
            assert_eq!(app.tabs[0].loading.len(), 1);
            let (request, mode) = app.tabs[0].loading[&id];
            assert_eq!(mode, if index == 0 { ArchiveRead::Latest } else { ArchiveRead::Older(None) });
            let sequence = 1 + executions.iter().position(|c| *c == id).unwrap() as u64;
            app.backend.emit_for_test(Event::Archive(id, request, mode, Ok(Box::new(ArchiveWindow {
                status: Some(ArchiveStatus { session_id: agent_session_id(root), revision: 1,
                    captured_unix_ms: sequence, final_scan_complete: true }),
                entries: vec![ArchivedMessage { sequence, sample_revision: 1, captured_unix_ms: sequence,
                    message: json!({"id":format!("msg_{sequence}"),"type":"assistant","finish":"stop",
                        "text":format!("Antwort aus Ausführung {sequence}."),
                        "model":{"id":"gpt-test"}, "time":{"created":0,"completed":4200},
                        "tokens":{"output":181}}) }],
                next_after: sequence, next_before: None, latest_sequence: sequence, more_newer: false, positions: Default::default(),order_pending:false,
            }))));
        app.receive();
    }
    assert_eq!(app.tabs[0].archives.len(), executions.len());
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    assert!(app.dialog.is_none());
    assert_eq!(app.active_tab, 1);
    for _ in 0..3 { let _ = render(&mut app, vec![]); }
    let text = render(&mut app, vec![]);
    for sequence in 1..=executions.len() {
        assert!(text.contains(&format!("Antwort aus Ausführung {sequence}.")), "{text:?}");
    }
    assert!(text.iter().any(|s| s.starts_with("gpt-test · 4.2s · ") && s.ends_with(" · Worktree integriert")), "{text:?}");
    assert!(!text.iter().any(|s| s.contains(PUBLICATION_CONFIRMED_PREFIX)), "{text:?}");
    assert!(app.session_prompts.contains_key(&root));
    assert_eq!(ctx.data(|d| d.get_temp::<bool>(egui::Id::new(("test-session-prompt-enabled", root)))), Some(false),
        "A server without discussion-prompt support cannot accept a prompt from the archive");
    assert!(app.settings.pending.is_empty());

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    let mut merger = delivery.clone();
    merger.id = CommandId::new();
    merger.agent_spec.as_mut().unwrap().prompt = format!("{MERGE_PARENT_PREFIX}{}\nResolve conflict", delivery.id);
    s.tickets[0].execution_command = Some(merger.id);
    s.commands.push(merger);
    assert_eq!(task_session_command(s, &s.tickets[0]).unwrap().id, source);
    assert!(!can_prompt_session(s, project, root));
    let text = render(&mut app, vec![]);
    assert!(!text.iter().any(|s| s.contains("braucht weitere Arbeit einen neuen Intent")), "{text:?}");

    app.view_intent_run(ticket, Some(source));
    assert_eq!(app.tabs[0].selected_execution, Some(source));
    app.view_intent(ticket);
    assert_eq!(app.tabs[0].selected_execution, None);

    let s = Arc::make_mut(app.snapshot.as_mut().unwrap());
    s.tickets[0].status = TicketState::RecoveryQueued;
    s.tickets[0].routing_note = INTEGRATION_CHECKOUT_BLOCKED_NOTE.into();
    let Some(CommandOutput::Agent { agent }) = &mut s.commands.last_mut().unwrap().result else { panic!("Missing Merger result") };
    agent.summary = format!("{PUBLICATION_BLOCKED_PREFIX}\n{LOCAL_PUBLICATION_OVERLAP}: test.rs");
    assert_eq!(task_session_command(s, &s.tickets[0]).unwrap().id, source);
    let merger = s.commands.last().unwrap().id;
    app.view_intent(ticket);
    assert!(app.dialog.is_none());
    assert_eq!(app.tabs[app.active_tab - 1].selected_execution, Some(merger));
    let request = app.next_request;
    let _ = render(&mut app, vec![]);
    app.backend.emit_for_test(Event::Request(request, Ok(json!(TaskHistoryPage {
        entries: vec![TaskHistoryEntry {
            sequence: 1, created_unix_ms: 1, message: "Integration blockiert: test.rs".into(),
             level: TaskHistoryLevel::Error, command_id: Some(merger), factory_order: None, log: None,
        }],
        next_before: None,
    }))));
    app.receive();
    let text = render(&mut app, vec![]);
    assert!(text.iter().any(|s| s.contains("test.rs")), "{text:?}");
    assert!(!text.iter().any(|s| s.contains(PUBLICATION_BLOCKED_PREFIX)
        || s.contains("Änderungen liegen im Worktree, nicht im Zielbranch.")), "{text:?}");
}

#[test]
fn copying_transcript_text_and_escape_outside_the_composer_leave_the_running_chat_alone() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    snapshot.commands[0].state = CommandState::Accepted;
    snapshot.commands[0].agent_progress.as_mut().unwrap().phase = AgentPhase::Running;
    snapshot.server_capabilities.push(SESSION_CHAT_CAPABILITY.into());
    let root = snapshot.commands[0].id;
    snapshot.manual_sessions.push(root);
    app.open_session(app.settings.project.unwrap(), root);
    let response = "Copy this response";
    app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"reply","type":"assistant","text":response}),
    })]);
    let ctx = app.backend.context().clone();
    let mut time = 0.0;
    let mut draw = |app: &mut App, events| {
        time += 0.1;
        ctx.run(egui::RawInput { time: Some(time), events,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0))),
            ..Default::default()
        }, |ctx| app.update(ctx))
    };
    draw(&mut app, vec![]);
    app.session_prompts.get_mut(&root).unwrap().draft.prompt = "Retain my draft".into();
    let output = draw(&mut app, vec![]);
    let rect = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == response =>
            Some(text.galley.rect.translate(text.pos.to_vec2())),
        _ => None,
    }).expect("visible response");
    let start = rect.left_center() + egui::vec2(1.0, 0.0);
    let end = rect.right_center();
    let press = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    draw(&mut app, vec![egui::Event::PointerMoved(start), press(start, true)]);
    draw(&mut app, vec![egui::Event::PointerMoved(end)]);
    draw(&mut app, vec![press(end, false)]);
    let output = draw(&mut app, vec![egui::Event::Key {
        key: egui::Key::C, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::CTRL,
    }, egui::Event::Copy]);
    assert!(output.platform_output.commands.iter().any(|command| matches!(command,
        egui::OutputCommand::CopyText(text) if text.contains("this response"))));
    for _ in 0..2 {
        draw(&mut app, crate::native::enter_key_events(
            sdl3::keyboard::Keycode::Escape, sdl3::keyboard::Mod::NOMOD, false));
    }
    assert!(app.settings.pending.is_empty());
    assert!(!crate::session_interrupt::hint(&ctx));
    assert_eq!(app.session_prompts[&root].draft.prompt, "Retain my draft");
}

#[test]
fn opencode_selects_past_both_viewport_edges_without_drag_scrolling_inside() {
    let press = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    for sign in [-1.0, 1.0] {
        let mut app = fixture();
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        snapshot.questions.clear();
        snapshot.commands[0].state = CommandState::Succeeded;
        let root = snapshot.commands[0].id;
        app.open_session(app.settings.project.unwrap(), root);
        app.tabs[0].follow = false;
        app.tabs[0].scroll_to_end = false;
        let marker = |n| format!("Selection-line-{n:03}");
        app.tabs[0].archives.insert(root, (1..=140).map(|n| Arc::new(ArchivedMessage {
            sequence: n, sample_revision: 1, captured_unix_ms: n,
            message: json!({"id":format!("message-{n}"),"type":"assistant","text":marker(n)}),
        })).collect());
        let ctx = app.backend.context().clone();
        let mut time = 0.0;
        let mut render = |app: &mut App, events| {
            time += 1.0 / 60.0;
            ctx.run(egui::RawInput {
                time: Some(time), events,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 550.0))),
                ..Default::default()
            }, |ctx| app.draw_shell(ctx))
        };
        render(&mut app, vec![]);
        let (id, pane) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let scroll = || egui::scroll_area::State::load(&ctx, id).unwrap();
        let mut state = scroll();
        state.offset.y = 1850.0;
        state.store(&ctx, id);
        let output = render(&mut app, vec![]);
        let (_, start, line) = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => {
                let line: u64 = text.galley.text().strip_prefix("Selection-line-")?.parse().ok()?;
                let pos = text.galley.rect.translate(text.pos.to_vec2()).center();
                pane.contains(pos).then_some(((pos.y - pane.center().y).abs(), pos, line))
            }
            _ => None,
        }).min_by(|a, b| a.0.total_cmp(&b.0)).expect("visible selectable label");
        let inside = start + egui::vec2(0.0, sign * 30.0);
        render(&mut app, vec![egui::Event::PointerMoved(start)]);
        let original = scroll().offset.y;
        render(&mut app, vec![press(start, true)]);
        render(&mut app, vec![egui::Event::PointerMoved(inside)]);
        assert_eq!(scroll().offset.y, original, "selecting inside must not pan the viewport");
        let edge = if sign < 0.0 { pane.top() } else { pane.bottom() };
        let outside = egui::pos2(start.x, edge + sign * 60.0);
        render(&mut app, vec![egui::Event::PointerMoved(outside)]);
        for _ in 0..95 { render(&mut app, vec![]); }
        assert!((scroll().offset.y - original) * sign > pane.height(), "continuous edge scroll ({sign})");
        render(&mut app, vec![press(outside, false)]);
        let stopped = scroll().offset.y;
        let output = render(&mut app, vec![egui::Event::Copy]);
        assert_eq!(scroll().offset.y, stopped, "auto-scroll must stop on release");
        let copied = output.platform_output.commands.iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.as_str()),
            _ => None,
        }).expect("selection is still copyable after the anchor has scrolled out of view");
        for distance in [1, 16] {
            let expected = marker((line as i64 + sign as i64 * distance) as u64);
            assert!(copied.contains(&expected), "missing {expected} for {sign}: {copied:?}");
        }
    }
}

#[test]
fn opencode_tool_calls_open_details_from_the_expanded_transcript() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    app.open_session(app.settings.project.unwrap(), root);
    app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"tools","type":"assistant","content":(1..=30).map(|i| json!({
            "type":"tool","callId":format!("call-{i}"),"name":"bash","state":{"status":"completed",
                "input":{"command":format!("command-{i}")},"output":format!("detailed output {i}")}
        })).collect::<Vec<_>>()}),
    })]);
    let ctx = app.backend.context().clone();
    let render = |app: &mut App, events| ctx.run(egui::RawInput {
        events,
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 720.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    let text_rect = |output: &egui::FullOutput, suffix: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text().ends_with(suffix) =>
            Some(text.galley.rect.translate(text.pos.to_vec2())),
        _ => None,
    });
    render(&mut app, vec![]);
    let collapsed = render(&mut app, vec![]);
    let header = text_rect(&collapsed, "+ 30 Befehle").expect("collapsed group").center();
    render(&mut app, click_events(header));
    render(&mut app, vec![]);
    let expanded = render(&mut app, vec![]);
    let call = text_rect(&expanded, "bash command-30").expect("last tool row").center();
    let press = |pressed| egui::Event::PointerButton {
        pos: call, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    render(&mut app, vec![egui::Event::PointerMoved(call)]);
    render(&mut app, vec![press(true)]);
    render(&mut app, vec![press(false)]);
    let details = render(&mut app, vec![]);
    assert!(text_rect(&details, "detailed output 30").is_some(), "click must open the selected call's detail dialog");
}

#[test]
fn opening_opencode_activity_reveals_its_end_without_jumping_to_the_latest_message() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    app.open_session(app.settings.project.unwrap(), root);
    app.tabs[0].archives.insert(root, [
        json!({"id":"tool","type":"assistant","content":(1..=30).map(|i| json!({
            "type":"tool","name":"bash","state":{"status":"completed","input":{"command":format!("check-{i}")},
            "output":format!("{}End of tool output {i}", "Tool output line\n".repeat(15))},
        })).collect::<Vec<_>>()}),
        json!({"id":"later","type":"assistant","text":format!("{}Newest message", "Later text.\n\n".repeat(6))}),
    ].into_iter().enumerate().map(|(i, message)| Arc::new(ArchivedMessage {
        sequence: i as u64 + 1, sample_revision: 1, captured_unix_ms: i as u64, message,
    })).collect());
    let ctx = app.backend.context().clone();
    let mut time = 0.0;
    let mut render = |app: &mut App, events| {
        time += 1.0 / 60.0;
        ctx.run(egui::RawInput {
            time: Some(time), events,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 620.0))),
            ..Default::default()
        }, |ctx| app.draw_shell(ctx))
    };
    let text_rect = |output: &egui::FullOutput, suffix: &str| output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text().ends_with(suffix) => Some(text.galley.rect.translate(text.pos.to_vec2())),
        _ => None,
    });
    render(&mut app, vec![]);
    let collapsed = render(&mut app, vec![]);
    let click = text_rect(&collapsed, "+ 30 Befehle").expect("collapsed activity group").center();
    let press = |pos, pressed| egui::Event::PointerButton {
        pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE,
    };
    render(&mut app, vec![egui::Event::PointerMoved(click)]);
    render(&mut app, vec![press(click, true)]);
    render(&mut app, vec![press(click, false)]);
    render(&mut app, vec![]);
    let expanded = render(&mut app, vec![]);
    let (_, pane) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
    let end = text_rect(&expanded, "bash check-30").expect("last compact call").bottom();
    assert!(end <= pane.bottom() && end >= pane.bottom() - 40.0, "tool end at {end}, viewport {pane:?}");
    assert!(text_rect(&expanded, "Newest message").is_none_or(|rect| rect.top() >= pane.bottom()));
    assert!(!app.tabs[0].follow);
}

#[test]
fn opencode_long_factory_prompt_keeps_manual_scroll_position() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.commands[0].agent_spec.as_mut().unwrap().role = "reviewer".into();
    snapshot.tickets[0].execution_command = Some(root);
    let ticket = snapshot.tickets[0].id;
    app.view_intent_run(ticket, Some(root));
    let prompt = format!("You are the YoloForge Reviewer.\n{}\nEvidence:\n{}",
        "Review the current intent against the supplied report and snapshot.\n".repeat(90),
        serde_json::to_string_pretty(&json!({"latest_implementer_report": {
            "text": "Implemented the current intent.\n".repeat(220),
            "snapshot_diff": "diff --git a/file.rs b/file.rs\n+fn example() {}\n".repeat(80)
        }})).unwrap());
    app.tabs[0].archives.insert(root, vec![
        Arc::new(ArchivedMessage { sequence: 1, sample_revision: 1, captured_unix_ms: 1,
            message: json!({"id":agent_message_id(root),"type":"user","text":prompt}) }),
        Arc::new(ArchivedMessage { sequence: 2, sample_revision: 1, captured_unix_ms: 2,
            message: json!({"id":"review-answer","type":"assistant","text":"Approved"}) }),
    ]);
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..5 { let _ = draw(&mut app, vec![]); }
    let header = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-native-factory-prompt"))).unwrap();
    let _ = draw(&mut app, click_events(header.center()));
    for _ in 0..40 { let _ = draw(&mut app, vec![]); }
    let (id, pane) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
    assert!(!app.tabs[0].follow, "opening a prompt must stop following the transcript tail");
    let opened_offset = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
    for _ in 0..5 {
        let _ = draw(&mut app, vec![]);
        assert!((egui::scroll_area::State::load(&ctx, id).unwrap().offset.y - opened_offset).abs() < 1.0,
            "opening the prompt must not alternate between the transcript start and end");
    }
    let _ = draw(&mut app, vec![
        egui::Event::PointerMoved(pane.center()),
        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -900.0), modifiers: egui::Modifiers::NONE },
    ]);
    for _ in 0..40 { let _ = draw(&mut app, vec![]); }
    let offset = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
    assert!(offset > 500.0, "long prompt must scroll down, got {offset}");
    for _ in 0..20 {
        let _ = draw(&mut app, vec![]);
        let current = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
        assert!((current - offset).abs() < 1.0, "reading position jumped: {offset} -> {current}");
    }
    // Read through the entire prompt in both directions, crossing virtual rows.
    for direction in [1.0, -1.0] {
        for _ in 0..12 {
            let before = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
            let _ = draw(&mut app, vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, direction * 300.0),
                modifiers: egui::Modifiers::NONE,
            }]);
            for _ in 0..40 { let _ = draw(&mut app, vec![]); }
            let after = egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
            assert!((before - after) * direction >= -1.0, "scroll reversed: {before} -> {after}");
        }
    }
}

#[test]
fn opencode_live_growth_above_the_reader_preserves_the_visible_message() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.tickets[0].execution_command = Some(root);
    let ticket = snapshot.tickets[0].id;
    app.view_intent_run(ticket, Some(root));
    app.tabs[0].archives.insert(root, (1..=35).map(|sequence| Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence,
        message: json!({"id":format!("m{sequence}"),"type":"assistant",
            "text":format!("message {sequence}\n{}", "body\n".repeat(4))}),
    })).collect());
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events, ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..6 { draw(&mut app, vec![]); }
    let (_, viewport) = ctx.data(|data| data.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
    draw(&mut app, vec![
        egui::Event::PointerMoved(viewport.center()),
        egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 650.0), modifiers: egui::Modifiers::NONE },
    ]);
    for _ in 0..40 { draw(&mut app, vec![]); }
    assert!(!app.tabs[0].follow);
    let positions = || ctx.data(|data| data.get_temp::<Vec<(String, f32)>>(egui::Id::new("test-opencode-row-positions"))).unwrap();
    let (text, y) = positions().into_iter().next().expect("visible message");
    let entries = app.tabs[0].archives.get_mut(&root).unwrap();
    let first = Arc::make_mut(&mut entries[0]);
    first.sample_revision += 1;
    first.message["text"] = json!(format!("message 1\n{}", "new text above the reader\n".repeat(30)));
    for _ in 0..4 { draw(&mut app, vec![]); }
    let after = positions().into_iter().find(|(candidate, _)| candidate == &text).expect("same message remains visible").1;
    assert!((after - y).abs() <= 1.0, "Live content above moved the visible message: {y} -> {after}");
}

#[test]
fn opencode_transcript_wraps_long_lines_inside_the_intent_tab() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let root = snapshot.commands[0].id;
    snapshot.manual_sessions.push(root);
    snapshot.commands[0].state = CommandState::Succeeded;
    snapshot.tickets[0].execution_command = Some(root);
    let ticket = snapshot.tickets[0].id;
    app.view_intent_run(ticket, Some(root));
    let token = format!("START{}END", "x".repeat(180));
    let prose = format!("Prose {token}");
    let code = format!("thread 'tests::wraps_long_lines' panicked at {token}\nnote: run with `RUST_BACKTRACE=1`");
    let quoted_code = code.replace('\n', "\n> ");
    let tool = format!("test result: {token}\n{} 261/316", ".".repeat(130));
    let table = format!("| Name | Wert |\n| --- | --- |\n| Entry | {token} |");
    app.tabs[0].follow = false;
    app.tabs[0].show_versions = true;
    app.tabs[0].archives.insert(root, vec![Arc::new(ArchivedMessage {
        sequence: 1, sample_revision: 1, captured_unix_ms: 1,
        message: json!({"id":"long-lines","type":"assistant","parts":[
            {"type":"text","text":format!("{prose}\n\n> ```text\n> {quoted_code}\n> ```")},
            {"type":"text","text":table},
            {"type":"tool","tool":"bash","input":{"command":"cargo test"},"output":tool},
        ]}),
    })]);
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(1360.0, 1080.0), egui::vec2(820.0, 900.0)] {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        let render = |app: &mut App, events| ctx.run(egui::RawInput {
            screen_rect: Some(screen), events, ..Default::default()
        }, |ctx| {
            app.draw_shell(ctx);
            app.draw_dialog(ctx);
        });
        let _ = render(&mut app, vec![]);
        let (id, pane) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let mut state = egui::scroll_area::State::load(&ctx, id).unwrap();
        state.offset.x = 100.0;
        state.store(&ctx, id);
        let output = render(&mut app, vec![
            egui::Event::PointerMoved(pane.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(-100.0, 0.0),
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert_eq!(egui::scroll_area::State::load(&ctx, id).unwrap().offset.x, 0.0);
        let (_, pane) = ctx.data(|d| d.get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-opencode-scroll"))).unwrap();
        let submit = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-submit", root)))).unwrap();
        let background = output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.fill.r() == 0 && rect.fill.g() == 0 && rect.fill.b() == 0 && rect.fill.a() > 0
                && (rect.rect.min - pane.min).length() <= 1.0
                && rect.rect.expand(1.0).contains_rect(pane) => Some(rect.rect),
            _ => None,
        }).expect("Black transcript background");
        assert!(background.expand(1.0).contains_rect(submit),
            "Transcript and prompt actions should share a surface: {background:?}, {submit:?}");
        assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.job.text == tool)));
        for expected in [&prose, &code, &token] {
            let (text, clip) = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if &text.galley.job.text == expected => Some((text, shape.clip_rect)),
                _ => None,
            }).unwrap_or_else(|| panic!("Missing text: {expected}"));
            assert!(text.galley.rows.len() > 1, "Expected line wrap: {expected}");
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            assert!(rect.left() >= pane.left().max(clip.left()) - 1.0 && rect.right() <= pane.right().min(clip.right()) + 1.0,
                "Text {rect:?} outside pane {pane:?} / clip {clip:?}: {expected}");
        }
    }
}

#[test]
fn opencode_shows_the_last_answer_without_a_completion_status() {
    let mut app = fixture();
    let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.questions.clear();
    let command = &mut snapshot.commands[0];
    command.state = CommandState::Succeeded;
    command.agent_progress.as_mut().unwrap().phase = AgentPhase::Succeeded;
    let root = command.id;
    snapshot.manual_sessions.push(root);
    app.open_session(app.settings.project.unwrap(), root);
    app.tabs[0].archives.insert(root, (1..=30).map(|sequence| Arc::new(ArchivedMessage {
        sequence, sample_revision: 1, captured_unix_ms: sequence,
        message: json!({"id":format!("answer-{sequence}"),"type":"assistant","finish":"stop","text":format!("Antwort {sequence}")}),
    })).collect());
    let ctx = app.backend.context().clone();
    let frame = |app: &mut App| ctx.run(egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 650.0))),
        ..Default::default()
    }, |ctx| app.draw_shell(ctx));
    for _ in 0..4 { let _ = frame(&mut app); }
    let output = frame(&mut app);
    let panel = ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(("test-session-prompt-panel", root)))).unwrap();
    let (status_bottom, line_height, clip_bottom) = output.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.job.text == "Antwort 30"
            && text.pos.x >= panel.left() => {
            let height = text.galley.size().y;
            Some((text.pos.y + height, height, shape.clip_rect.bottom()))
        }
        _ => None,
    }).expect("Last answer should be visible at the bottom of the transcript");
    assert!((clip_bottom - panel.top()).abs() <= 1.0, "Transcript clip: {clip_bottom}, prompt panel: {panel:?}");
    let gap = panel.top() - status_bottom;
    assert!(gap >= line_height + 6.0, "Expected room above the prompt, got {gap} pt");
    assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
        egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Abgeschlossen"))));
}

#[test]
fn native_session_archive_renders_tools_revisions_and_long_text_without_execution_controls() {
    let mut app = fixture();
    let s = app.snapshot.clone().unwrap();
    let command = &s.commands[0];
    app.open_session(app.settings.project.unwrap(), command.session_root());
    let message = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: json!({"id":"msg_test","type":"assistant","text":"Grüße 界\n".repeat(10000),"parts":[{"type":"tool","tool":"read","input":{"path":"README.md"},"output":"Vollständige Ausgabe"}],"error":{"message":"Beispiel"}}),
    };
    app.tabs[0]
        .archives
        .insert(command.id, vec![Arc::new(message)]);
    let ctx = app.backend.context().clone();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1360.0, 900.0)] {
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ctx| app.draw_shell(ctx),
        );
        assert!(!output.shapes.is_empty());
    }
    assert!(app.settings.pending.is_empty());
    assert!(app.in_flight.is_empty());
}

#[test]
fn dialog_has_outer_clearance_and_top_right_close_keeps_the_draft() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
    let id = match &mut dialog {
        Dialog::Task(task) => {
            task.draft.prompt = "Nicht verwerfen".into();
            task.id
        }
        _ => unreachable!(),
    };
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0));
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                assert!(!dialog.show(ctx, &mut app));
            },
        ));
    }
    let rect = ctx
        .memory(|m| m.area_rect(egui::Id::new(("factory-task", id))))
        .unwrap();
    assert!(rect.left() >= 30.0 && rect.top() >= 30.0, "{rect:?}");
    assert!(
        rect.right() <= screen.right() - 30.0 && rect.bottom() <= screen.bottom() - 30.0,
        "{rect:?}"
    );
    let close_rect = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect")))
        .unwrap();
    assert!(rect.contains_rect(close_rect), "dialog {rect:?}, close {close_rect:?}");
    assert_dialog_header_ink_alignment(&output.unwrap(), rect, crate::tr!("Neue Aufgabe"));
    let position = close_rect.center();
    let mut closed = false;
    for pressed in [true, false] {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(position),
                    egui::Event::PointerButton {
                        pos: position,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                closed |= dialog.show(ctx, &mut app);
            },
        );
    }
    assert!(closed, "The top-right Phosphor X must close the dialog");
    assert_eq!(app.settings.task_drafts[0].prompt, "Nicht verwerfen");
    assert!(app.settings.pending.is_empty());
}

fn assert_dialog_header_ink_alignment(
    output: &egui::FullOutput,
    dialog: egui::Rect,
    title: &str,
) {
    let text_shape = |expected: &str| {
        output.shapes.iter().find_map(|shape| match &shape.shape {
            egui::epaint::Shape::Text(text) if text.galley.job.text == expected => Some(text),
            _ => None,
        }).unwrap()
    };
    let icon = text_shape(egui_phosphor::regular::X);
    let icon_ink = icon.galley.mesh_bounds.translate(icon.pos.to_vec2());
    let heading = text_shape(title);
    let first_line = &heading.galley.rows[0];
    let baseline = first_line.glyphs.iter().find(|glyph| !glyph.chr.is_whitespace()).unwrap().pos.y;
    let title_center = heading.pos.y + first_line.pos.y
        + (first_line.visuals.mesh_bounds.top() + baseline) / 2.0;
    let top = icon_ink.top() - dialog.top();
    let right = dialog.right() - icon_ink.right();
    assert!((top - right).abs() <= 1.0, "X padding differs: top {top}, right {right}");
    assert!((right - (crate::design::DIALOG_PADDING as f32 + 1.0)).abs() <= 1.0,
        "The visible X must align with the dialog's content edge: {right}");
    assert!((icon_ink.center().y - title_center).abs() <= 1.0,
        "X must be centered on the first line above the baseline: {icon_ink:?} vs {title_center}");
}

#[test]
fn long_dialogs_keep_their_header_and_outer_margin_inside_a_small_window() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut fields = serde_json::Map::new();
    for n in 0..50 {
        fields.insert(
            format!("Feld {n}"),
            json!("Ausführliche Beschreibung\n".repeat(10)),
        );
    }
    let title = "Langer Dialogtitel mit gut erreichbarem Schließen ".repeat(3);
    let mut dialog = Dialog::form(
        &title,
        "Sehr viele Felder müssen innerhalb des Dialogs scrollen.",
        "POST",
        "/v1/projects/setup".into(),
        serde_json::Value::Object(fields),
    );
    let id = if let Dialog::Form(form) = &dialog {
        form.id
    } else {
        unreachable!()
    };
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(820.0, 560.0));
    let mut output = None;
    for _ in 0..4 {
        output = Some(ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        ));
    }
    let rect = ctx
        .memory(|m| m.area_rect(egui::Id::new(("factory-form", id))))
        .unwrap();
    let close = ctx
        .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-dialog-close-rect")))
        .unwrap();
    assert!(
        rect.left() >= 30.0
            && rect.top() >= 30.0
            && rect.right() <= 790.0
            && rect.bottom() <= 530.0,
        "{rect:?}"
    );
    assert!(rect.contains_rect(close));
    assert_dialog_header_ink_alignment(&output.unwrap(), rect, &title);
    assert!(app.settings.pending.is_empty());
}

#[test]
fn task_dialog_does_not_scroll_when_the_default_form_fits() {
    for size in [
        egui::vec2(938.0, 470.0),
        egui::vec2(820.0, 560.0),
        egui::vec2(1360.0, 900.0),
    ] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
        let id = if let Dialog::Task(task) = &dialog {
            task.id
        } else {
            unreachable!()
        };
        for _ in 0..6 {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    dialog.show(ctx, &mut app);
                },
            );
            assert!(!output.shapes.iter().any(|shape| matches!(&shape.shape,
                egui::Shape::Text(text) if text.galley.job.text == crate::tr!("Verlauf")
            )), "New intents have no history section");
        }
        let (viewport, content) = ctx
            .data_mut(|d| {
                d.get_temp::<(egui::Rect, egui::Vec2)>(
                    egui::Id::new(("factory-task", id)).with("test-body-scroll"),
                )
            })
            .unwrap();
        assert!(
            content.y <= viewport.height() + 1.0,
            "Default task form must fit at {size:?}: content {content:?}, viewport {viewport:?}"
        );
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn long_task_prompt_uses_the_dialog_scroll_instead_of_a_nested_editor_scroll() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
    let id = if let Dialog::Task(task) = &mut dialog {
        task.draft.prompt = "Eine weitere Promptzeile\n".repeat(100);
        task.id
    } else {
        unreachable!()
    };
    for _ in 0..4 {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(820.0, 560.0),
                )),
                ..Default::default()
            },
            |ctx| {
                dialog.show(ctx, &mut app);
            },
        );
    }
    let (viewport, content) = ctx
        .data_mut(|d| {
            d.get_temp::<(egui::Rect, egui::Vec2)>(
                egui::Id::new(("factory-task", id)).with("test-body-scroll"),
            )
        })
        .unwrap();
    assert!(
        content.y > viewport.height() * 2.0,
        "The editor must grow into the dialog's single scroll area"
    );
    assert!(app.settings.pending.is_empty());
}

#[test]
fn task_dialog_backdrop_covers_window_edges() {
    for size in [egui::vec2(800.0, 600.0), egui::vec2(2000.0, 1335.0)] {
        let mut app = fixture();
        let ctx = app.backend.context().clone();
        let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
        for frame in 0..3 {
            let output = ctx.run(
                egui::RawInput { screen_rect: Some(screen), ..Default::default() },
                |ctx| { dialog.show(ctx, &mut app); },
            );
            // egui's first Area sizing pass is invisible.
            if frame == 0 { continue; }
            let backdrop = output.shapes.iter().find(|shape| matches!(
                &shape.shape,
                egui::epaint::Shape::Rect(rect)
                    if rect.rect == screen && rect.fill.r() == 0 && rect.fill.g() == 0
                        && rect.fill.b() == 0 && rect.fill.a() > 0
            )).expect("The modal must paint a full-window backdrop");
            assert!(backdrop.clip_rect.contains_rect(screen),
                "The backdrop must not be clipped at the dialog's outer margin: {:?}", backdrop.clip_rect);
        }
        assert!(app.settings.pending.is_empty());
    }
}

#[test]
fn task_dialog_grows_before_scrolling_and_keeps_actions_below_the_viewport() {
    let mut app = fixture();
    let ctx = app.backend.context().clone();
    let mut dialog = Dialog::task(app.server.clone(), app.settings.project.unwrap(), None);
    let id = if let Dialog::Task(task) = &dialog {
        task.id
    } else {
        unreachable!()
    };
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1360.0, 900.0));
    let mut previous_height = 0.0;
    let mut previous_submit_bottom: Option<f32> = None;
    for lines in [0, 12, 100] {
        if let Dialog::Task(task) = &mut dialog {
            task.draft.prompt = "Promptzeile\n".repeat(lines);
        }
        for _ in 0..8 {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    dialog.show(ctx, &mut app);
                },
            );
        }
        let modal_id = egui::Id::new(("factory-task", id));
        let rect = ctx.memory(|m| m.area_rect(modal_id)).unwrap();
        let (viewport, content) = ctx
            .data_mut(|d| d.get_temp::<(egui::Rect, egui::Vec2)>(modal_id.with("test-body-scroll")))
            .unwrap();
        assert!(
            rect.height() > previous_height + 20.0,
            "Dialog must grow with content: {lines} lines, {rect:?}"
        );
        previous_height = rect.height();
        assert!(
            rect.top() >= 30.0 && rect.bottom() <= screen.bottom() - 30.0,
            "{rect:?}"
        );
        if lines < 100 {
            assert!(
                content.y <= viewport.height() + 1.0,
                "Must use available space before scrolling: {content:?} {viewport:?}"
            );
        } else {
            assert!(content.y > viewport.height());
        }
        let submit = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-action", id, false))))
            .unwrap();
        let draft = ctx
            .data_mut(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-task-as-draft", id))))
            .unwrap();
        if let Some(bottom) = previous_submit_bottom {
            assert!((submit.bottom() - bottom).abs() < 1.0,
                "Growing prompts must not move the action row: {lines} lines, {submit:?}");
        }
        previous_submit_bottom = Some(submit.bottom());
        assert!((rect.bottom() - (screen.bottom() - design::DIALOG_OUTER_GAP)).abs() < 1.0,
            "The composer must grow upwards from the bottom margin: {rect:?}");
        assert!(submit.top()>=viewport.bottom() && draft.top()>=viewport.bottom(),"lines {lines}: submit {submit:?}, draft {draft:?}, viewport {viewport:?}, modal {rect:?}");
        assert!(rect.contains_rect(submit) && rect.contains_rect(draft));
        assert!(
            draft.right() < submit.left() && (submit.right() - (rect.right() - 24.0)).abs() < 2.0
        );
    }
    assert!(app.settings.pending.is_empty());
}
#[test]
fn automatic_progress_resolves_stale_intent_attention_without_reading_the_note() {
    let app=fixture();
    let mut snapshot=(*app.snapshot.unwrap()).clone();
    let ticket=snapshot.tickets[0].id;
    let project=snapshot.tickets[0].project_id;
    let command=snapshot.commands[0].id;
    snapshot.intent_problems=vec![IntentProblem {ticket_id:ticket,command_id:command,
        reason:"Earlier target checkout blocker".into(),solution:None,mcp:None}];
    for (state,expected) in [
        (TicketState::TargetMainPending,0),
        (TicketState::IntegrationQueued,0),
        (TicketState::SnapshotRetry,0),
        (TicketState::InProgress,0),
        (TicketState::RecoveryQueued,1),
        (TicketState::HandoffBlocked,1),
    ] {
        snapshot.tickets[0].status=state;
        snapshot.tickets[0].routing_note="An arbitrary explanation must not reopen an alert.".into();
        assert_eq!(active_intent_problems(&snapshot,project).count(),expected,"{state:?}");
    }
}
