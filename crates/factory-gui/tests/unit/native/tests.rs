#[test]
fn event_wait_preserves_future_deadlines_without_zero_timeout_polling() {
    for nanos in [1, 999_999, 1_000_000, 1_000_001, 8_333_333, 500_000_000] {
        let delay = Duration::from_nanos(nanos);
        let wait = event_wait_duration(delay);
        assert!(wait >= delay);
        assert!(wait - delay < Duration::from_millis(1));
        assert_eq!(wait.subsec_nanos() % 1_000_000, 0);
    }
    assert_eq!(event_wait_duration(Duration::ZERO), Duration::ZERO);
    assert_eq!(
        event_wait_duration(Duration::MAX),
        Duration::from_millis(i32::MAX as u64)
    );
}

#[test]
fn display_refresh_prediction_keeps_delayed_animation_repaints_delayed() {
    for hz in [60.0, 120.0, 144.0] {
        assert_eq!(predicted_frame_seconds(Some(hz)), 1.0 / hz);
    }
    for hz in [
        None,
        Some(0.0),
        Some(-1.0),
        Some(f32::NAN),
        Some(f32::INFINITY),
    ] {
        assert_eq!(predicted_frame_seconds(hz), 1.0 / 60.0);
    }
    let ctx = egui::Context::default();
    for frame in 0..4 {
        let input = egui::RawInput {
            time: Some(frame as f64 / 120.0),
            predicted_dt: predicted_frame_seconds(Some(120.0)),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            ctx.request_repaint_after(Duration::from_millis(16));
        });
        if frame >= 2 {
            let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            assert!(
                delay > Duration::ZERO && delay <= Duration::from_millis(16),
                "{delay:?}"
            );
        }
    }
}

use super::*;

#[test]
fn repaint_deadlines_do_not_redraw_unrelated_project_windows() {
    let now = Instant::now();
    let mut a = RepaintSchedule::new(now);
    let mut b = RepaintSchedule::new(now);
    a.painted(now, Duration::MAX);
    b.painted(now, Duration::MAX);
    for millis in 1..100 {
        let frame = now + Duration::from_millis(millis);
        a.request(frame);
        assert!(a.due(frame));
        assert!(!b.due(frame), "events for A must not redraw B");
        a.painted(frame, Duration::MAX);
    }
    assert_eq!(
        b.delay(now + Duration::from_secs(3600)),
        Duration::MAX,
        "a settled peer without deadlines stays asleep"
    );
}

#[test]
fn repaint_wakes_coalesce_and_ignore_already_rendered_passes() {
    let now = Instant::now();
    let mut schedule = RepaintSchedule::new(now);
    schedule.painted(now, Duration::MAX);
    for _ in 0..100 {
        schedule.wake(now, 7, 9);
    }
    assert!(
        !schedule.due(now),
        "old queued wakes must not create redraw loops"
    );
    schedule.wake(now + Duration::from_millis(80), 9, 9);
    schedule.wake(now + Duration::from_millis(40), 9, 10);
    schedule.wake(now + Duration::from_millis(100), 9, 10);
    assert_eq!(schedule.delay(now), Duration::from_millis(80));
    assert!(!schedule.due(now + Duration::from_millis(79)));
    assert!(schedule.due(now + Duration::from_millis(80)));
    schedule.painted(now + Duration::from_millis(80), Duration::MAX);
    assert!(!schedule.due(now + Duration::from_millis(80)));
}

#[test]
fn repaint_schedule_keeps_animation_input_and_background_wakes_responsive() {
    let now = Instant::now();
    let mut schedule = RepaintSchedule::new(now);
    assert!(schedule.due(now), "new windows need their first frame");
    schedule.painted(now, Duration::from_millis(33));
    assert_eq!(schedule.delay(now), Duration::from_millis(33));
    // A backend message can arrive while there is no native input.
    schedule.wake(now + Duration::from_millis(10), 12, 12);
    assert_eq!(schedule.delay(now), Duration::from_millis(10));
    // User input must never wait for the pending animation deadline.
    schedule.request(now);
    assert!(schedule.due(now));
    schedule.painted(now, Duration::ZERO);
    assert!(
        schedule.due(now),
        "an explicit immediate repaint stays immediate"
    );
}

#[test]
fn project_windows_open_once_activate_existing_and_ignore_current_selection() {
    let a = factory_core::ProjectId::new();
    let b = factory_core::ProjectId::new();
    let mut registry = std::collections::BTreeMap::from([(41, Some(a))]);
    assert_eq!(
        project_selection(Some(a), a, registry.iter().map(|(&id, &p)| (id, p))),
        ProjectSelection::Unchanged
    );
    assert_eq!(
        project_selection(Some(a), b, registry.iter().map(|(&id, &p)| (id, p))),
        ProjectSelection::Open(b)
    );
    registry.insert(72, Some(b));
    for _ in 0..3 {
        assert_eq!(
            project_selection(Some(a), b, registry.iter().map(|(&id, &p)| (id, p))),
            ProjectSelection::Activate(72)
        );
        assert_eq!(registry.len(), 2);
    }
    registry.remove(&72);
    assert_eq!(
        project_selection(Some(a), b, registry.iter().map(|(&id, &p)| (id, p))),
        ProjectSelection::Open(b)
    );
}

#[test]
fn project_window_selection_preserves_navigation_tabs_and_unsent_input() {
    let mut a = crate::tests::fixture();
    a.native_project_windows = true;
    let project_a = a.settings.project.unwrap();
    let project_b = factory_core::ProjectId::new();
    let root = a.snapshot.as_ref().unwrap().commands[0].session_root();
    a.open_session(project_a, root);
    a.query = "window A".into();
    a.new_task();
    let Some(crate::dialogs::Dialog::Task(task)) = &mut a.dialog else {
        panic!()
    };
    task.draft.prompt = "unsent in A".into();
    let draft_id = task.id;
    let active_tab = a.active_tab;
    let page = a.settings.page;
    a.select_project(Some(project_a));
    assert_eq!(a.project_window_request, None);
    a.select_project(Some(project_b));
    assert_eq!(a.project_window_request.take(), Some(project_b));
    let mut b = App::project_window(&egui::Context::default(), &a, project_b);
    assert_eq!(a.settings.project, Some(project_a));
    assert_eq!(a.query, "window A");
    assert_eq!(a.settings.page, page);
    assert_eq!(a.active_tab, active_tab);
    assert_eq!(a.tabs.len(), 1);
    assert!(b.tabs.is_empty());
    assert!(b.dialog.is_none());
    assert!(b.query.is_empty());
    assert_eq!(b.settings.page, crate::model::Page::Overview);
    b.query = "window B".into();
    b.new_task();
    let Some(crate::dialogs::Dialog::Task(task)) = &mut b.dialog else {
        panic!()
    };
    task.draft.prompt = "unsent in B".into();
    assert_ne!(task.id, draft_id);
    let data = DesktopData::new(&a, 41);
    data.enter(&mut b);
    assert_eq!(b.query, "window B");
    assert_eq!(b.settings.project, Some(project_b));
    let Some(crate::dialogs::Dialog::Task(task)) = &a.dialog else {
        panic!()
    };
    assert_eq!(task.draft.prompt, "unsent in A");
    let Some(crate::dialogs::Dialog::Task(task)) = &b.dialog else {
        panic!()
    };
    assert_eq!(task.draft.prompt, "unsent in B");
    // The initial snapshot is immutable shared data; view-local updates use COW.
    assert!(Arc::ptr_eq(
        a.snapshot.as_ref().unwrap(),
        b.snapshot.as_ref().unwrap()
    ));
    Arc::make_mut(b.snapshot.as_mut().unwrap()).tickets.clear();
    assert!(!a.snapshot.as_ref().unwrap().tickets.is_empty());
}

#[test]
fn project_windows_share_settings_and_request_ids_without_retrying_peer_writes() {
    let mut a = crate::tests::fixture();
    let mut b = App::project_window(
        &egui::Context::default(),
        &a,
        factory_core::ProjectId::new(),
    );
    let mut data = DesktopData::new(&a, 41);
    a.settings.task_keep_open = true;
    a.in_flight.insert(a.next_request);
    a.next_request += 1;
    data.leave(&a, 41);
    data.enter(&mut b);
    assert!(b.settings.task_keep_open);
    assert_eq!(b.next_request, a.next_request);
    assert_eq!(b.in_flight, a.in_flight);
    let b_request = b.next_request;
    b.in_flight.insert(b_request);
    b.next_request += 1;
    data.leave(&b, 72);
    data.close(41);
    data.enter(&mut b);
    assert_eq!(b.in_flight, std::collections::BTreeSet::from([b_request]));
    assert_eq!(data.next_request, b_request + 1);
}

#[test]
fn project_window_close_persists_input_without_chat_or_intent_lifecycle_requests() {
    let mut app = crate::tests::fixture();
    let snapshot = app.snapshot.clone().unwrap();
    app.new_task();
    let Some(crate::dialogs::Dialog::Task(task)) = &mut app.dialog else {
        panic!()
    };
    task.draft.prompt = "keep this when closing".into();
    let project = task.draft.project;
    app.persist_window_drafts();
    assert!(app.dialog.is_none());
    assert!(app
        .settings
        .task_drafts
        .iter()
        .any(|draft| draft.project == project && draft.prompt == "keep this when closing"));
    assert!(
        app.settings.pending.is_empty(),
        "closing must not cancel, delete or finish server work"
    );
    assert!(Arc::ptr_eq(app.snapshot.as_ref().unwrap(), &snapshot));
}

#[test]
fn project_window_events_target_only_their_sdl_id_including_close_and_focus() {
    let mut inputs = std::collections::BTreeMap::from([
        (41, NativeInput::default()),
        (72, NativeInput::default()),
    ]);
    let events = [
        Event::TextInput {
            timestamp: 0,
            window_id: 72,
            text: "B".into(),
        },
        Event::DropBegin {
            timestamp: 0,
            window_id: 41,
        },
        Event::Window {
            timestamp: 0,
            window_id: 72,
            win_event: WindowEvent::FocusGained,
        },
        Event::Window {
            timestamp: 0,
            window_id: 72,
            win_event: WindowEvent::CloseRequested,
        },
        Event::TextInput {
            timestamp: 0,
            window_id: 999,
            text: "stale".into(),
        },
    ];
    let mut closed = Vec::new();
    for event in events {
        let id = match window_event_target(&event) {
            WindowEventTarget::Close(id) => {
                closed.push(id);
                continue;
            }
            WindowEventTarget::Input(id) => id,
            _ => continue,
        };
        let Some(input) = inputs.get_mut(&id) else {
            continue;
        };
        input.event(&event, id, 1.0);
    }
    assert_eq!(
        window_event_target(&Event::Quit { timestamp: 0 }),
        WindowEventTarget::Quit
    );
    assert_eq!(closed, [72]);
    assert!(inputs[&41].dragging);
    assert!(!inputs[&72].dragging);
    assert!(!inputs[&41]
        .raw
        .events
        .iter()
        .any(|e| matches!(e, egui::Event::Text(_))));
    assert!(inputs[&72]
        .raw
        .events
        .contains(&egui::Event::Text("B".into())));
    assert!(inputs[&72]
        .raw
        .events
        .contains(&egui::Event::WindowFocused(true)));
}

fn wheel(x: f32, y: f32, direction: sdl3::mouse::MouseWheelDirection) -> Event {
    Event::MouseWheel {
        timestamp: 0,
        window_id: 1,
        which: 0,
        x,
        y,
        direction,
        mouse_x: 0.0,
        mouse_y: 0.0,
        integer_x: 0,
        integer_y: 0,
    }
}

#[test]
fn native_wheel_translates_both_axes_and_preserves_fractional_motion() {
    use sdl3::mouse::MouseWheelDirection::{Flipped, Normal};
    for (x, y) in [
        (1.0, 0.0),
        (-1.0, 0.0),
        (0.0, 1.0),
        (0.0, -1.0),
        (0.25, -0.5),
        (-0.25, 0.5),
        (0.0, 0.0),
    ] {
        for (direction, sign) in [(Normal, 1.0), (Flipped, -1.0)] {
            let mut input = NativeInput::default();
            input.raw.modifiers = egui::Modifiers::SHIFT;
            input.event(&wheel(x, y, direction), 1, 2.0);
            assert_eq!(
                input.raw.events,
                [egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(-x * sign, y * sign),
                    modifiers: egui::Modifiers::SHIFT,
                }],
                "SDL {direction:?}, ({x}, {y})"
            );
        }
    }
    let mut input = NativeInput::default();
    input.event(&wheel(1.0, -1.0, Normal), 2, 1.0);
    assert!(
        input.raw.events.is_empty(),
        "ignore events for other windows"
    );
}

#[test]
fn native_wheel_scrolls_overview_consistently_on_both_axes() {
    use sdl3::mouse::MouseWheelDirection::{Flipped, Normal};
    for (direction, sign) in [(Normal, 1.0), (Flipped, -1.0)] {
        let mut app = crate::tests::fixture();
        app.settings.page = crate::model::Page::Overview;
        app.factory_flow.motion = false;
        let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
        let mut ticket = snapshot.tickets[0].clone();
        ticket.status = factory_core::TicketState::WaitingAcceptance;
        snapshot.tickets = (0..8)
            .map(|_| {
                let mut ticket = ticket.clone();
                ticket.id = factory_core::TicketId::new();
                ticket
            })
            .collect();
        let ctx = app.backend.context().clone();
        let draw = |app: &mut App, events| {
            crate::tests::shell_frame(app, egui::vec2(800.0, 400.0), events);
        };
        draw(&mut app, vec![]);
        let header = || {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-flow-lane", "routing"))))
                .unwrap()
        };
        let viewport = ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new("test-flow-scroll-rect")))
            .unwrap();
        let origin = header();
        for forward in [true, false] {
            let before = header();
            let amount = if forward { 2.0 } else { -2.0 };
            let mut input = NativeInput::default();
            input
                .raw
                .events
                .push(egui::Event::PointerMoved(viewport.center()));
            input.event(&wheel(amount * sign, -amount * sign, direction), 1, 1.0);
            draw(&mut app, input.raw.events);
            for _ in 0..30 {
                draw(&mut app, vec![]);
            }
            let after = header();
            if forward {
                assert!(
                    after.left() < before.left(),
                    "SDL right must scroll right ({direction:?})"
                );
                assert!(
                    after.top() < before.top(),
                    "SDL down must scroll down ({direction:?})"
                );
            } else {
                assert!(
                    after.left() > before.left(),
                    "SDL left must scroll left ({direction:?})"
                );
                assert!(
                    after.top() > before.top(),
                    "SDL up must scroll up ({direction:?})"
                );
                assert!((after.min - origin.min).length() < 1.0);
            }
        }
    }
}

#[test]
fn application_icon_has_native_rgba_pixels_and_transparency() {
    let icon = application_icon().unwrap();
    assert_eq!(icon.dimensions(), (256, 256));
    assert_eq!(icon.as_raw().len(), 256 * 256 * 4);
    assert!(icon.pixels().any(|pixel| pixel[3] == 0));
    assert!(icon.pixels().any(|pixel| pixel[3] == 255));
}

#[test]
fn native_paste_prefers_images_only_for_an_editable_task() {
    let mut app = crate::tests::fixture();
    let mut input = NativeInput::default();
    let text = || Some("Zeile 1\r\nZeile 2".into());
    assert!(input
        .paste(
            app.clipboard_image_target(),
            || panic!("No task target"),
            text
        )
        .is_none());
    assert_eq!(
        input.raw.take().events,
        [egui::Event::Paste("Zeile 1\nZeile 2".into())]
    );

    app.new_task();
    let target = app.clipboard_image_target().unwrap();
    let payload = ClipboardImage {
        name: "Zwischenablage.png",
        bytes: vec![1, 2, 3],
    };
    let result = input.paste(
        Some(target),
        || Ok(Some(payload)),
        || panic!("Do not also paste text"),
    );
    let (recipient, image) = result.unwrap();
    assert_eq!(recipient, target);
    assert_eq!(image.unwrap().bytes, [1, 2, 3]);
    assert!(input.raw.take().events.is_empty());
    assert!(input.paste(Some(target), || Ok(None), text).is_none());
    assert_eq!(
        input.raw.take().events,
        [egui::Event::Paste("Zeile 1\nZeile 2".into())]
    );

    if let Some(crate::dialogs::Dialog::Task(task)) = &mut app.dialog {
        task.read_only = true;
    }
    assert!(app.clipboard_image_target().is_none());
    if let Some(crate::dialogs::Dialog::Task(task)) = &mut app.dialog {
        task.read_only = false;
        task.request = Some(1);
    }
    assert!(app.clipboard_image_target().is_none());
}

#[test]
fn native_paste_routes_question_images_without_inserting_text() {
    let mut input = NativeInput::default();
    let target = crate::backend::AttachmentTarget::Question(factory_core::QuestionId::new());
    let payload = ClipboardImage {
        name: "answer.png",
        bytes: vec![1, 2, 3],
    };
    let (recipient, image) = input
        .paste(
            Some(target),
            || Ok(Some(payload)),
            || panic!("An image answer must not also insert clipboard text"),
        )
        .unwrap();
    assert_eq!(recipient, target);
    assert_eq!(image.unwrap().bytes, [1, 2, 3]);
    assert!(input.raw.events.is_empty());
}

#[test]
fn paste_shortcut_ignores_other_windows_and_key_repeats() {
    let command = if cfg!(target_os = "macos") {
        Mod::LGUIMOD
    } else {
        Mod::LCTRLMOD
    };
    let event = |window_id, keymod, repeat| Event::KeyDown {
        timestamp: 0,
        window_id,
        keycode: Some(Keycode::V),
        scancode: None,
        keymod,
        repeat,
        which: 0,
        raw: 0,
    };
    assert_eq!(paste_shortcut(&event(1, command, false), 1), Some(false));
    assert_eq!(
        paste_shortcut(&event(1, command | Mod::LSHIFTMOD, false), 1),
        Some(true)
    );
    assert_eq!(paste_shortcut(&event(2, command, false), 1), None);
    assert_eq!(paste_shortcut(&event(1, command, true), 1), None);
}

#[test]
fn escape_forwards_physical_presses_but_not_native_repeats() {
    let mut input = NativeInput::default();
    let down = |window_id, repeat| Event::KeyDown {
        timestamp: 0,
        window_id,
        keycode: Some(Keycode::Escape),
        scancode: None,
        keymod: Mod::NOMOD,
        repeat,
        which: 0,
        raw: 0,
    };
    // A held key can first reach this window as a repeat after a focus change.
    input.event(&down(1, true), 1, 1.0);
    input.event(&down(2, false), 1, 1.0);
    assert!(input.raw.events.is_empty());
    let up = Event::KeyUp {
        timestamp: 0,
        window_id: 1,
        keycode: Some(Keycode::Escape),
        scancode: None,
        keymod: Mod::NOMOD,
        repeat: false,
        which: 0,
        raw: 0,
    };
    for _ in 0..2 {
        input.event(&down(1, false), 1, 1.0);
        input.event(&down(1, true), 1, 1.0);
        input.event(&up, 1, 1.0);
    }
    assert_eq!(input.raw.events.len(), 4);
    for (index, event) in input.raw.events.iter().enumerate() {
        assert!(matches!(event, egui::Event::Key {
            key: egui::Key::Escape, pressed, repeat: false, modifiers, ..
        } if *pressed == (index % 2 == 0) && *modifiers == egui::Modifiers::NONE));
    }
}

#[test]
fn enter_during_ime_composition_is_not_forwarded_as_a_submit_key() {
    let mut input = NativeInput::default();
    let preedit = |text: &str| Event::TextEditing {
        timestamp: 0,
        window_id: 1,
        text: text.into(),
        start: 0,
        length: 0,
    };
    let enter = Event::KeyDown {
        timestamp: 0,
        window_id: 1,
        keycode: Some(Keycode::Return),
        scancode: None,
        keymod: Mod::NOMOD,
        repeat: false,
        which: 0,
        raw: 0,
    };
    input.event(&preedit("ka"), 1, 1.0);
    input.raw.take();
    input.event(&enter, 1, 1.0);
    input.event(
        &Event::TextInput {
            timestamp: 0,
            window_id: 1,
            text: "か".into(),
        },
        1,
        1.0,
    );
    assert_eq!(
        input.raw.take().events,
        [
            egui::Event::Ime(egui::ImeEvent::Commit("か".into())),
            egui::Event::Ime(egui::ImeEvent::Disabled),
        ]
    );

    input.event(&preedit("a"), 1, 1.0);
    input.event(&preedit(""), 1, 1.0);
    input.raw.take();
    input.event(&enter, 1, 1.0);
    assert!(matches!(
        input.raw.take().events.as_slice(),
        [egui::Event::Key {
            key: egui::Key::Enter,
            pressed: true,
            ..
        }]
    ));
}

#[test]
fn wayland_drag_enter_leave_and_multi_file_drop_reach_egui() {
    let mut input = NativeInput::default();
    input.event(
        &Event::DropBegin {
            timestamp: 0,
            window_id: 1,
        },
        1,
        1.0,
    );
    assert!(input.dragging && input.raw.hovered_files.len() == 1);
    assert!(input.raw.dropped_files.is_empty());
    input.raw.take();
    for filename in ["/tmp/Bild Grüße.png", "/tmp/Notizen.txt"] {
        input.event(
            &Event::DropFile {
                timestamp: 0,
                window_id: 1,
                filename: filename.into(),
            },
            1,
            1.0,
        );
    }
    input.event(
        &Event::DropComplete {
            timestamp: 0,
            window_id: 1,
        },
        1,
        1.0,
    );
    assert!(!input.dragging && input.raw.hovered_files.is_empty());
    assert_eq!(input.raw.dropped_files.len(), 2);
    assert_eq!(
        input.raw.dropped_files[0].path,
        Some(PathBuf::from("/tmp/Bild Grüße.png"))
    );
    assert!(input.raw.take().dropped_files.len() == 2);
    assert!(input.raw.dropped_files.is_empty());
    input.event(
        &Event::DropBegin {
            timestamp: 0,
            window_id: 1,
        },
        1,
        1.0,
    );
    input.event(
        &Event::DropComplete {
            timestamp: 0,
            window_id: 1,
        },
        1,
        1.0,
    );
    assert!(input.raw.hovered_files.is_empty() && input.raw.dropped_files.is_empty());
    input.event(
        &Event::DropBegin {
            timestamp: 0,
            window_id: 2,
        },
        1,
        1.0,
    );
    assert!(!input.dragging);
}
