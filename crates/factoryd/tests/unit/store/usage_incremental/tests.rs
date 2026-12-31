use super::*;
fn row(command: CommandId, native: &str, message: &str, tokens: u64) -> Sample {
    Sample {
        project: "00000000-0000-0000-0000-000000000001".parse().unwrap(),
        root: command,
        command,
        command_order: 1,
        sequence: 1,
        native_session: Some(native.as_bytes().to_vec()),
        message: message.into(),
        user: false,
        created: Some(1),
        tokens: Some(tokens),
    }
}
fn assignments(rows: &[Sample], ticket: TicketId) -> Assignments {
    Assignments {
        identities: rows
            .iter()
            .map(|r| (r.command, (r.project, r.root, r.command_order)))
            .collect(),
        owners: rows.iter().map(|r| (r.command, [ticket].into())).collect(),
        prompts: BTreeMap::new(),
    }
}
fn equal(actual: &ObservedTokenTotals, rows: Vec<Sample>, assignments: &Assignments) {
    let expected = aggregate(rows, &assignments.owners, &assignments.prompts);
    assert_eq!(
        serde_json::to_value(actual).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
}
#[test]
fn stateless_incremental_tokens_corrections_deletion_replay_saturation_and_unrelated_sessions() {
    let (a, b) = (CommandId::new(), CommandId::new());
    let ticket = TicketId::new();
    let mut rows = vec![
        row(a, "native-a", "a", u64::MAX),
        row(b, "native-b", "b", 5),
    ];
    let assignments = assignments(&rows, ticket);
    let mut projection = Projection::default();
    let mut totals = ObservedTokenTotals::default();
    projection
        .replace(vec![a, b], rows.clone(), None, &assignments)
        .publish(&mut totals);
    equal(&totals, rows.clone(), &assignments);
    for value in [7, 0, u64::MAX, 9] {
        rows[0].tokens = Some(value);
        for _ in 0..2 {
            projection
                .replace(
                    vec![a],
                    vec![rows[0].clone()],
                    Some(&assignments),
                    &assignments,
                )
                .publish(&mut totals);
            equal(&totals, rows.clone(), &assignments);
            assert!(
                !projection.recomputed.contains(&b),
                "Unrelated sessions must not be reaggregated"
            );
        }
    }
    rows[0].tokens = None;
    projection
        .replace(
            vec![a],
            vec![rows[0].clone()],
            Some(&assignments),
            &assignments,
        )
        .publish(&mut totals);
    equal(&totals, rows.clone(), &assignments);
    assert!(
        !totals.by_session.contains_key(&a),
        "Missing is not a measured zero"
    );
    rows[0].tokens = Some(u64::MAX);
    projection
        .replace(
            vec![a],
            vec![rows[0].clone()],
            Some(&assignments),
            &assignments,
        )
        .publish(&mut totals);
    projection
        .replace(vec![a], vec![], Some(&assignments), &assignments)
        .publish(&mut totals);
    equal(&totals, vec![rows[1].clone()], &assignments);
    assert_eq!(totals.by_intent.get(&ticket), Some(&5));
}
#[test]
fn stateless_incremental_tokens_merge_split_aliases_and_reassign_without_new_measurements() {
    let (a, b, c) = (CommandId::new(), CommandId::new(), CommandId::new());
    let ticket = TicketId::new();
    let other = TicketId::new();
    let mut rows = vec![
        row(a, "native-a", "same-message", 10),
        row(b, "native-b", "same-message", 20),
        row(c, "native-c", "other", 30),
    ];
    rows[1].command_order = 2;
    rows[2].command_order = 3;
    rows[0].native_session = None;
    let mut assignments = assignments(&rows, ticket);
    let mut projection = Projection::default();
    let mut totals = ObservedTokenTotals::default();
    projection
        .replace(vec![a, b, c], rows.clone(), None, &assignments)
        .publish(&mut totals);
    equal(&totals, rows.clone(), &assignments);
    rows[1].message = "different-message".into();
    projection
        .replace(
            vec![b],
            vec![rows[1].clone()],
            Some(&assignments),
            &assignments,
        )
        .publish(&mut totals);
    equal(&totals, rows.clone(), &assignments);
    assert!(!projection.recomputed.contains(&c));
    let previous = assignments.clone();
    assignments.owners.insert(a, [other].into());
    projection
        .replace(vec![], vec![], Some(&previous), &assignments)
        .publish(&mut totals);
    equal(&totals, rows.clone(), &assignments);
    assert!(!projection.recomputed.contains(&b));
    assert!(!projection.recomputed.contains(&c));
    rows[0].native_session = Some(b"native-b".to_vec());
    projection
        .replace(
            vec![a],
            vec![rows[0].clone()],
            Some(&assignments),
            &assignments,
        )
        .publish(&mut totals);
    equal(&totals, rows.clone(), &assignments);
    assert!(!projection.recomputed.contains(&c));
}
#[test]
fn stateless_incremental_tokens_reassign_prompt_archived_by_another_command() {
    let (a, b) = (CommandId::new(), CommandId::new());
    let ticket = TicketId::new();
    let other = TicketId::new();
    let mut prompt = row(a, "native-a", &agent_message_id(b), 0);
    prompt.user = true;
    prompt.tokens = None;
    let answer = row(a, "native-a", "answer", 10);
    let mut assignments = assignments(&[answer.clone()], ticket);
    assignments.identities.insert(b, (answer.project, b, 2));
    assignments.owners.insert(b, [other].into());
    assignments.prompts.insert(agent_message_id(b), b);
    let rows = vec![prompt, answer];
    let mut projection = Projection::default();
    let mut totals = ObservedTokenTotals::default();
    projection
        .replace(vec![a], rows.clone(), None, &assignments)
        .publish(&mut totals);
    equal(&totals, rows.clone(), &assignments);
    let previous = assignments.clone();
    assignments.owners.insert(b, [ticket].into());
    projection
        .replace(vec![], vec![], Some(&previous), &assignments)
        .publish(&mut totals);
    equal(&totals, rows, &assignments);
    assert_eq!(totals.by_intent.get(&ticket), Some(&10));
    assert!(!totals.by_intent.contains_key(&other));
}
