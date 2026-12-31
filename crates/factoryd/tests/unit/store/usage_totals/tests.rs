use super::*;

#[test]
fn stateless_token_assignment_history_has_a_covering_event_index() {
    for schema in [
        include_str!("../../../../postgres/169_token_assignment_event_lookup.sql"),
        include_str!("../../../../postgres/current/indexes.sql"),
    ] {
        let index = schema
            .split_once("events_token_assignments ON events(kind,aggregate_id)")
            .unwrap()
            .1
            .split_once(';')
            .unwrap()
            .0;
        assert!(index.contains("INCLUDE(command_id,previous_command_id,previous_root_id)"));
        assert!(index.contains("WHERE kind IN"));
        let branches = ASSIGNMENTS
            .split("FROM events WHERE aggregate_id IN (SELECT id FROM scoped) AND kind IN")
            .skip(1);
        assert_eq!(branches.clone().count(), 3);
        for branch in branches {
            let kinds = branch.split('(').nth(1).unwrap().split(')').next().unwrap();
            for kind in kinds.split(',').map(str::trim) {
                assert!(index.contains(kind), "Missing assignment kind {kind}");
            }
        }
    }
}

#[test]
fn stateless_totals_incremental_replacement_handles_corrections_deletion_and_replay() {
    let a = CommandId::new();
    let b = CommandId::new();
    let mut projection = incremental::Projection::default();
    let mut totals = ObservedTokenTotals::default();
    let original = sample(a, a, "a", 1, Some(20));
    let project = original.project;
    let ticket = TicketId::new();
    let assignments = Assignments {
        identities: BTreeMap::from([(a, (project, a, 1)), (b, (project, b, 2))]),
        owners: BTreeMap::from([(a, BTreeSet::from([ticket])), (b, BTreeSet::from([ticket]))]),
        ..Assignments::default()
    };
    projection
        .replace(
            vec![],
            vec![original, sample(b, b, "b", 2, Some(30))],
            None,
            &assignments,
        )
        .publish(&mut totals);
    assert_eq!(totals.by_intent[&ticket], 50);
    for _ in 0..2 {
        projection
            .replace(
                vec![a],
                vec![sample(a, a, "a", 1, Some(5))],
                Some(&assignments),
                &assignments,
            )
            .publish(&mut totals);
        assert_eq!(totals.by_execution, BTreeMap::from([(a, 5), (b, 30)]));
        assert_eq!(totals.by_intent[&ticket], 35);
    }
    projection
        .replace(vec![a], vec![], Some(&assignments), &assignments)
        .publish(&mut totals);
    assert_eq!(totals.by_execution, BTreeMap::from([(b, 30)]));
    assert_eq!(totals.by_intent[&ticket], 30);
}

#[test]
fn stateless_totals_refresh_uses_dirty_commands_and_reserved_background_capacity() {
    assert_eq!(sample_filter(true, 0), Some(""));
    assert_eq!(sample_filter(true, 1), Some(""));
    assert_eq!(sample_filter(false, 0), None);
    assert_eq!(
        sample_filter(false, 1),
        Some(" AND m.command_id=ANY($2::text[])")
    );
    let schema = include_str!("../../../../postgres/current/token_projection.sql");
    assert!(include_str!("../../../../postgres/196_targeted_work.sql")
        .contains("DROP TRIGGER IF EXISTS token_projection_dirty"));
    assert!(schema.contains("revision bigserial"));
    assert!(schema.contains("revision=excluded.revision"));
}

#[test]
fn stateless_token_assignment_refresh_does_not_follow_status_only_events() {
    let a = CommandId::new();
    let b = CommandId::new();
    let project = ProjectId::new();
    let known = Assignments {
        identities: BTreeMap::from([(a, (project, a, 1)), (b, (project, a, 2))]),
        ..Assignments::default()
    };
    assert!(assignment_refresh_required(None, []));
    assert!(assignment_refresh_required(None, [(a, true)]));
    assert!(!assignment_refresh_required(Some(&known), []));
    assert!(!assignment_refresh_required(
        Some(&known),
        [(a, false), (b, false)]
    ));
    assert!(assignment_refresh_required(
        Some(&known),
        [(a, false), (b, true)]
    ));
    assert!(assignment_refresh_required(
        Some(&known),
        [(a, false), (CommandId::new(), false)]
    ));
    assert!(DIRTY_COMMANDS.contains(
        "SELECT w.command_id,w.revision,w.assignment_dirty FROM token_projection_work w"
    ));
    assert!(DIRTY_COMMANDS.contains("WHERE s.project_id=$1 ORDER BY w.revision LIMIT 64"));
    assert!(ASSIGNMENTS.contains("SELECT id FROM tickets WHERE project_id=$1"));
    assert!(!DIRTY_COMMANDS.contains("FROM events"));
}

fn sample(
    command: CommandId,
    root: CommandId,
    message: &str,
    time: i64,
    tokens: Option<u64>,
) -> Sample {
    Sample {
        project: "00000000-0000-0000-0000-000000000001".parse().unwrap(),
        root,
        command,
        command_order: 1,
        sequence: time as u64,
        native_session: Some(b"native".to_vec()),
        message: message.into(),
        user: false,
        created: Some(time),
        tokens,
    }
}

#[test]
fn stateless_totals_deduplicate_overlapping_roots_replays_and_missing_native_ids() {
    let root = CommandId::new();
    let tail = CommandId::new();
    let ticket = TicketId::new();
    let owners = [(root, [ticket].into()), (tail, [ticket].into())].into();
    let mut old = sample(root, root, "answer", 2, Some(10));
    old.native_session = None;
    let mut current = sample(tail, tail, "answer", 2, Some(17));
    current.command_order = 2;
    let data = vec![
        old,
        current.clone(),
        current,
        sample(tail, tail, "missing", 3, None),
    ];
    let totals = aggregate(data.clone(), &owners, &BTreeMap::new());
    assert_eq!(totals.by_intent.get(&ticket), Some(&17));
    assert_eq!(totals.by_session.get(&root), Some(&17));
    // Historical samples without sessionID resolve through native message
    // identity; later native headers preserve the same total.
    let mut data = data;
    data.push(sample(root, root, "missing", 3, None));
    let totals = aggregate(data.clone(), &owners, &BTreeMap::new());
    assert_eq!(totals.by_intent.get(&ticket), Some(&17));
    assert_eq!(totals.by_session, [(root, 17), (tail, 17)].into());
    let rebuilt = aggregate(data.clone(), &owners, &BTreeMap::new());
    let replayed = aggregate(
        (0..3).flat_map(|_| data.clone()).collect(),
        &owners,
        &BTreeMap::new(),
    );
    assert_eq!(
        serde_json::to_value(&totals).unwrap(),
        serde_json::to_value(&rebuilt).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&rebuilt).unwrap(),
        serde_json::to_value(&replayed).unwrap()
    );
}

#[test]
fn stateless_totals_sum_all_phases_retries_and_chat_turns_without_cross_intent_leakage() {
    let work = CommandId::new();
    let retry = CommandId::new();
    let review = CommandId::new();
    let other = CommandId::new();
    let ticket = TicketId::new();
    let second = TicketId::new();
    let owners = [
        (work, [ticket].into()),
        (retry, [ticket].into()),
        (review, [ticket].into()),
        (other, [second].into()),
    ]
    .into();
    let mut prompts = BTreeMap::new();
    let mut data = vec![];
    for (i, (command, tokens)) in [(work, 10), (retry, 20), (review, 30), (other, 40)]
        .into_iter()
        .enumerate()
    {
        let mut user = sample(
            command,
            work,
            &agent_message_id(command),
            (i * 4 + 1) as i64,
            None,
        );
        user.user = true;
        prompts.insert(user.message.clone(), command);
        data.push(user);
        data.push(sample(
            command,
            work,
            &format!("answer-{i}"),
            (i * 4 + 2) as i64,
            Some(tokens),
        ));
    }
    let mut manual = sample(other, work, "manual", 17, None);
    manual.user = true;
    data.extend([manual, sample(other, work, "manual-answer", 18, Some(5))]);
    let totals = aggregate(data.clone(), &owners, &prompts);
    assert_eq!(totals.by_intent, [(ticket, 60), (second, 45)].into());
    assert_eq!(totals.by_session.get(&work), Some(&105));
    // Independently restarted review session adds to the same intent.
    let mut phase = sample(review, review, "new-phase", 19, Some(7));
    phase.native_session = Some(b"review-restart".to_vec());
    data.push(phase);
    let totals = aggregate(data, &owners, &prompts);
    assert_eq!(totals.by_intent.get(&ticket), Some(&67));
    assert_eq!(totals.by_session.get(&work), Some(&105));
    assert_eq!(totals.by_session.get(&review), Some(&7));
}

#[test]
fn stateless_totals_keep_absent_measurements_distinct_from_zero_and_saturate() {
    let command = CommandId::new();
    let owners = BTreeMap::new();
    let prompts = BTreeMap::new();
    assert!(aggregate(
        vec![sample(command, command, "missing", 1, None)],
        &owners,
        &prompts
    )
    .by_session
    .is_empty());
    assert_eq!(
        aggregate(
            vec![sample(command, command, "zero", 1, Some(0))],
            &owners,
            &prompts
        )
        .by_session
        .get(&command),
        Some(&0)
    );
    assert_eq!(
        aggregate(
            vec![
                sample(command, command, "a", 1, Some(u64::MAX)),
                sample(command, command, "b", 2, Some(1))
            ],
            &owners,
            &prompts
        )
        .by_session
        .get(&command),
        Some(&u64::MAX)
    );
}

#[test]
fn stateless_totals_late_backfill_cannot_replace_newer_command_measurements() {
    let root = CommandId::new();
    let tail = CommandId::new();
    let ticket = TicketId::new();
    let owners = [(root, [ticket].into()), (tail, [ticket].into())].into();
    let mut latest = sample(tail, root, "answer", 2, Some(20));
    latest.command_order = 2;
    let mut backfill = sample(root, root, "answer", 2, Some(999));
    backfill.sequence = 100;
    let totals = aggregate(vec![latest, backfill], &owners, &BTreeMap::new());
    assert_eq!(totals.by_intent.get(&ticket), Some(&20));
    assert_eq!(totals.by_session.get(&root), Some(&20));
}

#[test]
fn stateless_totals_partial_sync_does_not_erase_archived_measurements() {
    let root = CommandId::new();
    let tail = CommandId::new();
    let ticket = TicketId::new();
    let owners = [(root, [ticket].into()), (tail, [ticket].into())].into();
    let measured = sample(root, root, "answer", 2, Some(20));
    let mut partial = sample(tail, root, "answer", 2, None);
    partial.command_order = 2;
    partial.sequence = 100;
    let totals = aggregate(vec![measured, partial], &owners, &BTreeMap::new());
    assert_eq!(totals.by_intent.get(&ticket), Some(&20));
    assert_eq!(totals.by_session.get(&root), Some(&20));
}

#[test]
fn stateless_totals_identical_message_ids_in_distinct_native_sessions_are_not_merged() {
    let first = CommandId::new();
    let second = CommandId::new();
    let ticket = TicketId::new();
    let owners = [(first, [ticket].into()), (second, [ticket].into())].into();
    let a = sample(first, first, "answer", 2, Some(10));
    let mut b = sample(second, second, "answer", 2, Some(20));
    b.native_session = Some(b"another-native-session".to_vec());
    let totals = aggregate(vec![a, b], &owners, &BTreeMap::new());
    assert_eq!(totals.by_intent.get(&ticket), Some(&30));
    assert_eq!(totals.by_session, [(first, 10), (second, 20)].into());
    let mut a = sample(first, first, "answer", 2, Some(10));
    let mut b = sample(second, second, "answer", 2, Some(20));
    a.native_session = None;
    b.native_session = Some(vec![]);
    let totals = aggregate(vec![a, b], &owners, &BTreeMap::new());
    assert_eq!(totals.by_intent.get(&ticket), Some(&30));
    assert_eq!(totals.by_session, [(first, 10), (second, 20)].into());
}

#[test]
fn stateless_totals_assignment_sources_include_history_and_all_factory_phases() {
    for source in [
        "scheduler_runs",
        "validations",
        "task_routing",
        "task_title_runs",
        "workspace_recoveries",
        "manual_sessions",
        "project_integrations",
        "integration_merger_commands",
        "previous_command_id",
        "previous_root_id",
    ] {
        assert!(ASSIGNMENTS.contains(source), "{source}");
    }
    assert!(!ASSIGNMENTS.contains("retired=0"));
}

#[test]
fn stateless_totals_continuations_inherit_the_previous_assignment_not_a_reused_root() {
    let root = CommandId::new();
    let other = CommandId::new();
    let tail = CommandId::new();
    let next = CommandId::new();
    let ticket = TicketId::new();
    let second = TicketId::new();
    let mut owners = [(root, [ticket].into()), (other, [second].into())].into();
    let previous = [(other, root), (tail, other), (next, tail)].into();
    inherit_owners(&mut owners, &previous);
    assert_eq!(owners[&root], [ticket].into());
    assert_eq!(owners[&other], [second].into());
    assert_eq!(owners[&tail], [second].into());
    assert_eq!(owners[&next], [second].into());
    let first = owners.clone();
    inherit_owners(&mut owners, &previous);
    assert_eq!(owners, first);
}
