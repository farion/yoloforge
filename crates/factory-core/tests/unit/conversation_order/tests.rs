use super::*;
use std::collections::BTreeMap;

#[test]
fn complete_intent_read_has_no_message_or_byte_page_cutoff_and_preserves_every_position() {
    let rows = || {
        (0..256).map(|i| PageRow {
            sequence: 1000 + i,
            revision: i + 1,
            captured: 0,
            bytes: 1024 * 1024,
            position: 255 - i,
            cursor: 1000 + i,
        })
    };
    let complete = plan_read(rows(), None, 2000, true);
    assert_eq!(complete.rows.len(), 256);
    assert!(!complete.more);
    assert_eq!(complete.next_before, None);
    assert_eq!(complete.next_after, 2000);
    assert_eq!(complete.rows.first().unwrap().position, 255);
    assert_eq!(complete.rows.last().unwrap().position, 0);
    let window = plan_read(rows(), None, 2000, false);
    assert_eq!(window.rows.len(), 8);
    assert!(window.more);
}
#[test]
fn conversation_order_survives_live_first_revisions_late_history_and_bad_clocks() {
    let native = [
        ("old", 0),
        ("answer", 8),
        ("tool", 17),
        ("new", 47),
        ("reply", 49),
    ];
    for arrivals in [[3, 4, 0, 2, 1], [4, 2, 1, 0, 3], [0, 1, 2, 3, 4]] {
        let mut messages = BTreeMap::new();
        for index in arrivals.into_iter().chain([4, 1, 4]) {
            let (id, seq) = native[index];
            messages.insert(id, position(7, seq, false).unwrap());
        }
        let mut rows = messages.into_iter().collect::<Vec<_>>();
        rows.sort_by_key(|(_, position)| *position);
        assert_eq!(
            rows.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            ["old", "answer", "tool", "new", "reply"]
        );
    }
    assert!(position(7, 49, true) < position(7, 50, false));
    assert!(position(7, 100, false) < position(8, 0, false));
    assert!(position(1 << 31, 0, false).is_none());
}
#[test]
fn transport_wrapper_preserves_every_original_metadata_shape_and_native_content() {
    for original in [
        serde_json::json!({"id":"msg_a","type":"user"}),
        serde_json::json!({"id":"msg_a","metadata":null}),
        serde_json::json!({"id":"msg_a","metadata":{"custom":"a\u{0000}b",ENVELOPE:{"user":"original"}}}),
    ] {
        let mut message = original.clone();
        wrap(&mut message, 47);
        let native = crate::native_archive::NativeArchiveMessage::from_wire(&message).unwrap();
        let stored = native.to_storage();
        message = crate::native_archive::NativeArchiveMessage::from_storage(&stored)
            .unwrap()
            .into_wire();
        assert_eq!(unwrap(&mut message), Ok(Some(47)));
        assert_eq!(message, original);
        assert_eq!(unwrap(&mut serde_json::json!({"id":"unknown"})), Ok(None));
    }
}
#[test]
fn pagination_keeps_native_positions_content_revisions_and_update_cursors_independent() {
    let row = |sequence, position, cursor| PageRow {
        sequence,
        revision: 1,
        captured: 0,
        bytes: 1,
        position,
        cursor,
    };
    let updated = plan_page([row(8, 47, 400), row(8, 47, 401)], Some(300), 401);
    assert_eq!(
        updated.rows.len(),
        1,
        "a position update need not copy content"
    );
    assert_eq!(updated.rows[0].sequence, 8);
    assert_eq!(updated.rows[0].position, 47);
    assert_eq!(updated.next_after, 401);
    let history = plan_page((0..33).map(|i| row(200 + i, 32 - i, 200 + i)), None, 500);
    assert_eq!(history.rows.len(), 32);
    assert_eq!(history.next_after, 500);
    assert_eq!(
        history.next_before,
        Some(231),
        "identity anchor is neither native position nor update cursor"
    );
    assert!(history.more);
    let next = plan_page([row(232, 0, 232)], None, 600);
    assert_eq!(next.rows[0].position, 0);
    assert!(next.next_before.is_none());
}

#[test]
fn a_repeated_large_body_does_not_consume_the_byte_budget_again() {
    let row = |sequence, cursor, bytes| PageRow {
        sequence,
        revision: 1,
        captured: 0,
        bytes,
        position: sequence,
        cursor,
    };
    let page = plan_page(
        [
            row(1, 25, 6 * 1024 * 1024),
            row(1, 26, 6 * 1024 * 1024),
            row(2, 27, 128),
        ],
        Some(24),
        27,
    );
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.next_after, 27);
    assert!(!page.more);
}
#[test]
fn publication_stays_after_its_turn_including_steered_prompts_tools_and_answer() {
    let boundary = publication_boundary(11, [10, 30, 50]).unwrap();
    let mut rows = vec![
        ("prompt", position(1, 11, false).unwrap()),
        ("steered", position(1, 20, false).unwrap()),
        ("tool", position(1, 21, false).unwrap()),
        ("answer", position(1, 25, false).unwrap()),
        ("idle", position(1, 30, false).unwrap()),
        ("handoff-a", position(1, boundary, true).unwrap()),
        ("handoff-b", position(1, boundary, true).unwrap()),
        ("next", position(1, 40, false).unwrap()),
    ];
    rows.sort_by_key(|(id, position)| (*position, *id));
    assert_eq!(
        rows.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        [
            "prompt",
            "steered",
            "tool",
            "answer",
            "idle",
            "handoff-a",
            "handoff-b",
            "next"
        ]
    );
}
