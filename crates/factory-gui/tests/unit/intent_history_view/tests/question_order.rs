fn historical_question(command: CommandId, at: Option<u64>) -> conversation::TranscriptRow {
    let app = crate::tests::fixture();
    let mut question = app.snapshot.as_ref().unwrap().questions[0].clone();
    question.command_id = command;
    question.observed_unix_ms = at;
    question.state = QuestionState::Answered;
    conversation::TranscriptRow::Question(question)
}

#[test]
fn leading_answered_questions_follow_start_events_even_without_native_messages() {
    let (app, _, root) = setup();
    for messages in [vec![], vec![native(root, "later", 900)]] {
        let mut native = vec![
            historical_question(root, Some(600)),
            historical_question(root, Some(750)),
        ];
        native.extend(messages);
        let mut unscoped = event(1, 100, root);
        if let Row::Event(e) = &mut unscoped {
            e.command_id = None;
        }
        let rows = merge_rows(
            native,
            vec![unscoped, event(2, 200, root), event(3, 700, root)],
        );
        let mut expected = vec!["event/1", "event/2", "other", "event/3", "other"];
        if rows.len() == 6 {
            expected.push("later");
        }
        assert_eq!(labels(&rows), expected);
        // Questions must not be pulled in front of their execution section.
        let command = app.tabs[0].intent_history.commands[&root].clone();
        let rows = merge_rows(
            vec![historical_question(root, Some(600))],
            vec![Row::Section(command, 1)],
        );
        assert!(matches!(rows[0], Row::Section(..)));
    }
}

#[test]
fn question_time_not_previous_message_time_selects_the_event_gap() {
    let (_, _, root) = setup();
    let rows = merge_rows(
        vec![
            native(root, "before", 100),
            historical_question(root, Some(600)),
            native(root, "after", 900),
        ],
        vec![event(1, 500, root), event(2, 700, root)],
    );
    assert_eq!(
        labels(&rows),
        ["before", "event/1", "other", "event/2", "after"]
    );
}

#[test]
fn question_clocks_never_reorder_native_messages_or_their_question_anchor() {
    let (_, _, root) = setup();
    let rows = merge_rows(
        vec![
            native(root, "source", 900),
            historical_question(root, Some(600)),
            native(root, "continuation", 100),
        ],
        vec![event(1, 500, root)],
    );
    assert_eq!(
        labels(&rows),
        ["event/1", "source", "other", "continuation"]
    );
    let rows = merge_rows(
        vec![
            native(root, "source", 100),
            historical_question(root, None),
            native(root, "continuation", 900),
        ],
        vec![event(1, 500, root)],
    );
    assert_eq!(
        labels(&rows),
        ["source", "other", "event/1", "continuation"]
    );
}
