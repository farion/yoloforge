#[test]
fn readable_reasoning_is_only_shown_at_the_transcript_tail() {
    use super::*;
    let mut app = crate::tests::fixture();
    let command = app.snapshot.as_ref().unwrap().commands[0].id;
    let reasoning = json!({"type":"reasoning","text":"**Checking median wording**",
        "native":{"reasoningEncryptedContent":"synthetic-ciphertext"},
        "time":{"created":10,"completed":12}});
    let row = |sequence, content| {
        TranscriptRow::Message(
            command,
            Arc::new(ArchivedMessage {
                sequence,
                sample_revision: 1,
                captured_unix_ms: 1,
                message: json!({"type":"assistant","content":content}),
            }),
        )
    };
    let cases = [
        (vec![row(1, json!([reasoning]))], true),
        (
            vec![row(1, json!([reasoning, {"type":"text","text":"Antwort"}]))],
            false,
        ),
        (
            vec![row(1, json!([{"type":"text","text":"Antwort"}, reasoning]))],
            true,
        ),
        (
            vec![row(1, json!([reasoning, {"type":"tool","name":"read"}]))],
            false,
        ),
        (
            vec![row(1, json!([{"type":"tool","name":"read"}, reasoning]))],
            true,
        ),
        (
            vec![
                row(1, json!([reasoning])),
                row(2, json!([{"type":"text","text":"Antwort"}])),
            ],
            false,
        ),
        (
            vec![row(1, json!([reasoning])), row(2, json!([reasoning]))],
            true,
        ),
        (
            vec![
                row(1, json!([reasoning])),
                row(2, json!([{"type":"reasoning","text":""}])),
            ],
            true,
        ),
        (
            vec![row(1, json!([{"type":"reasoning","text":"   "}]))],
            false,
        ),
        (
            vec![row(
                1,
                json!([{"type":"reasoning","native":{"itemId":"empty"}}]),
            )],
            false,
        ),
    ];
    let ctx = app.backend.context().clone();
    for (rows, visible) in cases {
        let originals: Vec<_> = rows.iter().map(TranscriptRow::key).collect();
        for versions in [false, true] {
            let display = display_rows(&rows, versions);
            assert_eq!(
                display
                    .iter()
                    .filter(|row| matches!(row, DisplayRow::Reasoning(..)))
                    .count(),
                usize::from(visible)
            );
            let frame = ctx.run(
                crate::tests::frame_input(egui::vec2(820.0, 560.0), vec![]),
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        for row in &display {
                            show_display_row(ui, &mut app, row, versions, false);
                        }
                    });
                },
            );
            let text = crate::tests::frame_text(&frame).join("\n");
            assert_eq!(text.contains("Checking median wording"), visible, "{text}");
            for hidden in [
                "synthetic-ciphertext",
                "reasoningEncryptedContent",
                "Überlegungen",
                "Überlege",
            ] {
                assert!(!text.contains(hidden), "{text}");
            }
        }
        assert_eq!(
            originals,
            rows.iter().map(TranscriptRow::key).collect::<Vec<_>>()
        );
    }
}

#[test]
fn reasoning_stream_reprojects_when_the_tail_changes_instead_of_retaining_stale_text() {
    use super::*;
    let command = CommandId::new();
    let mut cache = TranscriptCache::default();
    let mut previous = None;
    for (revision, (content, expected)) in [
        (
            json!([{"type":"reasoning","text":"First summary"}]),
            Some("First summary"),
        ),
        (
            json!([{"type":"reasoning","text":"Updated summary"}]),
            Some("Updated summary"),
        ),
        (json!([{"type":"text","text":"Answer"}]), None),
        (
            json!([{"type":"text","text":"Answer"},{"type":"reasoning","text":"Last summary"}]),
            Some("Last summary"),
        ),
        (json!([{"type":"text","text":"Final answer"}]), None),
    ]
    .into_iter()
    .enumerate()
    {
        let entry = Arc::new(ArchivedMessage {
            sequence: 1,
            sample_revision: revision as u64,
            captured_unix_ms: 1,
            message: json!({"id":"stream","type":"assistant","content":content}),
        });
        let rows = cache.prepare(
            None,
            vec![(command, entry.clone())],
            &BTreeMap::new(),
            &BTreeMap::new(),
            (command, None, None, false),
            || vec![TranscriptRow::Message(command, entry)],
        );
        let projection = cache.project(&rows, false, None);
        assert!(projection.live_tail(&rows).is_none());
        if let Some(previous) = previous {
            assert!(!Arc::ptr_eq(&previous, &projection));
        }
        let actual = projection.display().iter().find_map(|row| match row {
            DisplayRow::Reasoning(_, text) => Some(*text),
            _ => None,
        });
        assert_eq!(actual, expected);
        previous = Some(projection);
    }
}
