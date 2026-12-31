use super::*;
use serde_json::json;

#[test]
fn cached_output_observes_format_and_content_and_expires() {
    let ctx = egui::Context::default();
    let text = r#"{"count":42}"#;
    let formatted = tools::prepared_sections(&ctx, text, true);
    let weak = Arc::downgrade(&formatted);
    assert!(Arc::ptr_eq(
        &formatted,
        &tools::prepared_sections(&ctx, text, true)
    ));
    assert_ne!(formatted, tools::prepared_sections(&ctx, text, false));
    assert_ne!(formatted, tools::prepared_sections(&ctx, "{}", true));
    drop(formatted);
    for _ in 0..3 {
        let _ = ctx.run(Default::default(), |_| {});
    }
    assert!(weak.upgrade().is_none());
}

#[test]
fn prose_stream_keeps_history_projection_until_structure_changes() {
    let command = CommandId::new();
    let context = (command, None, None, false);
    let message = |sequence, id, text| {
        Arc::new(ArchivedMessage {
            sequence,
            sample_revision: sequence,
            captured_unix_ms: 1,
            message: json!({"id":id, "type":"assistant", "text":text}),
        })
    };
    let mut sources = vec![
        (command, message(1, "first", "history")),
        (command, message(2, "last", "a")),
    ];
    let mut cache = TranscriptCache::default();
    let build = |sources: &[(CommandId, Arc<ArchivedMessage>)]| {
        sources
            .iter()
            .map(|(id, entry)| TranscriptRow::Message(*id, entry.clone()))
            .collect()
    };
    let rows = cache.prepare(
        None,
        sources.clone(),
        &BTreeMap::new(),
        &BTreeMap::new(),
        context,
        || build(&sources),
    );
    let original = cache.project(&rows, false, None);
    for sequence in 3..103 {
        sources[1].1 = message(sequence, "last", "new answer");
        let rows = cache.prepare(
            None,
            sources.clone(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            context,
            || panic!("a text delta must not reorder and fold history"),
        );
        let projection = cache.project(&rows, false, None);
        assert!(Arc::ptr_eq(&original, &projection));
        assert!(
            matches!(projection.live_tail(&rows), Some(DisplayRow::Original(
            TranscriptRow::Message(_, entry))) if entry.sequence == sequence)
        );
    }
    Arc::make_mut(&mut sources[1].1).message["content"] = json!([{"type":"tool","name":"read"}]);
    let rows = cache.prepare(
        None,
        sources.clone(),
        &BTreeMap::new(),
        &BTreeMap::new(),
        context,
        || build(&sources),
    );
    let changed = cache.project(&rows, false, None);
    assert!(!Arc::ptr_eq(&original, &changed));
    assert!(changed
        .display()
        .iter()
        .any(|row| matches!(row, DisplayRow::Activity(_))));
}

#[test]
fn append_keeps_measured_rows_but_replacing_history_invalidates_them() {
    let command = CommandId::new();
    let entry = |sequence, text| {
        (
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: sequence,
                captured_unix_ms: 1,
                message: json!({"id":format!("message-{sequence}"),"type":"user","text":text}),
            }),
        )
    };
    let mut sources = vec![entry(1, "The first prompt"), entry(2, "The next prompt")];
    let mut cache = TranscriptCache::default();
    let project = |cache: &mut TranscriptCache, sources: &[(CommandId, Arc<ArchivedMessage>)]| {
        let rows = cache.prepare(
            None,
            sources.to_vec(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            (command, None, None, false),
            || {
                sources
                    .iter()
                    .map(|(id, entry)| TranscriptRow::Message(*id, entry.clone()))
                    .collect()
            },
        );
        cache.project(&rows, false, None)
    };
    let initial = project(&mut cache, &sources);
    sources.push(entry(3, "The new turn"));
    let appended = project(&mut cache, &sources);
    assert_eq!(appended.display().len(), initial.display().len() + 1);
    assert_eq!(appended.revision, initial.revision);

    sources.pop();
    let shortened = project(&mut cache, &sources);
    assert_eq!(shortened.display().len(), initial.display().len());
    assert_ne!(shortened.revision, appended.revision);

    sources[0] = entry(
        4,
        "A changed historical message requiring a new measurement",
    );
    let revised = project(&mut cache, &sources);
    assert_ne!(revised.revision, shortened.revision);
}
