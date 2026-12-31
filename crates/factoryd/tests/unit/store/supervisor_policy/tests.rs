use super::*;

#[test]
fn stateless_supervisor_tick_keeps_pending_work_even_when_policy_is_disabled_or_not_due() {
    assert!(
        ACTIONABLE.contains("(p.enabled AND p.remaining_evaluations>0 AND p.next_ms<=$1::numeric)")
    );
    assert!(ACTIONABLE.contains("OR EXISTS(SELECT 1 FROM supervisor_evaluations"));
    assert!(ACTIONABLE.contains("e.project_id=p.project_id AND e.resolved=0"));
    assert!(!ACTIONABLE.contains("json"));
    assert!(!ACTIONABLE.contains("e.data"));
}

// Compile-only without explicit database test permission.

#[test]
fn relational_supervisor_selection_matches_due_and_pending_decision_matrix() {
    let db = Connection::open_test(std::path::Path::new(":memory:")).unwrap();
    let sql=format!("WITH cases AS (SELECT n FROM generate_series(0,31) n),
        supervisor_policies AS (SELECT n AS rowid,
            '00000000-0000-0000-0000-'||lpad(n::text,12,'0') AS project_id,
            '10000000-0000-0000-0000-'||lpad(n::text,12,'0') AS stream_id,1::numeric AS revision,
            n&1<>0 AS enabled,CASE WHEN n&2<>0 THEN 1 ELSE 0 END AS remaining_evaluations,
            300 AS interval_seconds,CASE WHEN n&4<>0 THEN 10 ELSE 1000 END::numeric AS next_ms FROM cases),
        supervisor_evaluations AS (SELECT '00000000-0000-0000-0000-'||lpad(n::text,12,'0') AS project_id,
            CASE WHEN n&16<>0 THEN 1 ELSE 0 END AS resolved FROM cases WHERE n&8<>0)
        SELECT {COLUMNS} FROM supervisor_policies p {ACTIONABLE}");
    let mut statement = db.prepare(&sql).unwrap();
    let actual = statement
        .query_map([100], row)
        .unwrap()
        .collect::<pg::Result<Vec<_>>>()
        .unwrap();
    let expected = (0..32)
        .filter(|n| (n & 1 != 0 && n & 2 != 0 && n & 4 != 0) || (n & 8 != 0 && n & 16 == 0))
        .map(|n| {
            format!("00000000-0000-0000-0000-{n:012}")
                .parse::<ProjectId>()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        actual
            .iter()
            .map(|value| value.project_id)
            .collect::<Vec<_>>(),
        expected
    );
}
