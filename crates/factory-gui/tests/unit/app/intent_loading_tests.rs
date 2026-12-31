use super::*;
use crate::backend::Event;

fn indexed() -> (App, TicketId, CommandId) {
    let mut app = crate::tests::fixture();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .server_capabilities
        .push(desktop_reads::CAPABILITY.into());
    snapshot.questions.clear();
    let id = snapshot.tickets[0].id;
    let root = snapshot.commands[0].session_root();
    (app, id, root)
}

fn context(app: &App, id: TicketId) -> desktop_reads::IntentContext {
    let snapshot = app.snapshot.as_deref().unwrap();
    desktop_reads::IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        intent: desktop_reads::IntentRow::from_ticket(
            snapshot.tickets.iter().find(|t| t.id == id).unwrap(),
        ),
        commands: snapshot.commands.clone(),
        streams: snapshot.streams.clone(),
        questions: vec![],
        next_before: None,
        problem: None,
        runner_offline: false,
        integration: None,
        review_outcomes: Default::default(),
    }
}

#[test]
fn intent_loading_deduplicates_clicks_initial_context_and_revision_refreshes() {
    let (mut app, id, _) = indexed();
    app.view_intent(id);
    let dispatched = app.intent_phase_poll[&id];
    for _ in 0..5 {
        app.view_intent(id);
        app.poll_intent_phases();
    }
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.intent_context_pending.len(), 1);
    assert_eq!(app.intent_phase_poll[&id], dispatched);
    app.backend
        .emit_for_test(Event::IntentContext(id, Ok(context(&app, id))));
    app.receive();
    assert!(app.intent_context_pending.is_empty());
    let completed = app.intent_phase_poll[&id];
    app.poll_intent_phases();
    assert!(
        app.intent_context_pending.is_empty(),
        "Initial context already supplies the phases"
    );
    assert_eq!(app.intent_phase_poll[&id], completed);
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot
        .tickets
        .iter_mut()
        .find(|t| t.id == id)
        .unwrap()
        .revision
        .0 += 1;
    app.poll_intent_phases();
    assert!(app.intent_context_pending.contains(&id));
    let refresh = app.intent_phase_poll[&id];
    app.poll_intent_phases();
    assert_eq!(
        app.intent_phase_poll[&id], refresh,
        "An in-flight revision refresh must not overlap"
    );
    app.backend.emit_for_test(Event::IntentPhaseRefresh(
        id,
        Ok(Box::new(context(&app, id))),
    ));
    app.receive();
    assert!(app.intent_context_pending.is_empty());
}

#[test]
fn intent_loading_does_not_confuse_orchestrator_waiting_with_a_missing_execution() {
    let (mut app, id, _) = indexed();
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.commands[0].agent_spec.as_mut().unwrap().role = "orchestrator".into();
    app.view_intent(id);
    assert!(app.tabs[0].awaiting_session);
    assert!(!app.tabs[0].intent_context_placeholder);
    app.backend
        .emit_for_test(Event::IntentContext(id, Ok(context(&app, id))));
    app.receive();
    assert!(
        app.tabs[0].awaiting_session,
        "Loading metadata must not change routing navigation"
    );
}

#[test]
fn intent_loading_integration_first_projection_uses_skeleton_but_refresh_keeps_loaded_timeline() {
    let (mut app, id, _) = indexed();
    let mut value: desktop_reads::IntentIntegration = serde_json::from_value(serde_json::json!({
        "progress":{"integration":1,"status":"integrated","working":false,"target_confirmed":false},
        "steps":[]
    }))
    .unwrap();
    app.intent_integration_pending.insert(id);
    app.intent_integrations
        .insert(id, std::sync::Arc::new(value.clone()));
    let ctx = app.backend.context().clone();
    let marker = egui::Id::new("test-history-skeleton");
    let draw = |app: &mut App| {
        ctx.data_mut(|d| d.remove::<egui::Rect>(marker));
        let _ = ctx.run(
            crate::tests::frame_input(egui::vec2(1000., 800.), vec![]),
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::intent_details_view::context_read(ui, app, id)
                });
            },
        );
        ctx.data(|d| d.get_temp::<egui::Rect>(marker)).is_some()
    };
    assert!(draw(&mut app));
    value.timeline = Some(Default::default());
    app.intent_integrations
        .insert(id, std::sync::Arc::new(value));
    assert!(!draw(&mut app));
}

#[test]
fn intent_loading_resolves_each_placeholder_without_stealing_focus() {
    let (mut app, id, root) = indexed();
    let original = app.snapshot.as_deref().unwrap().clone();
    let mut second = original.tickets[0].clone();
    second.id = TicketId::new();
    second.execution_command = None;
    let other = second.id;
    let snapshot = std::sync::Arc::make_mut(app.snapshot.as_mut().unwrap());
    snapshot.tickets.push(second);
    snapshot.commands.clear();
    app.view_intent(id);
    app.view_intent(other);
    assert_eq!(
        app.tabs.len(),
        2,
        "Both clicks open tabs before either response"
    );
    assert_eq!(app.tabs[app.active_tab - 1].intent, Some(other));
    assert_eq!(app.intent_context_pending.len(), 2);
    let mut loaded = context(&app, id);
    loaded.commands = original.commands;
    loaded.streams = original.streams;
    app.backend
        .emit_for_test(Event::IntentContext(id, Ok(loaded)));
    app.receive();
    assert_eq!(app.tabs[app.active_tab - 1].intent, Some(other));
    assert_eq!(
        app.tabs.iter().find(|t| t.intent == Some(id)).unwrap().root,
        root
    );
    app.active_tab = 0;
    app.backend
        .emit_for_test(Event::IntentContext(other, Ok(context(&app, other))));
    app.receive();
    assert_eq!(
        app.active_tab, 0,
        "A late context must not leave the Overview"
    );
}

#[test]
fn intent_loading_opens_in_the_click_frame_while_response_is_withheld_for_twenty_ui_seconds() {
    let (mut app, id, _) = indexed();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let ctx = app.backend.context().clone();
    let draw = |app: &mut App, time, events| {
        ctx.run(
            egui::RawInput {
                time: Some(time),
                ..crate::tests::frame_input(egui::vec2(1340., 900.), events)
            },
            |ctx| app.draw_shell(ctx),
        )
    };
    for frame in 0..3 {
        draw(&mut app, frame as f64 / 60., vec![]);
    }
    let card = ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("test-flow-task", id))))
        .unwrap();
    let started = Instant::now();
    draw(
        &mut app,
        3. / 60.,
        crate::tests::click_events(card.center()),
    );
    assert_eq!(app.active_tab, 1);
    assert_eq!(app.tabs[0].intent, Some(id));
    assert!(!app.indexed_contexts.contains(&id));
    draw(&mut app, 20., vec![]);
    assert_eq!(app.active_tab, 1);
    assert!(
        app.intent_context_pending.contains(&id),
        "No context response has arrived"
    );
    eprintln!(
        "intent_click_two_frames_us={}",
        started.elapsed().as_micros()
    );
}
