#[test]
fn stateless_overview_continuation_keeps_head_membership_without_recounting() {
    let project=ProjectId::new();
    for selected in [None, Some(project)] {
        for search in ["", "search terms"] {
            let head=IntentQuery {bucket:Bucket::Active,q:search.into(),before_time:None,before_id:None};
            let continuation=IntentQuery {before_time:Some(123),before_id:Some(TicketId::new()),..head.clone()};
            let (head_sql,head_values)=intent_list_membership(selected,&head,true);
            let (page_sql,page_values)=intent_list_membership(selected,&continuation,true);
            assert_eq!(head_sql,page_sql);
            assert_eq!(format!("{head_values:?}"),format!("{page_values:?}"));
            assert!(page_sql.contains("AND t.status <> ALL("));
            let (tasks_sql,_)=intent_list_membership(selected,&continuation,false);
            assert!(!tasks_sql.contains("t.status <> ALL("),
                "Historical entries remain reachable in the Intent list");
        }
    }
}
