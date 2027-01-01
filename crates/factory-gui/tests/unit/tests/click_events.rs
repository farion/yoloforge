use crate::{app::App, design, dialogs::Dialog, model::*};
use factory_core::*;
use factory_protocol::*;
use serde_json::json;
use std::sync::Arc;

#[path = "sidebar_rail.rs"]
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
    assert_hover_tooltip(
        ctx,
        pos,
        crate::tr!("Funktion deaktiviert: Serverversion inkompatibel"),
        draw,
    );
}

pub(crate) fn assert_hover_tooltip(
    ctx: &egui::Context,
    pos: egui::Pos2,
    reason: &str,
    draw: impl FnMut(Vec<egui::Event>) -> egui::FullOutput,
) {
    let text = hover_frame_text(ctx, pos, draw);
    assert!(
        text.iter().any(|line| line == reason),
        "Missing tooltip {reason:?}: {text:?}"
    );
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
    frame_text(&output)
}

fn enter_events(modifiers: egui::Modifiers) -> Vec<egui::Event> {
    [true, false]
        .into_iter()
        .map(|pressed| egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        })
        .collect()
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
        "protocol_version":factory_protocol::PROTOCOL_VERSION,"server_version":"test","boot_id":BootId::new(),"revision":1,"event_cursor":0,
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

/// Render fixtures provide completed archive reads directly instead of a backend.
pub(crate) fn complete_session_archive_reads(app: &mut App) {
    for tab in &mut app.tabs {
        tab.initialized.insert(tab.root);
        tab.initialized.extend(tab.selected_execution);
        tab.initialized.extend(tab.archives.keys().copied());
    }
}

#[test]
#[ignore = "manual replay of a bounded desktop view; no server or database access"]
fn replay_desktop_view_frame_profile() {
    #[derive(serde::Deserialize)]
    struct Replay {
        query: factory_protocol::desktop_reads::ViewQuery,
        response: factory_protocol::desktop_reads::ViewResponse,
    }
    let path =
        std::env::var("YOLOFORGE_RENDER_VIEW_FIXTURE").expect("path to captured desktop views");
    let views: Vec<Replay> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    for mut view in views {
        let project = view.query.project;
        view.query.overview_project = project;
        let mut app = fixture();
        app.settings.project = project;
        app.settings.page = Page::Overview;
        app.backend.set_desktop_scope(view.query.clone());
        app.backend
            .emit_for_test(crate::backend::Event::DesktopView(
                view.query,
                view.response,
                vec![],
            ));
        app.receive();
        let ctx = app.backend.context().clone();
        let mut layout = std::time::Duration::ZERO;
        let mut tessellation = std::time::Duration::ZERO;
        let mut last_delay = std::time::Duration::MAX;
        for frame in 0..40 {
            let started = std::time::Instant::now();
            let output = ctx.run(
                egui::RawInput {
                    time: Some(10.0 + frame as f64 / 60.0),
                    ..frame_input(egui::vec2(1440.0, 1232.0), vec![])
                },
                |ctx| {
                    app.factory_flow.observe(
                        &app.server,
                        app.snapshot.as_deref().unwrap(),
                        true,
                        frame * 1_000,
                    );
                    egui::CentralPanel::default()
                        .show(ctx, |ui| crate::overview::show(ui, &mut app));
                },
            );
            let layout_time = started.elapsed();
            last_delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let started = std::time::Instant::now();
            let _ = ctx.tessellate(output.shapes, output.pixels_per_point);
            if frame >= 8 {
                layout += layout_time;
                tessellation += started.elapsed();
            }
        }
        assert!(
            app.backend
                .desktop_query_is_current(&app.desktop_window.as_ref().unwrap().0),
            "replay must render the loaded view rather than a loading placeholder"
        );
        eprintln!("overview replay {project:?}: layout {:.3} ms, tessellation {:.3} ms, requested repaint {last_delay:?}; causes {:?}",
            layout.as_secs_f64() * 1000.0 / 32.0, tessellation.as_secs_f64() * 1000.0 / 32.0,
            ctx.repaint_causes());
    }
}

#[test]
fn image_preview_stays_above_the_opencode_tab_and_new_intent_dialog() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(640, 480, image::Rgb([0, 0, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let image = PromptImage::from_bytes("screenshot.png".into(), png.get_ref()).unwrap();
    for size in [egui::vec2(820.0, 560.0), egui::vec2(1440.0, 900.0)] {
        for opencode in [false, true] {
            let mut app = fixture();
            app.online = opencode;
            let ctx = app.backend.context().clone();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let root = app.snapshot.as_ref().unwrap().commands[0].id;
            let mut task_id = None;
            let thumbnail = if opencode {
                let snapshot = app.fixture_without_questions();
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
                let Some(Dialog::Task(task)) = &mut app.dialog else {
                    panic!("missing draft dialog")
                };
                task.draft.prompt = "Nicht abgeschickter Prompt".into();
                task.draft.images.push(image.clone());
                task_id = Some(task.id);
                format!("draft/{}", image_digest(std::slice::from_ref(&image)))
            };
            let texture = ctx.load_texture(
                "test-attachment",
                egui::ColorImage::filled([640, 480], egui::Color32::BLUE),
                Default::default(),
            );
            app.previews
                .insert(thumbnail.clone(), Some(Ok(texture.clone())));
            complete_session_archive_reads(&mut app);
            let draw = |app: &mut App, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        if opencode {
                            app.draw_shell(ctx);
                        }
                        app.draw_dialog(ctx);
                    },
                )
            };
            let rect = |id| ctx.data(|d| d.get_temp::<egui::Rect>(id)).unwrap();
            for _ in 0..2 {
                draw(&mut app, vec![]);
            }
            let click_target = egui::Id::new(("test-image-click-target", &thumbnail));
            ctx.data_mut(|d| d.remove::<egui::Rect>(click_target));
            draw(&mut app, vec![]);
            let visible = ctx
                .data(|d| d.get_temp::<egui::Rect>(click_target))
                .unwrap_or_else(|| {
                    panic!("thumbnail not visible at {size:?}, OpenCode={opencode}")
                });
            assert!(
                visible.is_positive(),
                "thumbnail has a visible click target at {size:?}, OpenCode={opencode}: {visible:?}"
            );
            draw(&mut app, click_events(visible.center()));
            assert!(
                app.image_preview.is_some(),
                "clicking the visible thumbnail opens the overlay at {size:?}, OpenCode={opencode}"
            );
            assert!(app.clipboard_image_target().is_none());
            // The original is decoded asynchronously, independently of the thumbnail.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let surface_id = egui::Id::new("test-original-image-surface");
            let output = loop {
                ctx.data_mut(|d| d.remove::<egui::Rect>(surface_id));
                let output = draw(&mut app, vec![]);
                let Some(surface) = ctx.data(|d| d.get_temp::<egui::Rect>(surface_id)) else {
                    let text = frame_text(&output);
                    panic!("Missing image surface at {size:?}, OpenCode={opencode}: {text:?}");
                };
                if output.shapes.iter().any(|entry| entry.clip_rect == surface
                    && matches!(&entry.shape, egui::Shape::Mesh(mesh) if mesh.texture_id != texture.id())) {
                    break output;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "Original image was not painted at {size:?}, OpenCode={opencode}"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            let bounds = rect(egui::Id::new("test-image-preview-bounds"));
            let close = rect(egui::Id::new("test-image-preview-close"));
            let enlarged = rect(surface_id);
            assert!(
                screen.shrink(30.0).contains_rect(bounds),
                "preview outside margins: {bounds:?}"
            );
            assert!(bounds.contains_rect(close) && bounds.contains_rect(enlarged));
            if !opencode {
                assert!(enlarged.width() > visible.width() && enlarged.height() > visible.height());
            }
            let text = frame_text(&output);
            let parent_text = if opencode {
                "Nachricht mit Bild"
            } else {
                "Nicht abgeschickter Prompt"
            };
            // The persistent composer may clip an older transcript line on a
            // small window. Its session stays visible and its archive intact.
            let parent = text
                .iter()
                .position(|line| line == parent_text)
                .or_else(|| {
                    if !opencode {
                        return None;
                    }
                    assert!(app.tabs[0].archives[&root][0]
                        .message
                        .to_string()
                        .contains(parent_text));
                    let title = &app.snapshot.as_ref().unwrap().tickets[0].title;
                    text.iter().position(|line| line == title)
                })
                .expect("parent session or draft is still drawn");
            let overlay = text
                .iter()
                .position(|line| line == &image.name)
                .expect("image title is drawn");
            assert!(
                parent < overlay,
                "the image must be painted above the parent"
            );
            if opencode {
                assert!(app.dialog.is_none());
                draw(
                    &mut app,
                    vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
                assert!(app.dialog.is_none());
                assert_eq!(
                    app.tabs[app.active_tab - 1].root,
                    root,
                    "the OpenCode tab must survive"
                );
            } else {
                draw(&mut app, click_events(close.center()));
                let Some(Dialog::Task(task)) = &app.dialog else {
                    panic!("draft dialog was closed")
                };
                assert_eq!(Some(task.id), task_id);
                assert_eq!(task.draft.prompt, "Nicht abgeschickter Prompt");
                assert_eq!(task.draft.images, vec![image.clone()]);
            }
            assert!(app.image_preview.is_none(), "only the top layer closes");
            if !opencode {
                for _ in 0..2 {
                    draw(&mut app, vec![]);
                }
                draw(&mut app, click_events(rect(click_target).center()));
                for _ in 0..2 {
                    draw(&mut app, vec![]);
                }
                assert!(app.image_preview.is_some());
                draw(&mut app, click_events(egui::pos2(10.0, 10.0)));
                assert!(
                    app.image_preview.is_none(),
                    "the backdrop closes only the image"
                );
                assert!(
                    matches!(&app.dialog, Some(Dialog::Task(task)) if Some(task.id) == task_id)
                );
                for _ in 0..2 {
                    draw(&mut app, vec![]);
                }
                let remove = rect(egui::Id::new((
                    "test-attachment-remove",
                    image.name.as_str(),
                )));
                draw(&mut app, click_events(remove.center()));
                assert!(
                    app.image_preview.is_none(),
                    "remove must not open the preview"
                );
                assert!(
                    matches!(&app.dialog, Some(Dialog::Task(task)) if task.draft.images.is_empty())
                );
            }
        }
    }
}

#[test]
fn legacy_publication_failure_stays_in_queue_and_completion_notice_is_corrected() {
    let mut app = fixture();
    let s = app.fixture_without_questions();
    let command = &mut s.commands[0];
    command.state = CommandState::Succeeded;
    let agent = command.agent_progress.as_mut().unwrap();
    agent.phase = AgentPhase::Succeeded;
    agent.summary = "Agent fertig\n\nErgebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert: Projektordner enthaelt eigene Aenderungen".into();
    command.result = Some(CommandOutput::Agent {
        agent: agent.clone(),
    });
    let ticket = &mut s.tickets[0];
    ticket.execution_command = Some(command.id);
    ticket.key = "YOLO-7".into();
    ticket.status = TicketState::IntegrationCheckoutBlocked;
    let n = Notification {
        id: 1,
        project_id: Some(ticket.project_id),
        command_id: Some(command.id),
        ticket_id: Some(ticket.id),
        question_id: None,
        title: "Aufgabe abgeschlossen".into(),
        kind: "command.updated".into(),
        created_unix_ms: 1,
        read: false,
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
    let snapshot = app.fixture_snapshot_mut();
    snapshot.server_capabilities.extend([
        MANUAL_INTENT_ACCEPTANCE_CAPABILITY.into(),
        INTENT_ACTION_CAPABILITY.into(),
        INTENT_STATE_CAPABILITY.into(),
    ]);
    let command = &mut snapshot.commands[0];
    command.agent_spec.as_mut().unwrap().role = MERGER_ROLE.into();
    command.state = CommandState::Failed;
    let ticket = &mut snapshot.tickets[0];
    ticket.status = TicketState::RecoveryQueued;
    let project = ticket.project_id;
    snapshot.intent_problems.push(IntentProblem {
        ticket_id: ticket.id,
        command_id: command.id,
        reason: "Merge fehlgeschlagen".into(),
        solution: None,
        mcp: None,
    });
    assert_eq!(
        task_bucket(snapshot, &snapshot.tickets[0]),
        TaskBucket::Current
    );
    assert_eq!(active_intent_problems(snapshot, project).count(), 1);
    snapshot.tickets[0].status = TicketState::Done;
    assert_eq!(
        task_bucket(snapshot, &snapshot.tickets[0]),
        TaskBucket::Archive
    );
    assert_eq!(
        task_display_status(snapshot, &snapshot.tickets[0]),
        crate::tr!("Abgeschlossen")
    );
    assert_eq!(active_intent_problems(snapshot, project).count(), 0);
    assert_eq!(
        intent_problems_for_status(snapshot, project, true).count(),
        1
    );
    assert_eq!(snapshot.commands[0].state, CommandState::Failed);

    snapshot.tickets[0].status = TicketState::MergerExhausted;
    let ticket = snapshot.tickets[0].id;
    let revision = snapshot.tickets[0].revision;
    app.navigate(Target::IntentProblem(project, ticket));
    assert!(
        app.dialog.is_none(),
        "The intent dialog must not hide the Inbox actions"
    );
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, events| {
        let _ = ctx.run(frame_input(egui::vec2(1360.0, 900.0), events), |ctx| {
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
    let action: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new(("test-intent-recovery-complete", ticket))))
        .unwrap();
    draw(&mut app, click_events(action.center()));
    assert!(app.settings.pending.is_empty());
    for _ in 0..3 {
        draw(&mut app, vec![]);
    }
    let confirm: egui::Rect = ctx
        .data(|d| d.get_temp(egui::Id::new("test-session-intent-action-confirm")))
        .unwrap();
    draw(&mut app, click_events(confirm.center()));
    let [pending] = app.settings.pending.as_slice() else {
        panic!("Expected exactly one pending confirmation")
    };
    assert_eq!(pending.method, "POST");
    assert_eq!(pending.path, format!("/v1/tasks/{ticket}/action"));
    assert_eq!(pending.body["action"], "accept");
    assert_eq!(pending.body["expected_revision"], json!(revision));
}

#[test]
fn intent_offers_reset_after_merger_only_with_a_compatible_runner() {
    let mut app = fixture();
    let s = app.fixture_snapshot_mut();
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
        ticket_id: ticket,
        command_id: work.id,
        reason: "Übernahme blockiert".into(),
        solution: None,
        mcp: None,
    });
    s.commands.push(merger);
    s.server_capabilities.extend([
        DRAFT_RESET_CAPABILITY.into(),
        MERGER_DRAFT_RESET_CAPABILITY.into(),
    ]);
    s.runners[0]
        .capabilities
        .push(DRAFT_RESET_CAPABILITY.into());
    app.navigate(Target::IntentProblem(project, ticket));
    let ctx = app.backend.context().clone();
    let intent_labels = |app: &mut App| {
        let output = shell_frame(app, egui::vec2(1360.0, 900.0), vec![]);
        frame_text(&output)
    };
    let reset_label = crate::tr!("Zurück zum Entwurf");
    let labels = intent_labels(&mut app);
    assert!(
        labels.iter().any(|label| label == "Übernahme blockiert"),
        "The blocker must be visible even when the runner cannot reset it"
    );
    assert!(!labels.iter().any(|label| label == reset_label));
    app.fixture_snapshot_mut().runners[0]
        .capabilities
        .push(MERGER_DRAFT_RESET_CAPABILITY.into());
    let more = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-session-more")))
        .unwrap();
    shell_frame(
        &mut app,
        egui::vec2(1360.0, 900.0),
        click_events(more.center()),
    );
    assert!(intent_labels(&mut app)
        .iter()
        .any(|label| label == reset_label));

    // Automatic Merger recovery does not offer a user action for an earlier failure.
    app.fixture_snapshot_mut().tickets[0].status = TicketState::IntegrationCheckoutBlocked;
    assert_eq!(
        active_intent_problems(app.snapshot.as_ref().unwrap(), project).count(),
        0
    );
    assert!(!intent_labels(&mut app)
        .iter()
        .any(|label| label == reset_label));
}

#[test]
fn completion_notifications_use_the_ticket_key_instead_of_the_project_name() {
    use crate::i18n::{set_language, Language};

    let mut app = fixture();
    let snapshot = app.fixture_snapshot_mut();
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
    assert_eq!(
        app.notification_label(&notification),
        "YOLO-5 abgeschlossen"
    );
    set_language(Language::English);
    assert_eq!(app.notification_label(&notification), "YOLO-5 completed");

    set_language(Language::German);
    notification.command_id = Some(CommandId::new());
    assert_eq!(
        app.notification_label(&notification),
        "YoloForge: Intent abgeschlossen"
    );
    notification.title = "Aufgabe fehlgeschlagen".into();
    assert_eq!(
        app.notification_label(&notification),
        "YoloForge: Aufgabe fehlgeschlagen"
    );
}
