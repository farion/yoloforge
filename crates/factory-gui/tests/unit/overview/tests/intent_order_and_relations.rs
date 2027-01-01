#[test]
fn relationship_notices_reserve_space_only_for_offscreen_connections() {
    let s = crate::tests::fixture().snapshot.unwrap();
    let ticket = &s.tickets[0];
    let mut state = FlowState::default();
    let ctx = egui::Context::default();
    for selected in [None, Some(ticket.id)] {
        state.relations = selected;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let before = ui.next_widget_position();
                relationships::edge_notices(ui, &s, &state);
                assert_eq!(ui.next_widget_position(), before);
            });
        });
    }

    let mut s = (*s).clone();
    let selected = s.tickets[0].id;
    let mut prerequisite = s.tickets[0].clone();
    prerequisite.id = TicketId::new();
    s.tickets[0].depends_on = vec![prerequisite.id];
    state.relations = Some(selected);
    state.relation_offscreen.insert(prerequisite.id);
    s.tickets.push(prerequisite);
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let before = ui.next_widget_position();
            relationships::edge_notices(ui, &s, &state);
            assert!(ui.next_widget_position().y > before.y);
        });
    });
}

#[test]
fn waiting_order_roundtrips_and_direct_relations_do_not_expand_transitively() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.streams.clear();
    s.commands.clear();
    s.questions.clear();
    let mut a = s.tickets[0].clone();
    a.status = TicketState::Backlog;
    a.execution_command = None;
    a.draft = false;
    a.depends_on.clear();
    let mut b = a.clone();
    b.id = TicketId::new();
    b.depends_on = vec![a.id];
    let mut c = a.clone();
    c.id = TicketId::new();
    c.depends_on = vec![b.id];
    let mut d = a.clone();
    d.id = TicketId::new();
    d.depends_on = vec![c.id];
    s.tickets = vec![a.clone(), b.clone(), c.clone(), d.clone()];
    s.scheduler_policies = vec![SchedulerPolicy {
        project_id: a.project_id,
        revision: Revision(2),
        enabled: true,
        runner_ids: vec![],
        max_parallel: 2,
        intent_order: vec![c.id, b.id, a.id, d.id],
    }];
    let s: Snapshot = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    let state = FlowState::default();
    let order: Vec<_> = lanes(&s, &state, Some(a.project_id))[0]
        .cards
        .iter()
        .map(|card| card.ticket.id)
        .collect();
    assert_eq!(order, [c.id, b.id, a.id, d.id]);
    assert_eq!(
        relationships::direct(&s, b.id),
        [(a.id, true), (c.id, false)]
    );
    assert!(ordering::movable(&s, &b));
    b.status = TicketState::Dispatching;
    assert!(!ordering::movable(&s, &b));
    assert_eq!(s.tickets[1].depends_on, [a.id]);
}

#[test]
fn hovered_and_keyboard_focused_cards_select_the_same_direct_relationships() {
    let mut app = crate::tests::fixture();
    app.set_page(Page::Overview);
    let ticket = app.snapshot.as_ref().unwrap().tickets[0].id;
    let size = egui::vec2(1800.0, 1000.0);
    frame(&mut app, size, vec![]);
    let ctx = app.backend.context().clone();
    let rect = ctx
        .data(|data| data.get_temp::<Rect>(egui::Id::new(("test-flow-task", ticket))))
        .unwrap();
    frame(
        &mut app,
        size,
        vec![egui::Event::PointerMoved(rect.center())],
    );
    assert_eq!(app.factory_flow.relations, Some(ticket));
    let response = ctx
        .data(|data| data.get_temp::<egui::Id>(egui::Id::new(("test-flow-task-response", ticket))))
        .unwrap();
    ctx.memory_mut(|memory| memory.request_focus(response));
    frame(&mut app, size, vec![egui::Event::PointerGone]);
    assert_eq!(app.factory_flow.relations, Some(ticket));
}

#[test]
fn keyboard_ordering_moves_only_a_waiting_card_and_keeps_running_slots() {
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    s.streams.clear();
    let mut first = s.tickets[0].clone();
    first.status = TicketState::Backlog;
    first.execution_command = None;
    first.draft = false;
    let mut second = first.clone();
    second.id = TicketId::new();
    let mut running = first.clone();
    running.id = TicketId::new();
    running.status = TicketState::Dispatching;
    s.tickets = vec![first.clone(), running.clone(), second.clone()];
    let ctx = egui::Context::default();
    let mut response_id = None;
    let mut change = None;
    for focused in [false, true] {
        let mut input = egui::RawInput::default();
        if focused {
            ctx.memory_mut(|memory| memory.request_focus(response_id.unwrap()));
            input.events.push(egui::Event::Key {
                key: egui::Key::ArrowUp,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::ALT,
            });
        }
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let response = ui.button("waiting");
                response_id = Some(response.id);
                change =
                    ordering::controls(ui, &response, &s, &second, &[first.id, second.id], true);
            });
        });
    }
    assert_eq!(change, Some((second.id, Some(first.id))));
    assert!(!ordering::movable(&s, &running));
    let before = lanes(&s, &FlowState::default(), Some(first.project_id))[0]
        .cards
        .iter()
        .position(|card| card.ticket.id == running.id)
        .unwrap();
    s.scheduler_policies = vec![SchedulerPolicy {
        project_id: first.project_id,
        revision: Revision(1),
        enabled: true,
        runner_ids: vec![],
        max_parallel: 2,
        intent_order: vec![second.id, first.id],
    }];
    let after = lanes(&s, &FlowState::default(), Some(first.project_id))[0]
        .cards
        .iter()
        .position(|card| card.ticket.id == running.id)
        .unwrap();
    assert_eq!(before, after);
}
#[test]
fn compact_overview_preserves_two_prerequisites_and_paints_without_new_borders() {
    use factory_protocol::desktop_reads::IntentRow;

    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let mut selected = s.tickets[0].clone();
    let mut first = selected.clone();
    first.id = TicketId::new();
    first.depends_on.clear();
    let mut second = first.clone();
    second.id = TicketId::new();
    selected.depends_on = vec![first.id, second.id];
    // Exercise the actual compact wire projection used by the Overview, not
    // full-ticket fixtures that would hide metadata lost in transit.
    let rows = [selected.clone(), first.clone(), second.clone()]
        .iter()
        .map(IntentRow::from_ticket)
        .collect::<Vec<_>>();
    let rows: Vec<IntentRow> = serde_json::from_value(serde_json::to_value(rows).unwrap()).unwrap();
    s.tickets = rows.iter().map(IntentRow::list_ticket).collect();
    assert_eq!(
        relationships::direct(&s, selected.id),
        [(first.id, true), (second.id, true)]
    );
    let rects = BTreeMap::from([
        (
            selected.id,
            Rect::from_min_size(egui::pos2(20.0, 100.0), egui::vec2(150.0, 70.0)),
        ),
        (
            first.id,
            Rect::from_min_size(egui::pos2(20.0, 200.0), egui::vec2(150.0, 70.0)),
        ),
        (
            second.id,
            Rect::from_min_size(egui::pos2(20.0, 300.0), egui::vec2(150.0, 70.0)),
        ),
    ]);
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            relationships::paint(ui, &s, Some(selected.id), &rects, 80.0);
        });
    });
    let mut arrows = 0;
    for clipped in output.shapes {
        match clipped.shape {
            egui::Shape::Path(path) if path.closed && path.points.len() == 3 => arrows += 1,
            egui::Shape::Rect(rect) => assert!(rect.stroke.is_empty()),
            _ => {}
        }
    }
    assert_eq!(arrows, 2);
}
