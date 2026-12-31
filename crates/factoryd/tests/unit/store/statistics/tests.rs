#[test]
fn stateless_growing_intervals_preserve_other_sources_and_skip_gaps() {
    use super::{
        intervals::{apply_changes, changes, overlap},
        CoveredInterval, Interval,
    };
    let span = |start, end| Interval {
        kind: "agent".into(),
        start,
        end,
    };
    let old = [span(10, 20), span(10, 20)];
    let new = [span(10, 35), span(80, 90)];
    let edits = changes(&old, &new);
    assert_eq!(overlap(&edits), (2, 35));
    let segment = |start, end, count| CoveredInterval { start, end, count };
    // A different source covers 15..25 throughout the correction.
    let previous = vec![segment(10, 15, 2), segment(15, 20, 3), segment(20, 25, 1)];
    let (result, elapsed) = apply_changes(previous.clone(), &edits[..2]).unwrap();
    assert_eq!(elapsed, 10);
    assert_eq!(
        result,
        vec![segment(10, 15, 1), segment(15, 25, 2), segment(25, 35, 1)]
    );
    let reverse = changes(&new, &old);
    assert_eq!(
        apply_changes(result, &reverse[..2]).unwrap(),
        (previous, -10)
    );
    assert!(apply_changes(vec![], &edits[..2]).is_err());
    assert_eq!(
        apply_changes(vec![], &edits[2..]).unwrap(),
        (vec![segment(80, 90, 1)], 10)
    );
}

#[test]
fn stateless_open_activity_source_lookup_has_a_source_leading_index() {
    let lookup = super::OPEN_ACTIVITY;
    assert!(lookup.contains("WHERE a.command_id=ANY($1::text[])"));
    assert!(lookup.contains(
        "a.kind IS NOT NULL OR EXISTS(SELECT 1 FROM statistics_sources s WHERE s.source='activity/open/'||a.command_id)"
    ));
    assert!(lookup.contains(
        "NOT EXISTS(SELECT 1 FROM factory_event_feed e WHERE e.aggregate_id=a.command_id"
    ));
    assert!(lookup
        .contains("e.kind IN ('command.created','command.updated') AND e.sequence>a.sequence"));
    let schema = include_str!("../../../../postgres/168_statistics_activity_lookup.sql");
    assert!(schema.contains("ON statistics_sources(source)"));
    assert!(schema.contains("IF NOT EXISTS"));
    assert!(include_str!("../../../../postgres/current/indexes.sql")
        .contains("statistics_sources(source)"));
}

#[test]
fn stateless_statistics_binary_column_is_quoted_for_postgres() {
    let schema = include_str!("../../../../postgres/current/statistics.sql");
    assert!(schema.contains("\"binary\" boolean NOT NULL"));
    assert!(!schema.contains("\n    binary boolean"));
}

#[test]
fn stateless_statistics_reads_never_touch_sources_or_git() {
    // Architectural boundary: the frontend reader must depend only on prepared statistics.
    let read = include_str!("../../../../src/store/statistics/reads.rs");
    for forbidden in [
        "archive_messages",
        "command_storage",
        "refresh_statistics",
        "git",
        "spawn",
        "statistics_work",
    ] {
        assert!(!read.contains(forbidden), "{forbidden}");
    }
}

#[test]
fn stateless_statistics_source_processing_does_not_hold_the_foreground_writer() {
    // Architectural boundary: background computation cannot use the workflow pool.
    let worker = include_str!("../../../../src/store/statistics/projection.rs");
    for forbidden in [
        "self.0.get()",
        "transaction_with_behavior",
        "statistics.updated",
        "structured_storage::query_events",
    ] {
        assert!(!worker.contains(forbidden));
    }
}

#[test]
fn stateless_empty_statistics_outbox_never_acquires_workflow_writer() {
    assert_eq!(
        super::publish_if_pending(false, || panic!("empty queue acquired a writer")).unwrap(),
        0
    );
    assert_eq!(super::publish_if_pending(true, || Ok(9)).unwrap(), 9);
    assert!(super::publish_if_pending(true, || Err(super::StoreError::WorkConflict)).is_err());
}

#[test]
fn stateless_statistics_outbox_generations_do_not_reuse_deleted_work_identifiers() {
    let schema = include_str!("../../../../postgres/current/statistics.sql");
    assert!(schema.contains("revision bigserial NOT NULL"));
    assert!(schema.contains("revision=excluded.revision"));
    assert!(!schema.contains("RESTART"));
    let (kinds, ids, revisions) = super::acknowledgements(vec![
        ("command".into(), "abc".into(), 47),
        ("archive".into(), "12".into(), 80),
        ("command".into(), "abc".into(), 81),
    ]);
    assert_eq!(kinds, ["command", "archive", "command"]);
    assert_eq!(ids, ["abc", "12", "abc"]);
    assert_eq!(revisions, ["47", "80", "81"]);
}
#[test]
fn stateless_interval_corrections_preserve_unchanged_coverage_and_duplicate_counts() {
    use super::{intervals::changes, Interval};
    let a = Interval {
        kind: "agent".into(),
        start: 10,
        end: 20,
    };
    let b = Interval {
        kind: "agent".into(),
        start: 15,
        end: 30,
    };
    let c = Interval {
        kind: "user_wait".into(),
        ..b.clone()
    };
    let old = [a.clone(), b.clone(), a.clone()];
    assert!(changes(&old, &[b.clone(), a.clone(), a.clone()]).is_empty());
    assert_eq!(
        changes(&old, &[a.clone(), c.clone(), b.clone()]),
        vec![(&a, -1), (&c, 1)]
    );
    assert_eq!(changes(&old, &[]), vec![(&a, -2), (&b, -1)]);
    assert_eq!(changes(&[], &old), vec![(&a, 2), (&b, 1)]);
}
