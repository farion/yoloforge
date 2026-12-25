use super::*;

#[test]
fn spans_are_opt_in_nested_and_reset_after_a_frame() {
    assert!(Span::new("disabled").start.is_none());
    let (sender, _) = mpsc::sync_channel(8);
    let now = Instant::now();
    let profiler = Profiler { deadline: now + Duration::from_secs(20), since: now,
        sender: Some(sender), windows: BTreeMap::new(), devices: BTreeMap::new() };
    let frame = profiler.begin().unwrap();
    { let _outer = Span::new("outer"); let _inner = Span::new("inner"); }
    let sample = frame.finish();
    assert_eq!(sample.0.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["inner", "outer", "frame.total"]);
    assert!(Span::new("disabled-again").start.is_none());
}

#[test]
fn capture_is_bounded_and_reports_phases_without_content() {
    let (sender, receiver) = mpsc::sync_channel(8);
    let now = Instant::now();
    let mut profiler = Profiler { deadline: now, since: now - Duration::from_secs(2),
        sender: Some(sender), windows: BTreeMap::new(), devices: BTreeMap::new() };
    assert!(profiler.begin().is_none());
    profiler.record(42, "overview", Sample(vec![("frame.total", Timing {
        wall: Duration::from_millis(100), cpu: Some(Duration::from_millis(20)),
    })]), 30, false, vec![]);
    profiler.flush(now);
    let record: serde_json::Value = serde_json::from_str(&receiver.try_recv().unwrap()).unwrap();
    assert_eq!(record["frames"], 1);
    assert_eq!(record["stages"]["frame.total"]["cpu_ms"], 20.0);
    assert_eq!(record["cpu_percent"], 1.0);
    assert!(record.get("messages").is_none());
    assert!(profiler.sender.is_none());
    assert!(Span::new("stopped").start.is_none());
}
