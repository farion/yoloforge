use super::*;
use crate::render_profile::{Profiler, Span};

#[test]
#[ignore = "manual desktop CPU replay with simulated 60 Hz presentation, no server"]
fn desktop_cpu_replay() {
    for mode in ["idle", "active", "history", "stream", "two", "hidden"] {
        let mut windows = Vec::new();
        for id in 0..if mode == "two" { 2 } else { 1 } {
            let mut app = crate::tests::fixture();
            let ctx = app.backend.context().clone();
            if matches!(mode, "history" | "stream") {
                let root = app.snapshot.as_ref().unwrap().commands[0].session_root();
                app.open_session(app.settings.project.unwrap(), root);
                let tab = app.tabs.last_mut().unwrap();
                tab.archives.insert(root, (1..=2000).map(|sequence| Arc::new(factory_core::ArchivedMessage {
                    sequence, sample_revision: sequence, captured_unix_ms: sequence,
                    message: serde_json::json!({"id":format!("m{sequence}"),"type":"assistant",
                        "content":[{"type":"text","text":"**Result**\n\n```rust\nlet a = 42;\n```"}]}),
                })).collect());
                crate::tests::complete_session_archive_reads(&mut app);
            }
            windows.push((id, app, ctx, RepaintSchedule::new(Instant::now())));
        }
        let start = Instant::now();
        let mut next_stream = start;
        let mut capture = None;
        loop {
            let now = Instant::now();
            if now >= start + Duration::from_secs(3) {
                break;
            }
            if capture.is_none() && now >= start + Duration::from_secs(1) {
                capture = Some(Profiler::replay(now));
            }
            for (id, app, ctx, schedule) in &mut windows {
                if mode == "stream" && now >= next_stream {
                    let tab = app.tabs.last_mut().unwrap();
                    let entry =
                        Arc::make_mut(tab.archives.get_mut(&tab.root).unwrap().last_mut().unwrap());
                    entry.sequence += 1;
                    entry.message["content"][0]["text"] =
                        format!("update {}", entry.sequence).into();
                    next_stream = now + Duration::from_millis(100);
                    schedule.request(now);
                }
                if let Some(at) = app.next_update(mode != "hidden") {
                    schedule.request(at);
                }
                if !schedule.due(now) {
                    continue;
                }
                let frame = capture.as_ref().and_then(|(p, _)| p.begin());
                if mode == "hidden" {
                    app.update_hidden();
                    schedule.painted(now, Duration::MAX);
                    if let Some(frame) = frame {
                        capture
                            .as_mut()
                            .unwrap()
                            .0
                            .record_input(*id, frame.finish_as("background.total"));
                    }
                    continue;
                }
                let output = ctx.run(
                    egui::RawInput {
                        time: Some(start.elapsed().as_secs_f64()),
                        focused: *id == 0,
                        ..crate::tests::frame_input(egui::vec2(1360., 900.), vec![])
                    },
                    |ctx| {
                        app.update(ctx);
                        if *id == 0 && !matches!(mode, "idle") {
                            egui::Area::new("activity".into()).show(ctx, |ui| {
                                crate::design::gear_angle(ui, true);
                                crate::conversation::WorkingIndicator::reserve(ui).paint(true);
                            });
                        }
                    },
                );
                let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
                let shapes = output.shapes.len();
                {
                    let _stage = Span::new("tessellate");
                    std::hint::black_box(ctx.tessellate(output.shapes, output.pixels_per_point));
                }
                if let Some(frame) = frame {
                    capture.as_mut().unwrap().0.record(
                        *id,
                        mode,
                        frame.finish(),
                        shapes,
                        delay.is_zero(),
                        ctx.repaint_causes(),
                    );
                }
                schedule.painted(
                    Instant::now().max(now + Duration::from_secs_f64(1.0 / 60.0)),
                    delay,
                );
            }
            let now = Instant::now();
            let mut wait = windows
                .iter()
                .map(|w| {
                    w.3.delay(now).min(
                        w.1.next_update(mode != "hidden")
                            .map_or(Duration::MAX, |at| at.saturating_duration_since(now)),
                    )
                })
                .min()
                .unwrap();
            if mode == "stream" {
                wait = wait.min(next_stream.saturating_duration_since(now));
            }
            let stop = start + Duration::from_secs(if capture.is_none() { 1 } else { 3 });
            std::thread::sleep(wait.min(stop.saturating_duration_since(now)));
        }
        let (mut profiler, records) = capture.unwrap();
        profiler.finish(Instant::now());
        eprintln!(
            "{mode} memory={:?}",
            factory_platform::resources::current_process_memory()
        );
        for record in records.try_iter() {
            eprintln!("{record}");
        }
    }
}
