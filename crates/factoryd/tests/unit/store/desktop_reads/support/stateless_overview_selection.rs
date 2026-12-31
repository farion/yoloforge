#[test]
fn stateless_overview_selects_the_complete_scoped_board_while_lists_keep_keysets() {
    let project = ProjectId::new();
    for selected in [None, Some(project)] {
        for search in ["", "search terms"] {
            let head = IntentQuery {
                bucket: Bucket::Active,
                q: search.into(),
                before_time: None,
                before_id: None,
            };
            let (head_sql, head_values) = intent_list_membership(selected, &head, true);
            assert!(head_sql.contains("AND t.status <> ALL("));
            assert!(head_sql.contains("deleted_intents"));
            assert!(head_sql.contains("active_projects"));
            assert_eq!(head_sql.contains("t.project_id=$1"), selected.is_some());
            assert_eq!(
                head_sql.contains("websearch_to_tsquery"),
                !search.is_empty()
            );
            for limit in [1, 25, 100, 250] {
                let mut values = head_values.clone();
                let sql = intent_selection_sql(&head_sql, &head, &mut values, limit, false, true);
                assert!(!sql.contains("LIMIT"));
                assert!(!sql.contains("OFFSET"));
                assert!(sql.ends_with("ORDER BY t.created_ms DESC,t.id DESC"));
                assert!(intent_rows_sql(&sql).contains("JOIN selected page ON page.id=a.ticket_id"));
            }
            let continuation = IntentQuery {
                before_time: Some(123),
                before_id: Some(TicketId::new()),
                ..head.clone()
            };
            let (tasks_sql, values) = intent_list_membership(selected, &continuation, false);
            assert!(
                !tasks_sql.contains("t.status <> ALL("),
                "Historical entries remain reachable in the Intent list"
            );
            for reverse in [false, true] {
                let sql = intent_selection_sql(
                    &tasks_sql,
                    &continuation,
                    &mut values.clone(),
                    25,
                    reverse,
                    false,
                );
                assert!(sql.ends_with(if reverse {
                    "ORDER BY t.created_ms ASC,t.id ASC LIMIT 26"
                } else {
                    "ORDER BY t.created_ms DESC,t.id DESC LIMIT 26"
                }));
                assert!(sql.contains(if reverse {
                    "(t.created_ms,t.id)>"
                } else {
                    "(t.created_ms,t.id)<"
                }));
            }
        }
    }
}
