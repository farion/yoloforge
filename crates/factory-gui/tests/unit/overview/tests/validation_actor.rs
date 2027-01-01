#[test]
fn validation_actor_uses_the_check_runner_instead_of_the_previous_agent() {
    use factory_protocol::desktop_reads::IntegrationPreview;
    let mut s = (*crate::tests::fixture().snapshot.unwrap()).clone();
    let id = s.tickets[0].id;
    let runner = RunnerId::new();
    s.runner_names.insert(runner, "Laptop".into());
    s.intent_integration_activity.insert(
        id,
        IntegrationPreview {
            runner: Some(runner),
            ..Default::default()
        },
    );
    for state in [
        TicketState::IntegrationCheckPreparing,
        TicketState::IntegrationCheckRunning,
    ] {
        s.tickets[0].status = state;
        assert_eq!(card_actor(&s, &card(&s, &s.tickets[0])), "Laptop");
    }
    for state in [
        TicketState::IntegrationCheckQueued,
        TicketState::IntegrationRepairQueued,
        TicketState::IntegrationRepairRunning,
        TicketState::IntegrationBug,
    ] {
        s.tickets[0].status = state;
        assert_eq!(card_actor(&s, &card(&s, &s.tickets[0])), "Factory");
    }
    s.tickets[0].status = TicketState::IntegrationCheckRunning;
    s.intent_integration_activity.clear();
    assert_eq!(card_actor(&s, &card(&s, &s.tickets[0])), "Runner");
}

#[test]
fn validation_tile_renders_the_runner_footer() {
    use factory_protocol::desktop_reads::IntegrationPreview;
    let mut app = crate::tests::fixture();
    app.settings.page = Page::Overview;
    app.factory_flow.motion = false;
    let s = app.fixture_without_questions();
    s.tickets.truncate(1);
    let id = s.tickets[0].id;
    let runner = RunnerId::new();
    s.runner_names.insert(runner, "Validation-Laptop".into());
    s.tickets[0].status = TicketState::IntegrationCheckRunning;
    s.intent_integration_activity.insert(
        id,
        IntegrationPreview {
            runner: Some(runner),
            ..Default::default()
        },
    );
    let output = frame(&mut app, egui::vec2(1600.0, 1000.0), vec![]);
    let texts = output
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            egui::Shape::Text(text) => Some(text.galley.job.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(texts.contains(&"Validation-Laptop"), "{texts:?}");
}
