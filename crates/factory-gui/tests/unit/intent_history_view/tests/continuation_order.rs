#[test]
fn yolo780_continuation_follows_review_without_sorting_native_message_clocks() {
    let (app, _, root) = setup();
    let mut first = app.tabs[0].intent_history.commands[&root].clone();
    first.created_unix_ms = 100;
    let mut review = first.clone();
    review.id = CommandId::new();
    review.created_unix_ms = 200;
    review.agent_spec.as_mut().unwrap().role = "reviewer".into();
    let mut next = first.clone();
    next.id = CommandId::new();
    next.created_unix_ms = 300;
    next.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
        root_command_id: root,
        previous_command_id: root,
    });
    let commands = BTreeMap::from([
        (root, first.clone()),
        (review.id, review.clone()),
        (next.id, next.clone()),
    ]);
    // The continuation archive repeats the original session, whose native
    // positions all precede the later-created reviewer session.
    let original = vec![
        (
            next.id,
            message(&agent_message_id(root), 1, "Original input"),
        ),
        (next.id, message("risk-answer", 2, "Risks and licenses")),
        (next.id, message(&agent_message_id(next.id), 3, "Rework")),
        (
            next.id,
            message("architecture-approved", 4, "Architecture approved"),
        ),
        (
            next.id,
            message("implementation-tools", 5, "Tools after approval"),
        ),
        (
            review.id,
            message(&agent_message_id(review.id), 6, "Review input"),
        ),
        (
            review.id,
            message("review-rework", 7, "Implementation missing"),
        ),
    ];
    let mut entries = conversation::ordered_messages(
        original.clone().into_iter().chain(original.into_iter()),
        false,
        None,
    );
    order_runs(&commands, &mut entries);
    let ids = entries
        .iter()
        .map(|(_, m)| m.message["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            agent_message_id(root),
            "risk-answer".into(),
            agent_message_id(review.id),
            "review-rework".into(),
            agent_message_id(next.id),
            "architecture-approved".into(),
            "implementation-tools".into()
        ]
    );
    assert_eq!(
        entries.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![root, root, review.id, review.id, next.id, next.id, next.id]
    );
    // Deliberately descending native clocks must not reverse message order.
    assert!(
        entries[0].1.message["time"]["created"].as_u64()
            > entries[1].1.message["time"]["created"].as_u64()
    );
    let native = entries
        .into_iter()
        .map(|(id, m)| conversation::TranscriptRow::Message(id, m))
        .collect();
    let rows = merge_rows(
        native,
        vec![
            Row::Section(first, 0),
            Row::Section(review.clone(), 0),
            Row::Section(next.clone(), 0),
            event(1, 250, review.id),
        ],
    );
    let labels = labels(&rows);
    let position = |id: &str| labels.iter().position(|label| label == id).unwrap();
    assert!(position("review-rework") < position(&format!("section/{}", next.id)));
    assert!(position(&format!("section/{}", next.id)) < position("architecture-approved"));
    assert_eq!(
        labels.len(),
        11,
        "every native row, run boundary and event is retained"
    );
}
