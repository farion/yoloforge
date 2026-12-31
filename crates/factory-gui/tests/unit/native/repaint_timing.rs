use super::*;
use std::sync::Mutex;

#[path = "render_replay.rs"]
mod render_replay;

#[test]
fn buffered_swaps_do_not_double_the_animation_rate_or_delay_input() {
    let now = Instant::now();
    let mut schedule = RepaintSchedule::new(now);
    for hz in [60., 120., 144.] {
        let predicted = predicted_frame_seconds(Some(hz));
        let interval = Duration::from_secs_f32(predicted);
        let delay = Duration::from_millis(33) - interval;
        schedule.presented(now, now + Duration::from_millis(1), predicted, delay);
        assert_eq!(schedule.delay(now), Duration::from_millis(33));
        schedule.presented(now, now + interval, predicted, delay);
        assert_eq!(schedule.delay(now), Duration::from_millis(33));
        schedule.presented(now, now, predicted, Duration::ZERO);
        assert!(schedule.due(now));
    }
}

#[test]
fn clipped_activity_does_not_schedule_a_frame() {
    let ctx = egui::Context::default();
    for n in 0..5 {
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_clip_rect(egui::Rect::NOTHING);
                crate::design::navigation_row_with_activity(
                    ui,
                    "x",
                    "test",
                    false,
                    true,
                    crate::app::BLUE,
                    "working",
                );
                crate::conversation::WorkingIndicator::reserve(ui).paint(true);
                crate::conversation::paint_activity_spinner(
                    ui,
                    ui.painter(),
                    ui.next_widget_position(),
                    16.,
                    20.,
                );
            });
        });
        if n >= 2 {
            assert_eq!(
                output.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
                Duration::MAX
            );
        }
    }
}

#[test]
fn idle_window_only_schedules_pending_work() {
    let mut app = crate::tests::fixture();
    app.settings_dirty = false;
    assert_eq!(app.next_update(true), None);
    app.settings_dirty = true;
    assert_eq!(app.next_update(false), Some(app.next_save));
    app.settings_dirty = false;
    app.screenshot = Some("test.png".into());
    assert_eq!(app.next_update(false), None);
    assert_eq!(
        app.next_update(true),
        Some(app.started + Duration::from_secs(3))
    );
    app.exit_after_ms = Some(120);
    assert_eq!(
        app.next_update(false),
        Some(app.started + Duration::from_millis(120))
    );
}

#[test]
fn completed_egui_callbacks_cannot_shorten_the_post_swap_deadline() {
    for millis in [33, 50] {
        let ctx = egui::Context::default();
        let wakes = Arc::new(Mutex::new(Vec::new()));
        let received = wakes.clone();
        ctx.set_request_repaint_callback(move |info| received.lock().unwrap().push(info));
        let now = Instant::now();
        let mut schedule = RepaintSchedule::new(now);
        for frame in 0..5 {
            let started = now + Duration::from_millis(frame * 100);
            let output = ctx.run(
                egui::RawInput {
                    time: Some(frame as f64 / 10.0),
                    predicted_dt: 1.0 / 60.0,
                    ..Default::default()
                },
                |ctx| ctx.request_repaint_after(Duration::from_millis(millis)),
            );
            let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            let presented = started + Duration::from_millis(17);
            schedule.painted(presented, delay);
            for wake in wakes.lock().unwrap().drain(..) {
                schedule.wake(
                    started + wake.delay,
                    wake.current_cumulative_pass_nr,
                    ctx.cumulative_pass_nr(),
                );
            }
            if frame >= 2 {
                assert!(delay > Duration::ZERO);
                assert_eq!(
                    schedule.delay(presented),
                    delay,
                    "callbacks from the frame must not bypass its VSync completion"
                );
                assert!(!schedule.due(presented));
            }
        }
        ctx.request_repaint();
        for wake in wakes.lock().unwrap().drain(..) {
            schedule.wake(
                now,
                wake.current_cumulative_pass_nr,
                ctx.cumulative_pass_nr(),
            );
        }
        assert!(
            schedule.due(now),
            "a worker update after the frame must still wake immediately"
        );
    }
}

#[test]
fn one_windows_vsync_wait_does_not_consume_another_windows_repaint_delay() {
    let now = Instant::now();
    let mut first = RepaintSchedule::new(now);
    let mut second = RepaintSchedule::new(now);
    let delay = Duration::from_millis(17);
    first.painted(now + Duration::from_millis(16), delay);
    second.painted(now + Duration::from_millis(32), delay);
    assert!(!first.due(now + Duration::from_millis(32)));
    assert_eq!(second.delay(now + Duration::from_millis(32)), delay);
    assert!(first.due(now + Duration::from_millis(33)));
}

#[test]
fn invisible_windows_keep_state_ticks_but_do_not_require_paint_or_swap() {
    use sdl3::video::WindowFlags;
    for flags in [
        WindowFlags::HIDDEN,
        WindowFlags::MINIMIZED,
        WindowFlags::OCCLUDED,
    ] {
        assert!(!drawable(flags, (1360, 900)));
    }
    assert!(!drawable(WindowFlags::empty(), (0, 900)));
    assert!(!drawable(WindowFlags::empty(), (1360, 0)));
    assert!(
        drawable(WindowFlags::empty(), (1360, 900)),
        "visible unfocused windows must still show backend updates"
    );

    let mut app = crate::tests::fixture();
    let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
    let project = app.settings.project.unwrap();
    app.open_session(project, root);
    let ctx = app.backend.context().clone();
    let passes = ctx.cumulative_pass_nr();
    let pending = app.settings.pending.len();
    for _ in 0..4 {
        app.update_hidden();
    }
    assert_eq!(
        ctx.cumulative_pass_nr(),
        passes,
        "hidden state ticks must not run egui"
    );
    assert_eq!(app.settings.pending.len(), pending);
    assert!(
        app.settings
            .workspaces
            .iter()
            .any(|w| w.project == Some(project) && !w.tabs.is_empty()),
        "window state must still be persisted without a frame"
    );
}

#[test]
fn unfocused_windows_do_not_schedule_decorative_status_animation_frames() {
    for focused in [false, true] {
        let ctx = egui::Context::default();
        for frame in 0..5 {
            let output = ctx.run(
                egui::RawInput {
                    focused,
                    time: Some(1.0 + frame as f64 * 0.1),
                    predicted_dt: 1.0 / 60.0,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        crate::design::gear_angle(ui, true);
                        crate::conversation::WorkingIndicator::reserve(ui).paint(true);
                        crate::conversation::paint_activity_spinner(
                            ui,
                            ui.painter(),
                            ui.next_widget_position(),
                            16.0,
                            20.0,
                        );
                        crate::connection_info::pulse_color(ctx, egui::Color32::BLUE);
                        let rect = ui.available_rect_before_wrap();
                        crate::skeleton::paint(ui, rect, crate::skeleton::Kind::History);
                    });
                },
            );
            if frame >= 2 {
                let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                if focused {
                    assert!(delay < Duration::from_millis(100));
                } else {
                    assert_eq!(
                        delay,
                        Duration::MAX,
                        "background status must stay visible without an animation loop"
                    );
                }
            }
        }
    }
}
