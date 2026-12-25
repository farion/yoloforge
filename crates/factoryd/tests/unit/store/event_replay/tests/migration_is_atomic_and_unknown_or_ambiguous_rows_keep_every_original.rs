#[test]
fn migration_is_atomic_and_unknown_or_ambiguous_rows_keep_every_original() {
    let mut db=Connection::open_test(":memory:").unwrap();
    base(&db);legacy_tables(&db);
    let original=ticket();
    let q=question();
    {
        let tx=db.transaction().unwrap();
        legacy_event(&tx,1,"ticket.created",&original);
        legacy_event(&tx,0,"discussion.state",&V::Null);
        legacy_event(&tx,2,"question.created",&q);
        legacy_event(&tx,3,"future.unknown",&json!({"must_preserve":"\0原始"}));
        legacy_request(&tx,"a-original",&original);
        legacy_request(&tx,"",&V::Null);
        legacy_request(&tx,"z-ambiguous",&json!({}));
        tx.commit().unwrap();
    }
    let count:u64=db.query_row("SELECT count(*) FROM event_nodes",[],|r|r.get(0)).unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains("event/3/future.unknown") && error.contains("adapter"),"{error}");
    }
    assert_eq!(db.query_row("SELECT count(*) FROM event_nodes",[],|r|r.get::<_,u64>(0)).unwrap(),count);
    assert!(db.query_row("SELECT to_regclass('history_ticket')::text",[],|r|r.get::<_,Option<String>>(0)).unwrap().is_none());
    db.execute("DELETE FROM events WHERE sequence=3",[]).unwrap();
    db.execute("UPDATE events SET aggregate_id='conflicting-identity' WHERE sequence=2",[]).unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains("event/2/question.created") && error.contains("conflicting historical identity"),"{error}");
    }
    db.execute("UPDATE events SET aggregate_id=$1 WHERE sequence=2",[q["id"].as_str().unwrap()]).unwrap();
    {
        let tx=db.transaction().unwrap();
        let error=migrate(&tx).unwrap_err().to_string();
        assert!(error.contains("request/z-ambiguous") && error.contains("unambiguous"),"{error}");
    }
    assert!(db.query_row("SELECT to_regclass('event_nodes')::text",[],|r|r.get::<_,Option<String>>(0)).unwrap().is_some());
    db.execute("DELETE FROM requests WHERE id='z-ambiguous'",[]).unwrap();
    {
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();tx.commit().unwrap();
    }
    assert_exact(&event_payloads(&db,&[1,2]).unwrap()[&2],&q);
    assert_exact(&request_value(&db,"a-original").unwrap(),&original);
    assert_eq!(request_value(&db,"").unwrap(),V::Null);
    assert_eq!(event_payloads(&db,&[0]).unwrap()[&0],V::Null);
    for name in ["event_nodes","request_nodes"] {
        assert!(db.query_row("SELECT to_regclass($1)::text",[name],|r|r.get::<_,Option<String>>(0)).unwrap().is_none());
    }
}

#[test]
fn bounded_event_pages_use_fixed_batches_and_indexed_historical_references() {
    let db=Connection::open_test(":memory:").unwrap();
    base(&db);
    db.execute_batch(include_str!("../../../../../postgres/078_event_replay.sql")).unwrap();
    db.execute_batch(include_str!("../../../../../postgres/095_intent_runner_history.sql")).unwrap();
    db.execute_batch(include_str!("../../../../../postgres/086_intent_state_time.sql")).unwrap();
    let original=ticket();
    for sequence in 1..=1024 {add_event(&db,sequence,"ticket.updated",&original).unwrap();}
    let mut counts=Vec::new();
    for size in [1u64,16,32] {
        let ids=(1..=size).collect::<Vec<_>>();
        for attempt in 0..3 {
            let before=db.test_statement_counts();
            let started=std::time::Instant::now();
            let values=event_payloads(&db,&ids).unwrap();
            let elapsed=started.elapsed();
            let after=db.test_statement_counts();
            let bytes=serde_json::to_vec(&values).unwrap().len();
            assert_eq!(values.len(),size as usize);
            assert!(bytes<=200_000);
            counts.push(after.0-before.0);
            eprintln!("event_history_page size={size} attempt={attempt} bytes={bytes} queries={} elapsed_us={}",
                after.0-before.0,elapsed.as_micros());
        }
    }
    assert!(counts.iter().all(|count|*count==counts[0]),"{counts:?}");
    db.execute_batch("ANALYZE history_ticket").unwrap();
    let plan=db.prepare("EXPLAIN (ANALYZE,BUFFERS,FORMAT TEXT)
        SELECT version_id FROM history_ticket WHERE event_sequence=ANY($1::bigint[])").unwrap()
        .query_map([vec!["1".to_owned(),"2".to_owned()]],|r|r.get::<_,String>(0)).unwrap()
        .collect::<pg::Result<Vec<_>>>().unwrap().join("\n");
    assert!(plan.contains("history_ticket_event_sequence_key"),"{plan}");
}
