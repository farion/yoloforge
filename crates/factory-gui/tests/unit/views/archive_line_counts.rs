use super::*;

#[test]
fn archived_intent_card_shows_net_lines_without_a_live_ticket_or_tokens() {
    let mut app = crate::tests::fixture();
    let snapshot = app.fixture_snapshot_mut();
    let project = snapshot.projects[0].id;
    let row = IntentArchiveRow {
        id: TicketId::new(),
        key: "TEST-83".into(),
        title: "Archived result".into(),
        intent_title: None,
        has_prompt: false,
        preview: String::new(),
        status: TicketState::Done,
        state_changed_unix_ms: 0,
        execution_command: None,
        created_unix_ms: 0,
        attachment_count: 0,
    };
    snapshot.tickets.clear();
    snapshot.token_totals.by_intent.clear();
    snapshot.intent_line_counts.insert(
        row.id,
        factory_protocol::IntentLineCounts {
            added: "321".into(),
            removed: "17".into(),
        },
    );
    let snapshot = snapshot.clone();
    let ctx = app.backend.context().clone();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            app.intent_archive_row(ui, &snapshot, project, &row);
        });
    });
    let labels = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.job.text.contains("+321") => {
                Some(&text.galley.job)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].text, "— Tks  +321  -17");
    assert_eq!(labels[0].sections[1].format.color, crate::app::GREEN);
    assert_eq!(labels[0].sections[2].format.color, crate::app::RED);
}
