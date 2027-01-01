use super::*;
use crate::statistics::{interval_times, FileLedger, FileTotals};
use serde_json::json;
fn event(sequence: u64, at_ms: u64, kind: &str) -> NativeStatisticEvent {
    NativeStatisticEvent {
        sequence,
        at_ms,
        kind: kind.into(),
        origin: String::new(),
        tool_id: None,
        wait_id: None,
        file_order: 0,
        message_id: None,
        files: vec![],
        missing_files: false,
    }
}
#[test]
fn statistics_child_resumption_does_not_count_idle_lifetime_or_replay() {
    let mut state = NativeActivity::default();
    let mut intervals = Vec::new();
    for event in [
        event(1, 10, "session.execution.started"),
        event(2, 20, "session.execution.interrupted"),
    ] {
        intervals.extend(event.observe(&mut state).intervals);
    }
    let mut state =
        serde_json::from_str::<NativeActivity>(&serde_json::to_string(&state).unwrap()).unwrap();
    assert!(event(2, 20, "session.execution.interrupted")
        .observe(&mut state)
        .intervals
        .is_empty());
    for event in [
        event(3, 100, "session.execution.started"),
        event(4, 110, "session.execution.failed"),
    ] {
        intervals.extend(event.observe(&mut state).intervals);
    }
    assert_eq!(
        interval_times(intervals.iter().map(|i| (i.start, i.end))),
        (20, 20)
    );
    // A parallel sibling overlaps, rather than adding to elapsed time.
    assert_eq!(
        interval_times(
            intervals
                .iter()
                .map(|i| (i.start, i.end))
                .chain([(15, 105)])
        ),
        (100, 110)
    );
}
#[test]
fn statistics_shell_revert_and_final_boundary_preserve_user_baseline() {
    let mut ledger = FileLedger::default();
    for (sequence, kind, before, after) in [
        (
            1,
            "session.tool.success",
            b"user\n".as_slice(),
            b"user\nshell\n".as_slice(),
        ),
        (
            2,
            "session.revert.staged",
            b"user\nshell\n".as_slice(),
            b"user\n".as_slice(),
        ),
        (
            3,
            "intent.final",
            b"user\n".as_slice(),
            b"user\nfinal\n".as_slice(),
        ),
    ] {
        let mut fact = event(sequence, sequence, kind);
        fact.files.push(NativeStatisticFile {
            states: None,
            path: "src/lib.rs".into(),
            before: before.into(),
            after: after.into(),
            before_exists: true,
            after_exists: true,
            complete: true,
        });
        for file in fact.observations() {
            ledger.record(&file.path, &file.before, &file.after);
        }
    }
    assert_eq!(
        ledger.net()["rs"],
        FileTotals {
            added: 1,
            removed: 0,
            files: 1
        }
    );
    assert_eq!(
        ledger.volume["rs"],
        FileTotals {
            added: 2,
            removed: 1,
            files: 1
        }
    );
}
#[test]
fn statistics_native_log_preserves_binary_and_reports_bad_capture() {
    let value = json!({"type":"session.tool.failed","created":12.5,"durable":{"seq":4},
        "metadata":{"factory_statistics":{"files":[
            {"path":"image","before":"00ff","after":"0001"},
            {"path":"invalid","before":"x","after":""}]}}});
    let event = NativeStatisticEvent::from_log(&value).unwrap();
    assert!(event.missing_files);
    assert_eq!(event.files[0].before, vec![0, 255]);
    assert_eq!(event.observations()[0].delta(), (0, 0));
    assert!(
        NativeStatisticEvent::from_log(&json!({"type":"session.execution.started",
        "created":-1,"durable":{"seq":2}}))
        .is_none()
    );
    let boundary=NativeStatisticEvent::from_log(&json!({"type":"session.file.boundary","created":12,
        "durable":{"seq":5},"data":{"sessionID":"ses_child","id":"nested"},
        "metadata":{"factory_statistics":{"message_id":"msg_owner","order":12001,"files":[],"missing":false}}})).unwrap();
    assert_eq!(boundary.tool_id.as_deref(), Some("nested"));
    assert_eq!(boundary.message_id.as_deref(), Some("msg_owner"));
    assert_eq!(boundary.file_order, 12001);
}
#[test]
fn statistics_parallel_user_requests_survive_restart_and_exclude_wait_from_activity() {
    let mut state = NativeActivity::default();
    let mut intervals = Vec::new();
    for (sequence, at, kind, id) in [
        (1, 10, "session.execution.started", None),
        (2, 20, "session.wait.started", Some("permission:a")),
        (3, 25, "session.wait.started", Some("form:b")),
        (4, 30, "session.wait.ended", Some("permission:a")),
    ] {
        let mut fact = event(sequence, at, kind);
        fact.wait_id = id.map(str::to_owned);
        intervals.extend(fact.observe(&mut state).intervals);
    }
    let mut state: NativeActivity =
        serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
    assert_eq!(state.cursor.kind.as_deref(), Some("user_wait"));
    assert_eq!(
        state.waits,
        std::collections::BTreeSet::from(["form:b".into()])
    );
    let mut reply = event(5, 40, "session.wait.ended");
    reply.wait_id = Some("form:b".into());
    intervals.extend(reply.observe(&mut state).intervals);
    assert!(reply.observe(&mut state).intervals.is_empty());
    intervals.extend(
        event(6, 50, "session.execution.interrupted")
            .observe(&mut state)
            .intervals,
    );
    intervals.extend(
        event(7, 100, "session.execution.started")
            .observe(&mut state)
            .intervals,
    );
    intervals.extend(
        event(8, 110, "session.execution.succeeded")
            .observe(&mut state)
            .intervals,
    );
    assert_eq!(
        interval_times(
            intervals
                .iter()
                .filter(|i| i.kind == "active")
                .map(|i| (i.start, i.end))
        ),
        (30, 30)
    );
    assert_eq!(
        interval_times(
            intervals
                .iter()
                .filter(|i| i.kind == "user_wait")
                .map(|i| (i.start, i.end))
        ),
        (20, 20)
    );
    // A crash cannot turn the time between two starts into active uptime.
    event(9, 120, "session.execution.started").observe(&mut state);
    state.observed_through = 130; // last durable source observation before the outage
    let restarted = event(10, 1000, "session.execution.started").observe(&mut state);
    assert_eq!(
        restarted.intervals,
        vec![Interval {
            kind: "active".into(),
            start: 120,
            end: 130
        }]
    );
    assert_eq!(
        restarted.counts[&(
            "coverage".into(),
            "activity_missing_terminal".into(),
            "".into()
        )],
        1
    );
    assert_eq!(state.cursor.since, 1000);
    assert_eq!(
        observed_open_interval(Some("active"), 120, 130, 1000, 0)
            .unwrap()
            .end,
        130
    );
    assert_eq!(
        observed_open_interval(Some("active"), 120, 130, 1000, 1000)
            .unwrap()
            .end,
        1000
    );
    assert_eq!(
        observed_open_interval(Some("user_wait"), 120, 130, 1000, 0)
            .unwrap()
            .end,
        1000
    );
    assert!(observed_open_interval(None, 120, 130, 1000, 1000).is_none());
}
#[test]
fn statistics_final_snapshot_is_authoritative_but_cannot_supply_a_missing_initial_baseline() {
    let link = |before: Option<&str>, after: Option<&str>, final_boundary| FileChainLink {
        before: before.map(str::to_owned),
        after: after.map(str::to_owned),
        final_boundary,
    };
    assert!(file_chain_complete(&[
        link(Some("user"), Some("edited"), false),
        link(
            Some("not-an-initial-baseline"),
            Some("saved-snapshot"),
            true
        )
    ]));
    assert!(!file_chain_complete(&[link(
        Some("placeholder"),
        Some("saved-snapshot"),
        true
    )]));
    assert!(!file_chain_complete(&[
        link(None, Some("edited"), false),
        link(Some("placeholder"), Some("saved-snapshot"), true)
    ]));
    assert!(!file_chain_complete(&[
        link(Some("user"), Some("edited"), false),
        link(Some("different"), Some("next"), false),
        link(Some("placeholder"), Some("saved"), true)
    ]));
    assert!(!file_chain_complete(&[
        link(Some("user"), Some("edited"), false),
        link(Some("placeholder"), Some("saved"), true),
        link(Some("external"), Some("later"), false)
    ]));
    assert!(file_chain_complete(&[
        link(Some("user"), Some("edited"), false),
        link(Some("placeholder"), Some("saved"), true),
        link(Some("saved"), Some("later"), false)
    ]));
}
#[test]
fn measured_net_endpoints_do_not_require_intermediate_tool_captures() {
    let files = [
        FileChainLink {
            before: Some("initial".into()),
            after: Some("edited".into()),
            final_boundary: false,
        },
        FileChainLink {
            before: None,
            after: None,
            final_boundary: false,
        },
        FileChainLink {
            before: Some("placeholder".into()),
            after: Some("saved".into()),
            final_boundary: true,
        },
    ];
    assert!(!file_net_complete(&files, false));
    assert!(file_net_complete(&files, true));

    let mut missing_initial = files.clone();
    missing_initial[0].before = None;
    assert!(!file_net_complete(&missing_initial, true));
    let mut missing_final = files.clone();
    missing_final[2].after = None;
    assert!(!file_net_complete(&missing_final, true));
    assert!(!file_net_complete(&files[2..], true));
    assert!(!file_net_complete(&[], true));
    assert!(file_net_complete(&files[..1], false));
}

#[test]
fn statistics_capture_replaces_only_the_corresponding_legacy_tool_measurement() {
    let message = json!({"type":"assistant","content":[
        {"type":"tool","id":"modern","name":"shell","state":{"status":"completed"}},
        {"type":"tool","id":"legacy","name":"shell","state":{"status":"completed"}}]});
    let mut observation = crate::statistics::observe_message(&message, "work", None);
    captured_file_coverage(
        &message,
        &std::collections::BTreeSet::from(["modern".into()]),
        &mut observation,
    );
    assert_eq!(
        observation.counts[&(
            "coverage".into(),
            "tools_without_file_measurements".into(),
            "".into()
        )],
        1
    );
    assert_eq!(
        observation.counts[&("tools".into(), "calls".into(), "".into())],
        2
    );
}
#[test]
fn statistics_empty_file_presence_and_filtered_source_positions_are_preserved() {
    let fact = NativeStatisticEvent::from_log(
        &json!({"type":"session.tool.success","created":10,"durable":{"seq":2},
        "data":{"id":"call"},"metadata":{"factory_statistics":{"files":[
            {"path":"empty","before":"","after":"","before_exists":false,"after_exists":true}]}}}),
    )
    .unwrap();
    let observed = &fact.observations()[0];
    assert!(!observed.before_exists);
    assert!(observed.after_exists);
    assert_eq!(observed.delta(), (0, 0));
    assert_eq!(observed.changed(), Some(true));
    let mut unknown = observed.clone();
    unknown.complete = false;
    unknown.before_exists = true;
    assert_eq!(unknown.changed(), None);
    let mut unchanged = unknown.clone();
    unchanged.complete = true;
    unchanged.reported_delta = Some((10, 20));
    assert_eq!(unchanged.changed(), Some(false));
    assert_eq!(unchanged.delta(), (0, 0));
    assert_eq!(crate::statistics::observed_file_count([None]), None);
    assert_eq!(
        crate::statistics::observed_file_count([Some(false), None]),
        None
    );
    assert_eq!(
        crate::statistics::observed_file_count([Some(false)]),
        Some(0)
    );
    assert_eq!(
        crate::statistics::observed_file_count([Some(true), None]),
        Some(1)
    );
    let message = json!({"content":[{"type":"tool","id":"call","state":{"status":"completed","metadata":{"files":[
        {"file":"first","before":"a","after":"b"},{"file":"second","before":"a","after":"c"}]}}}]});
    let files = crate::statistics::file_observations(&message, None)
        .into_iter()
        .filter(|f| f.path == "second")
        .collect::<Vec<_>>();
    assert_eq!(files[0].source_position, 1);
}
