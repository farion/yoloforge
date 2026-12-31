#[test]
fn stateless_background_project_picker_aggregates_visible_states_once() {
    let sql = project_picker_sql();
    assert!(sql.contains("selected_projects AS MATERIALIZED"));
    assert!(
        sql.contains("AND ($1 OR id=ANY($2::text[]))"),
        "Only bootstrap loads every project"
    );
    assert!(
        sql.contains("FROM selected_projects selected JOIN tickets t ON t.project_id=selected.id")
    );
    assert_eq!(sql.matches("JOIN tickets").count(), 1);
    assert!(sql.contains("LEFT JOIN attention"));
    assert!(sql.contains("deleted_intents"));
    assert!(!sql.contains("SELECT *"));
    let visible = overview_visible_states_sql();
    for state in TicketState::ALL {
        assert_eq!(
            visible
                .split(',')
                .any(|value| value == format!("'{}'", state.code())),
            state.visible_overview_column().is_some(),
            "{state:?}"
        );
    }
}
