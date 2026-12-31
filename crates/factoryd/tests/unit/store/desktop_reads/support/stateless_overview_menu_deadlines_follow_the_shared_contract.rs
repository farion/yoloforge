#[test]
fn stateless_overview_menu_deadlines_follow_the_shared_contract() {
    let sql = overview_wait_deadline_sql();
    for state in TicketState::ALL {
        let included =
            state.visible_overview_column().is_some() && state.wait_yellow_after_ms().is_some();
        assert_eq!(
            sql.contains(&format!("WHEN '{}' THEN", state.code())),
            included,
            "{state:?}"
        );
        if included {
            assert!(sql.contains(&format!(
                "WHEN '{}' THEN t.state_changed_ms + {}",
                state.code(),
                state.wait_yellow_after_ms().unwrap()
            )));
        }
    }
    assert!(!sql.contains("updated_ms"));
}
