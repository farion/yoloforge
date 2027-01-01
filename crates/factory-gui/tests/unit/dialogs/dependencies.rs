use super::*;
use crate::tests::{click_events, fixture, frame_input, frame_text};

fn picker(app: &App) -> TaskDialog {
    let project = app.settings.project.unwrap();
    let Dialog::Task(mut task) = Dialog::task(app.server.clone(), project, None) else {
        unreachable!()
    };
    task.choices.value = Some(
        (0..24)
            .map(|index| IntentDependency {
                id: TicketId::new(),
                project_id: project,
                revision: Revision(1),
                key: format!("TEST-{index}"),
                title: format!("Dependency number {index} with a full visible title"),
                status: TicketState::Backlog,
                integrated: false,
                cycle: index == 0,
            })
            .collect(),
    );
    *task
}

fn rect(ctx: &egui::Context, name: &str) -> egui::Rect {
    ctx.data(|d| d.get_temp(egui::Id::new(name))).unwrap()
}

#[test]
fn dependency_picker_has_room_padded_search_and_rounded_pills() {
    for size in [egui::vec2(740.0, 620.0), egui::vec2(1200.0, 1000.0)] {
        let mut app = fixture();
        app.online = false;
        let mut task = picker(&app);
        let id = task.choices.value.as_ref().unwrap()[1].id;
        task.draft.depends_on = Some(vec![id]);
        let ctx = app.backend.context().clone();
        let draw = |task: &mut TaskDialog, app: &mut App, events| {
            ctx.run(frame_input(size, events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add_space(size.y * 0.4);
                    task.dependency_picker(ui, app, true);
                });
            })
        };
        for _ in 0..3 {
            draw(&mut task, &mut app, vec![]);
        }
        let pill: egui::Rect = ctx
            .data(|d| d.get_temp(egui::Id::new(("test-dependency-pill", id))))
            .unwrap();
        assert!(pill.height() >= 30.0);
        draw(
            &mut task,
            &mut app,
            click_events(rect(&ctx, "test-dependency-menu").center()),
        );
        let mut output = draw(&mut task, &mut app, vec![]);
        for _ in 0..3 {
            output = draw(&mut task, &mut app, vec![]);
        }
        let search = rect(&ctx, "test-dependency-search");
        let list = rect(&ctx, "test-dependency-list");
        assert!(search.height() >= 36.0, "{search:?}");
        assert!(list.height() >= 240.0, "{list:?}");
        assert!(list.top() > search.bottom());
        assert!(list.bottom() <= size.y);
        assert!(frame_text(&output)
            .iter()
            .any(|text| text == egui_phosphor::regular::MAGNIFYING_GLASS));
        assert!(output.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::epaint::Shape::Rect(shape) if shape.rect == pill && shape.corner_radius.nw >= 18
        )));
    }
}

#[test]
fn dependency_picker_filters_preserves_selection_blocks_cycles_and_removes_pills() {
    let mut app = fixture();
    app.online = false;
    let mut task = picker(&app);
    let rows = task.choices.value.as_ref().unwrap().clone();
    let ctx = app.backend.context().clone();
    let draw = |task: &mut TaskDialog, app: &mut App, events| {
        ctx.run(frame_input(egui::vec2(1000.0, 900.0), events), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| task.dependency_picker(ui, app, true));
        })
    };
    draw(&mut task, &mut app, vec![]);
    draw(
        &mut task,
        &mut app,
        click_events(rect(&ctx, "test-dependency-menu").center()),
    );
    for _ in 0..3 {
        draw(&mut task, &mut app, vec![]);
    }
    let row = |id| {
        ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-dependency-row", id))))
            .unwrap()
    };
    draw(&mut task, &mut app, click_events(row(rows[0].id).center()));
    assert!(task.draft.depends_on.is_none());
    draw(&mut task, &mut app, click_events(row(rows[1].id).center()));
    assert_eq!(task.draft.depends_on, Some(vec![rows[1].id]));
    task.dependency_search = "TEST-23".into();
    let output = draw(&mut task, &mut app, vec![]);
    assert!(frame_text(&output).iter().any(|s| s.contains("TEST-23")));
    assert!(!frame_text(&output).iter().any(|s| s.contains("TEST-0 ·")));
    assert_eq!(task.draft.depends_on, Some(vec![rows[1].id]));
    egui::Popup::close_all(&ctx);
    draw(&mut task, &mut app, vec![]);
    let pill = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-dependency-pill", rows[1].id))))
        .unwrap();
    draw(&mut task, &mut app, click_events(pill.center()));
    assert_eq!(task.draft.depends_on, Some(vec![]));
    assert!(task.dirty);
}
