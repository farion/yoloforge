use super::*;
#[test]
fn workspace_error_requires_visible_matching_command_and_full_cause() {
    let command = CommandId::new();
    let result = factory_core::CommandOutput::WorkspaceError {
        workspace_error: "disk full".into(),
    };
    let mut events = [crate::TaskHistoryEntry {
        sequence: 1,
        created_unix_ms: 10,
        level: crate::TaskHistoryLevel::Error,
        command_id: Some(command),
        message: "Fehler: disk full".into(),
        factory_order: None,
        review_rework: false,
        command_state: None,
        log: None,
    }];
    assert!(workspace_error_shown(events.iter(), command, &result));
    assert!(!workspace_error_shown(
        events.iter(),
        CommandId::new(),
        &result
    ));
    assert!(!workspace_error_shown(std::iter::empty(), command, &result));
    events[0].message = "Fehler".into();
    assert!(!workspace_error_shown(events.iter(), command, &result));
}
#[test]
fn command_history_state_is_typed_and_legacy_entries_still_load() {
    let legacy = serde_json::json!({"sequence":1,"created_unix_ms":1,"message":"Original event","level":"info"});
    let mut entry: crate::TaskHistoryEntry = serde_json::from_value(legacy).unwrap();
    assert_eq!(entry.command_state, None);
    entry.command_state = Some(factory_core::CommandState::Accepted);
    let json = serde_json::to_value(&entry).unwrap();
    assert_eq!(json["command_state"], "accepted");
    assert_eq!(
        serde_json::from_value::<crate::TaskHistoryEntry>(json).unwrap(),
        entry
    );
}
#[test]
fn external_clocks_choose_gaps_without_sorting_native_positions() {
    let native = [100, 300, 200, 500];
    assert_eq!(causal_slot(&native, 0..4, 250), 1);
    assert_eq!(causal_slot(&native, 2..4, 250), 3);
    assert_eq!(causal_slot(&native, 0..4, 900), 4);
    assert_eq!(causal_slot(&native, 0..0, 0), 0);
}
#[test]
fn result_anchor_uses_the_first_terminal_event_not_dispatch_or_later_validation() {
    use crate::{FactoryOrderKind, TaskHistoryEntry, TaskHistoryLevel};
    let command = CommandId::new();
    let event = |sequence, at, level, factory_order| TaskHistoryEntry {
        review_rework: false,
        sequence,
        created_unix_ms: at,
        level,
        factory_order,
        command_state: None,
        command_id: Some(command),
        message: String::new(),
        log: None,
    };
    let events = vec![
        event(
            1,
            100,
            TaskHistoryLevel::Info,
            Some(FactoryOrderKind::Deterministic),
        ),
        event(3, 500, TaskHistoryLevel::Success, None),
        event(2, 300, TaskHistoryLevel::Success, None),
    ];
    assert_eq!(
        completion_time(
            events.iter(),
            command,
            factory_core::CommandState::Succeeded
        ),
        Some(300)
    );
    assert_eq!(
        completion_time(events.iter(), command, factory_core::CommandState::Accepted),
        None
    );
}
#[test]
fn phase_locks_and_questions_do_not_depend_on_the_selected_history_section() {
    use factory_core::TicketState::*;
    assert_eq!(composer_mode(Ready), ComposerMode::Supplement);
    assert_eq!(
        composer_mode(ImplementationPreparing),
        ComposerMode::Supplement
    );
    assert_eq!(composer_mode(InProgress), ComposerMode::Interject);
    assert_eq!(
        composer_mode(ImplementationNeedsReply),
        ComposerMode::Answer
    );
    assert_eq!(composer_mode(Validating), ComposerMode::Locked);
    assert_eq!(composer_mode(DiscussionRunning), ComposerMode::Discussion);
}

#[test]
fn input_history_preserves_images_and_accepts_older_name_only_responses() {
    let legacy = serde_json::json!({"sequence":1,"request_id":RequestId::new(),
        "command_id":null,"accepted_unix_ms":1,"delivered_unix_ms":null,
        "processed_unix_ms":null,"prompt":"More images","attachments":["notes.txt"]});
    let mut input: Input = serde_json::from_value(legacy).unwrap();
    assert!(input.images.is_empty());
    input.images.push(PromptImage {
        name: "clipboard.png".into(),
        mime: "image/png".into(),
        data: "aW1hZ2U=".into(),
    });
    let restored: Input = serde_json::from_value(serde_json::to_value(&input).unwrap()).unwrap();
    assert_eq!(restored.images, input.images);
    assert_eq!(restored.attachments, vec!["notes.txt"]);
}

#[test]
fn shared_phase_contract() {
    let cases = include_str!("../../../../../shared/intent-prompt-modes.tsv");
    for line in cases
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
    {
        let (code, expected) = line.split_once('\t').unwrap();
        let state = factory_core::TicketState::parse(code).unwrap();
        assert_eq!(
            format!("{:?}", composer_mode(state)).to_lowercase(),
            expected,
            "{code}"
        );
    }
}

#[test]
fn both_start_race_orders_keep_accepted_input_with_the_implementation() {
    use factory_core::{CommandState, TicketState::*};
    // Writer order A: admission precedes immutable command creation.
    assert_eq!(admission(Ready, None, false), Admission::Initial);
    // Writer order B: command creation wins, even before Runner ACK.
    for phase in [ImplementationStarting, InProgress] {
        for command in [CommandState::Pending, CommandState::Accepted] {
            assert_eq!(admission(phase, Some(command), false), Admission::Inbox);
            assert_eq!(admission(phase, Some(command), true), Admission::Reject);
        }
    }
    for phase in [
        Validating,
        ValidationStarting,
        IntegrationQueued,
        IntegrationRetry,
        TargetMainPending,
        WaitingAcceptance,
        DiscussionClosed,
    ] {
        for command in [
            None,
            Some(CommandState::Pending),
            Some(CommandState::Accepted),
            Some(CommandState::Succeeded),
        ] {
            assert_eq!(
                admission(phase, command, false),
                Admission::Reject,
                "{phase:?} {command:?}"
            );
        }
    }
    assert_eq!(
        admission(InProgress, Some(CommandState::Succeeded), true),
        Admission::Reject
    );
    assert_eq!(
        admission(ReworkQueued, Some(CommandState::Succeeded), true),
        Admission::Initial
    );
}

#[test]
fn pagination_keeps_older_frontiers_when_a_new_tail_opens_a_gap() {
    let mut pages = CursorFrontier::default();
    pages.observe(None, Some(10), 10..=34);
    pages.observe(None, Some(10), 10..=34);
    assert_eq!(pages.next(), Some(10));
    pages.observe(Some(10), Some(5), 5..10);
    pages.observe(None, Some(100), 100..=124);
    assert_eq!(pages.next(), Some(100));
    pages.observe(Some(100), Some(30), 30..100);
    assert_eq!(pages.next(), Some(5));
    pages.observe(Some(5), None, 1..5);
    assert_eq!(pages.next(), None);
    pages.observe(None, Some(100), 100..=124);
    assert_eq!(
        pages.next(),
        None,
        "Repeated tail reads cannot resurrect a consumed cursor"
    );
}
