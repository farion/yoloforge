use super::*;
use serde_json::json;

#[test]
fn stateless_release_stream_delivers_the_existing_release_result_in_the_header_frame() {
    use factory_protocol::releases::*;
    let mut run = Release {
        id: RequestId::new(),
        project: ProjectId::new(),
        runner: RunnerId::new(),
        status: Status::Running,
        cancel_requested: false,
        started_unix_ms: 10,
        finished_unix_ms: None,
        script: ".factory/release.sh".into(),
        checkout_commit: None,
        checkout_dirty: None,
        tag: None,
        attributes: Values::new(),
    };
    for status in [
        Status::Running,
        Status::Succeeded,
        Status::Failed,
        Status::Cancelled,
    ] {
        run.status = status;
        let payload = json!(run);
        let mut event = FactoryEvent {
            sequence: 1,
            kind: "release.finished".into(),
            aggregate_id: run.id.to_string(),
            created_unix_ms: 20,
            payload: json!({"project_id":null,"root_command_id":null}),
        };
        attach_release(&mut event, &payload).unwrap();
        assert_eq!(event.payload["release"], payload);
        assert_eq!(event.payload["project_id"], json!(run.project));
        assert!(event.payload["root_command_id"].is_null());
    }
}

#[test]
fn stateless_archive_stream_reuses_native_bodies_and_positions_without_follow_up_reads() {
    let native = json!({"id":"answer","type":"assistant","content":[
        {"type":"text","text":"H ✓"},{"type":"custom","original":{"preserve":true}}]});
    let status = ArchiveStatus {
        session_id: "session".into(),
        revision: 2,
        captured_unix_ms: 3,
        final_scan_complete: true,
    };
    let page = stream_window(
        1,
        vec![(10, 1, 1, 4, Some(7), Some(false), 1, Some(12))],
        BTreeMap::from([(10, native.clone())]),
        Some(status.clone()),
    )
    .unwrap();
    assert_eq!(page.entries[0].message, native);
    assert_eq!(
        page.positions[&10],
        factory_core::conversation_order::position(1, 7, false).unwrap()
    );
    assert_eq!(page.next_after, 12);
    assert!(
        page.status.is_none(),
        "A later final scan must not close an earlier replay frame"
    );
    let final_page = stream_window(2, vec![], BTreeMap::new(), Some(status)).unwrap();
    assert!(final_page.status.unwrap().final_scan_complete);
    assert!(!final_page.more_newer);
    assert!(final_page.next_before.is_none());
}

#[test]
fn stateless_archive_stream_keeps_position_corrections_alongside_fresh_content() {
    let rows = vec![
        (4, 1, 100, 4, Some(3), Some(false), 1, Some(15)),
        (11, 3, 200, 7, None, None, 1, None),
    ];
    let page = stream_window(
        3,
        rows,
        BTreeMap::from([
            (4, json!({"id":"moved"})),
            (11, json!({"id":"edited","text":"current"})),
        ]),
        None,
    )
    .unwrap();
    assert_eq!(
        page.entries
            .iter()
            .map(|e| (e.sequence, e.sample_revision))
            .collect::<Vec<_>>(),
        [(4, 1), (11, 3)]
    );
    assert_eq!(
        page.positions[&4],
        factory_core::conversation_order::position(1, 3, false).unwrap()
    );
    assert_eq!(page.positions[&11], 7);
    assert_eq!(page.next_after, 15);
    for missing in [4, 11] {
        let rows = vec![
            (4, 1, 100, 4, Some(3), Some(false), 1, Some(15)),
            (11, 3, 200, 7, None, None, 1, None),
        ];
        let mut bodies = BTreeMap::from([(4, json!({"id":"moved"})), (11, json!({"id":"edited"}))]);
        bodies.remove(&missing);
        assert!(stream_window(3, rows, bodies, None).is_err());
    }
}
