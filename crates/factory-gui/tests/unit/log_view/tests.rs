use super::*;
use std::cell::Cell;

fn event(sequence: u64) -> FactoryEvent {
    FactoryEvent {
        sequence,
        kind: "command.created".into(),
        aggregate_id: format!("fixture-{sequence}"),
        created_unix_ms: sequence,
        payload: serde_json::json!({}),
    }
}

#[test]
fn exports_loaded_selection_without_leaking_untrusted_fields_in_anonymous_mode() {
    let runner = RunnerId::new();
    let secret =
        "Projekt Ähre · 198.51.100.4 · 2001:db8::4 · a@example.test · /home/Ada · token=private";
    let mut command = event(2);
    command.kind = "command.updated".into();
    command.aggregate_id = secret.into();
    command.payload = serde_json::json!({"state":"failed", "runner_id":runner, "kind":secret,
        "agent_progress":{"phase":secret}});
    let mut unknown = event(1);
    unknown.kind = format!("command.updated.{secret}");
    let events: Events = [unknown, command].into_iter().collect();
    let mut view = View::default();
    let local = vec![Row::message(
        3,
        LogSource::Gui,
        Severity::Warn,
        format!("first line\n{secret}").into(),
    )];
    view.update(&events, 0, &[], local.clone(), None, Severity::Debug);
    let rows = view.export_rows();
    assert_eq!(export_text(&rows, true, |_| panic!("must not resolve names")),
        "[INFO]  [Factory]  factory.event\n[ERROR]  [Runner]  command.failed\n[WARN]  [GUI]  log.message\n");
    let raw = export_text(&rows, false, |_| "Ada's Runner".into());
    assert!(raw.contains(&format!(
        "first line\n{}  [WARN]  [Ada's Runner]  {secret}",
        timestamp(3)
    )));
    assert!(raw.contains(&format!("command.updated · failed · {secret}")));

    view.update(
        &events,
        0,
        &[],
        local,
        Some(LogSource::Runner(runner)),
        Severity::Error,
    );
    assert_eq!(
        export_text(&view.export_rows(), true, |_| unreachable!()),
        "[ERROR]  [Runner]  command.failed\n"
    );
    assert_eq!(rows.len(), 3); // Later filter changes don't affect an export in progress.
}

#[test]
fn large_log_only_lays_out_rows_near_the_viewport_and_keeps_older_pages() {
    let mut events: Events = (101..=10_100).map(event).collect();
    let mut view = View::default();
    view.update(&events, 0, &[], vec![], None, Severity::Debug);
    let first = Arc::as_ptr(&view.rows[0].3);
    let mut duplicate = event(10_100);
    duplicate.aggregate_id = "duplicate".into();
    events.push(duplicate);
    let storage = view.rows.as_ptr();
    view.update(&events, 0, &[], vec![], None, Severity::Debug);
    assert_eq!(
        storage,
        view.rows.as_ptr(),
        "unchanged history should keep the existing projection"
    );

    let ctx = egui::Context::default();
    let time = Cell::new(0.0);
    let draw = |view: &mut View, events| {
        let laid_out = Cell::new(0);
        time.set(time.get() + 0.1);
        let frame = ctx.run(
            egui::RawInput {
                time: Some(time.get()),
                ..crate::tests::frame_input(egui::vec2(700.0, 360.0), events)
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    view.show(ui, |_| {
                        laid_out.set(laid_out.get() + 1);
                        "Factory".into()
                    })
                });
            },
        );
        assert!(
            (1..1050).contains(&laid_out.get()),
            "laid out {} rows",
            laid_out.get()
        );
        frame
    };
    for _ in 0..16 {
        let _ = draw(&mut view, vec![]);
    }
    let frame = draw(&mut view, vec![]);
    let text = crate::tests::frame_text(&frame);
    assert!(text.iter().any(|line| line.contains("fixture-10100")));
    let _ = draw(
        &mut view,
        vec![
            egui::Event::PointerMoved(egui::pos2(350.0, 180.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 180.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    for _ in 0..8 {
        let _ = draw(&mut view, vec![]);
    }
    assert!(view.offset > 0.0);

    for sequence in 1..=100 {
        events.push(event(sequence));
    }
    view.update(&events, 0, &[], vec![], None, Severity::Debug);
    assert_eq!(view.rows.len(), 10_100);
    assert_eq!(Arc::as_ptr(&view.rows[100].3), first);
    assert!(view.rows.first().unwrap().3.ends_with("fixture-1"));
    let previous = view.offset;
    let _ = draw(&mut view, vec![]);
    assert!(
        view.offset >= previous,
        "appending older rows must not jump to the newest log"
    );
}

#[test]
fn follows_new_entries_only_at_the_bottom_and_starts_each_filter_at_the_end() {
    let mut events: Events = (1..=100).map(event).collect();
    let mut view = View::default();
    let ctx = egui::Context::default();
    let mut time = 0.0;
    let mut draw = |view: &mut View, events| {
        time += 0.1;
        ctx.run(
            egui::RawInput {
                time: Some(time),
                ..crate::tests::frame_input(egui::vec2(700.0, 360.0), events)
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| view.show(ui, |_| "Factory".into()));
            },
        )
    };
    let text = |frame: egui::FullOutput| crate::tests::frame_text(&frame);
    let settle =
        |view: &mut View, draw: &mut dyn FnMut(&mut View, Vec<egui::Event>) -> egui::FullOutput| {
            for _ in 0..8 {
                let _ = draw(view, vec![]);
            }
        };
    view.update(&events, 0, &[], vec![], None, Severity::Debug);
    assert!(view.rows.windows(2).all(|rows| rows[0].0 <= rows[1].0));
    settle(&mut view, &mut draw);
    assert!(view.offset > 0.0);
    assert!(text(draw(&mut view, vec![]))
        .iter()
        .any(|line| line.contains("fixture-100")));
    let previous = view.offset;
    events.push(event(101));
    view.update(&events, 0, &[], vec![], None, Severity::Debug);
    settle(&mut view, &mut draw);
    assert!(
        view.offset > previous,
        "new entries must move the bottom forward"
    );
    assert!(text(draw(&mut view, vec![]))
        .iter()
        .any(|line| line.contains("fixture-101")));

    let _ = draw(
        &mut view,
        vec![
            egui::Event::PointerMoved(egui::pos2(350.0, 180.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 180.0),
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    settle(&mut view, &mut draw);
    let reading = view.offset;
    assert!(reading < previous, "scrolling up must leave the bottom");
    events.push(event(102));
    view.update(&events, 0, &[], vec![], None, Severity::Debug);
    settle(&mut view, &mut draw);
    assert!(
        (view.offset - reading).abs() < 1.0,
        "new entries must not interrupt reading"
    );

    let _ = draw(
        &mut view,
        vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -10_000.0),
            modifiers: egui::Modifiers::NONE,
        }],
    );
    settle(&mut view, &mut draw);
    events.push(event(103));
    view.update(&events, 0, &[], vec![], None, Severity::Debug);
    settle(&mut view, &mut draw);
    assert!(
        text(draw(&mut view, vec![]))
            .iter()
            .any(|line| line.contains("fixture-103")),
        "returning to the bottom must resume following"
    );

    view.update(
        &events,
        0,
        &[],
        vec![],
        Some(LogSource::Factory),
        Severity::Info,
    );
    settle(&mut view, &mut draw);
    assert!(text(draw(&mut view, vec![]))
        .iter()
        .any(|line| line.contains("fixture-103")));
}

#[test]
fn untimestamped_process_entries_keep_their_original_chronological_order() {
    let runner = RunnerId::new();
    let process: Vec<_> = ["newest", "oldest"]
        .map(|message| crate::runner_logs::Row {
            runner,
            severity: Severity::Info,
            message: Arc::new(message.into()),
        })
        .into();
    let mut view = View::default();
    view.update(
        &Events::default(),
        1,
        &process,
        vec![],
        None,
        Severity::Debug,
    );
    assert_eq!(
        view.rows
            .iter()
            .map(|row| row.3.as_str())
            .collect::<Vec<_>>(),
        ["oldest", "newest"]
    );
}
