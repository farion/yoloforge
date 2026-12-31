use super::*;
#[test]
fn capture_masks_entire_messages_and_bounds_retention() {
    let mut log = Log::default();
    log.record(
        1,
        "safe prefix\nAuthorization: Bearer abc\nsafe suffix".into(),
    );
    assert_eq!(log.lines.len(), 1);
    assert!(log.lines[0].1.text.starts_with("[REDACTED"));
    assert!(!log.lines[0].1.text.contains("abc"));
    log.record(2, "short\ncause: connection refused".into());
    assert_eq!(log.lines.len(), 3);
    assert_eq!(log.lines[2].1.at_ms, 2);
    log.record(3, "!".repeat(4097));
    assert_eq!(log.lines[3].1.text, "[diagnostic exceeds 4096 bytes]");
    for _ in 0..11000 {
        log.record(4, "operational error".into());
    }
    assert_eq!(log.lines.len(), 10000);
    assert!(log.bytes <= 1024 * 1024);
    for _ in 0..1000 {
        log.record(5, "!".repeat(4096));
    }
    assert!(log.bytes <= 1024 * 1024);
    assert!(log.lines.len() < 1000);
    let Page::Error { code } = log.page(&Query {
        cursor: Some(format!("{}:0", log.boot)),
        ..Query::default()
    }) else {
        panic!()
    };
    assert_eq!(code, "cursor_expired");
}

#[test]
fn pages_are_bounded_and_continue_without_duplicates() {
    let mut log = Log::default();
    for seq in 0..10 {
        log.lines.push_back((
            seq,
            Line {
                at_ms: seq,
                text: format!("line {seq}"),
            },
        ));
    }
    log.next = 10;
    let Page::Ok {
        lines, next_cursor, ..
    } = log.page(&Query {
        lines: Some(2),
        ..Query::default()
    })
    else {
        panic!()
    };
    assert_eq!(lines[0].text, "line 8");
    let Page::Ok { lines, .. } = log.page(&Query {
        cursor: Some(next_cursor),
        ..Query::default()
    }) else {
        panic!()
    };
    assert!(lines.is_empty());
    let page = log.page(&Query {
        since_ms: Some(2),
        until_ms: Some(4),
        ..Query::default()
    });
    assert!(page.bounded());
    let Page::Ok { lines, .. } = page else {
        panic!()
    };
    assert_eq!(lines.len(), 3);
    assert!(matches!(
        log.page(&Query {
            cursor: Some("bad".into()),
            ..Query::default()
        }),
        Page::Error { .. }
    ));
}

#[test]
fn byte_budget_restart_expiry_and_incremental_reads() {
    let mut log = Log::default();
    for seq in 10..110 {
        log.lines.push_back((
            seq,
            Line {
                at_ms: seq,
                text: "\u{0}".repeat(4096),
            },
        ));
    }
    log.next = 110;
    let query = Query {
        cursor: Some(format!("{}:10", log.boot)),
        lines: Some(100),
        ..Query::default()
    };
    let first = log.page(&query);
    assert!(first.bounded());
    let Page::Ok {
        lines,
        next_cursor,
        has_more,
    } = first
    else {
        panic!()
    };
    assert!(has_more);
    assert_eq!(lines.len(), 1);
    let Page::Ok { lines, .. } = log.page(&Query {
        cursor: Some(next_cursor),
        ..Query::default()
    }) else {
        panic!()
    };
    assert_eq!(lines[0].at_ms, 11);
    for (cursor, expected) in [
        (format!("{}:0", log.boot), "cursor_expired"),
        (format!("{}:111", log.boot), "invalid_cursor"),
        (format!("{}:10", RequestId::new()), "process_restarted"),
    ] {
        let Page::Error { code } = log.page(&Query {
            cursor: Some(cursor),
            ..Query::default()
        }) else {
            panic!()
        };
        assert_eq!(code, expected);
    }
}
