#[test]
fn stateless_growing_intervals_preserve_other_sources_and_skip_gaps() {
    use super::{intervals::{apply_changes,changes,overlap},Interval,CoveredInterval};
    let span=|start,end|Interval {kind:"agent".into(),start,end};
    let old=[span(10,20),span(10,20)];
    let new=[span(10,35),span(80,90)];
    let edits=changes(&old,&new);
    assert_eq!(overlap(&edits),(2,35));
    let segment=|start,end,count|CoveredInterval {start,end,count};
    // A different source covers 15..25 throughout the correction.
    let previous=vec![segment(10,15,2),segment(15,20,3),segment(20,25,1)];
    let (result,elapsed)=apply_changes(previous.clone(),&edits[..2]).unwrap();
    assert_eq!(elapsed,10);
    assert_eq!(result,vec![segment(10,15,1),segment(15,25,2),segment(25,35,1)]);
    let reverse=changes(&new,&old);
    assert_eq!(apply_changes(result,&reverse[..2]).unwrap(),(previous,-10));
    assert!(apply_changes(vec![],&edits[..2]).is_err());
    assert_eq!(apply_changes(vec![],&edits[2..]).unwrap(),(vec![segment(80,90,1)],10));
}

#[test]
fn stateless_open_activity_source_lookup_has_a_source_leading_index() {
    let schema=include_str!("../../../../postgres/168_statistics_activity_lookup.sql");
    assert!(schema.contains("ON statistics_sources(source)"));
    assert!(schema.contains("IF NOT EXISTS"));
    let source=include_str!("../../../../src/store/statistics.rs").split("fn update_open_activity(").nth(1).unwrap()
        .split("#[cfg(test)]").next().unwrap();
    assert!(source.contains("s.source='activity/open/'||a.command_id"));
    let migrations=include_str!("../../../../src/store/bootstrap/bridge.rs");
    assert!(migrations.contains("../../../postgres/168_statistics_activity_lookup.sql"));
    assert!(include_str!("../../../../postgres/current/indexes.sql").contains("statistics_sources(source)"));
}

#[test]
fn stateless_statistics_binary_column_is_quoted_for_postgres() {
    let schema=include_str!("../../../../postgres/current/statistics.sql");
    assert!(schema.contains("\"binary\" boolean NOT NULL"));
    assert!(!schema.contains("\n    binary boolean"));
    let source=include_str!("../../../../src/store/statistics.rs").split("#[cfg(test)]").next().unwrap();
    assert!(source.contains(r#"f.\"binary\""#));
    assert!(!source.contains("f.binary,"));
}

#[test]
fn stateless_statistics_reads_never_touch_sources_or_git() {
    let source = include_str!("../../../../src/store/statistics.rs");
    let read = source.split("pub fn statistics(").nth(1).unwrap().split("\nfn prepare_projection").next().unwrap();
    for forbidden in ["archive_messages", "command_storage", "refresh_statistics", "git", "spawn"] {
        assert!(!read.contains(forbidden), "{forbidden}");
    }
}
#[test]
fn stateless_statistics_source_processing_does_not_hold_the_foreground_writer() {
    let source=include_str!("../../../../src/store/statistics.rs").split("#[cfg(test)]").next().unwrap();
    let worker=source.split("pub fn refresh_statistics_step(").nth(1).unwrap()
        .split("pub fn statistics(").next().unwrap();
    assert!(worker.contains("self.0.background(\"statistics\")?"));
    assert!(worker.contains("projection_transaction()"));
    assert!(!worker.contains("self.0.get()"));
    assert!(!worker.contains("transaction_with_behavior"));
    let compute=worker.split("pub fn publish_statistics_updates").next().unwrap();
    assert!(compute.find("tx.commit()").unwrap()<compute.find("projection_ack_transaction()").unwrap());
    assert!(compute.contains("w.revision=observed.revision::bigint"));
    assert!(!compute.contains("\"statistics.updated\""));
    assert!(!compute.contains("self.0.get()"));
    let publisher=worker.split("pub fn publish_statistics_updates").nth(1).unwrap();
    assert!(publisher.contains("background(\"statistics\")"));
    assert!(publisher.contains("SKIP LOCKED"));
    assert!(!publisher.contains("archive_messages"));
    assert!(!source.contains("SUM(v.amount)"));
}

#[test]
fn stateless_empty_statistics_outbox_never_acquires_workflow_writer() {
    let body=include_str!("../../../../src/store/statistics.rs").split("pub fn publish_statistics_updates(").nth(1).unwrap()
        .split("/// Read only").next().unwrap();
    let (probe,write)=body.rsplit_once("self.0.background(\"statistics\")").unwrap();
    assert!(probe.contains("self.0.background(\"statistics\")?"));
    assert!(probe.contains("SELECT EXISTS(SELECT 1 FROM statistics_notifications)"));
    assert!(probe.contains("if !pending {return Ok(0);}"));
    assert!(!probe.contains("event("));
    assert!(write.contains("FOR UPDATE SKIP LOCKED"));
    assert!(write.contains("event(&tx,\"statistics.updated\""));
}
#[test]
fn stateless_statistics_outbox_generations_do_not_reuse_deleted_work_identifiers() {
    let schema=include_str!("../../../../postgres/current/statistics.sql");
    assert!(schema.contains("revision bigserial NOT NULL"));
    assert!(schema.contains("revision=excluded.revision"));
    assert!(!schema.contains("RESTART"));
    let source=include_str!("../../../../src/store/statistics.rs").split("#[cfg(test)]").next().unwrap();
    assert!(source.contains("w.revision=observed.revision::bigint"));
    assert!(source.contains("ORDER BY queued_ms,scope_kind,scope_id"));
    assert!(!source.contains("structured_storage::query_events"));
}
#[test]
fn stateless_interval_corrections_preserve_unchanged_coverage_and_duplicate_counts() {
    use super::{intervals::changes,Interval};
    let a=Interval {kind:"agent".into(),start:10,end:20};
    let b=Interval {kind:"agent".into(),start:15,end:30};
    let c=Interval {kind:"user_wait".into(),..b.clone()};
    let old=[a.clone(),b.clone(),a.clone()];
    assert!(changes(&old,&[b.clone(),a.clone(),a.clone()]).is_empty());
    assert_eq!(changes(&old,&[a.clone(),c.clone(),b.clone()]),vec![(&a,-1),(&c,1)]);
    assert_eq!(changes(&old,&[]),vec![(&a,-2),(&b,-1)]);
    assert_eq!(changes(&[],&old),vec![(&a,2),(&b,1)]);
}
