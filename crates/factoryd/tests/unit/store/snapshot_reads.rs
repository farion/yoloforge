use super::*;

#[test]
fn stateless_line_metrics_are_selected_only_for_completed_results_including_archives() {
    let project = ProjectId::new();
    let tickets = TicketState::ALL
        .iter()
        .map(|&status| {
            serde_json::from_value::<Ticket>(serde_json::json!({
                "id": TicketId::new(), "project_id": project, "revision": 1,
                "status": status, "title": "Measured result", "description": "",
                "acceptance_criteria": "", "priority": 1,
                "created_unix_ms": 1, "updated_unix_ms": 1
            }))
            .unwrap()
        })
        .collect::<Vec<_>>();
    let selected = line_count_ids(&tickets);
    for ticket in tickets {
        assert_eq!(
            selected.contains(&ticket.id.to_string()),
            matches!(
                ticket.status,
                TicketState::TargetMainConfirmed
                    | TicketState::WaitingAcceptance
                    | TicketState::Done
                    | TicketState::Accepted
            ),
            "{:?}",
            ticket.status
        );
    }
}
