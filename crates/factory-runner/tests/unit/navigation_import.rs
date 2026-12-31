use super::*;
#[test]
fn navigation_restart_only_sends_changed_processes() {
    let mut family = Family::default();
    family.restore_completed(&NavigationPresence {
        navigation: false,
        questions: false,
        completed_shells: BTreeMap::from([("done".into(), (1, "exited".into(), Some(40), 13))]),
    });
    let done = NativeShell {
        id: "done".into(),
        started_unix_ms: 1,
        status: "exited".into(),
        ended_unix_ms: Some(40),
        output_cursor: 13,
        output_size: 13,
        output_start: 13,
        session_id: "parent".into(),
        command: "example".into(),
        ..Default::default()
    };
    let mut live = NativeShell {
        id: "live".into(),
        status: "running".into(),
        ..Default::default()
    };
    family.shells.push(live.clone());
    assert!(family
        .changed_shells(&[done.clone(), live.clone()])
        .is_empty());
    live.output = "a".into();
    live.output_cursor = 1;
    live.output_size = 10;
    assert_eq!(family.changed_shells(&[done, live.clone()]), vec![live]);
}
#[test]
fn idle_native_question_waits_for_factory_input_without_periodic_reads() {
    let id = CommandId::new();
    let now = Instant::now();
    let mut state = State::default();
    state.families.insert(
        id,
        Family {
            attempted: Some(id),
            waiting_for_answer: true,
            ..Default::default()
        },
    );
    assert_eq!(state.deadline(), None);
    assert!(state
        .select(
            vec![(id, id)],
            &BTreeSet::new(),
            now + Duration::from_secs(3600)
        )
        .is_empty());
    state.factory_changed(now, Some(&[CommandId::new()]));
    assert_eq!(state.deadline(), None);
    state.factory_changed(now, Some(&[id]));
    assert_eq!(
        state.select(vec![(id, id)], &BTreeSet::new(), now),
        vec![(id, id)]
    );
}
#[test]
fn navigation_process_followup_survives_an_idle_agent_and_only_parks_after_native_exit() {
    let now = Instant::now();
    let mut shells = vec![NativeShell {
        id: "sh_work".into(),
        status: "running".into(),
        ..Default::default()
    }];
    assert_eq!(
        follow_deadline(&shells, false, now),
        Some(now + Duration::from_secs(2))
    );
    shells[0].status = "exited".into();
    assert_eq!(follow_deadline(&shells, false, now), None);
    shells[0].output_size = 200;
    assert_eq!(
        follow_deadline(&shells, false, now),
        Some(now),
        "Output pages drain without waiting for another agent event"
    );
    shells[0].output_cursor = 200;
    assert!(
        follow_deadline(&shells, true, now).is_some(),
        "Native input is delivered even after the parent settles"
    );
}
#[test]
fn navigation_reuses_native_family_events_and_retries_only_after_a_real_wakeup_or_deadline() {
    let id = CommandId::new();
    let now = Instant::now();
    let mut family = Family {
        attempted: Some(id),
        next: Some(now + Duration::from_secs(8)),
        ..Default::default()
    };
    assert!(!family.needs_refresh(id, "main", &BTreeSet::new(), now));
    assert!(family.needs_refresh(id, "main", &BTreeSet::new(), now + Duration::from_secs(8)));
    family.native.insert("child".into(), serde_json::json!({}));
    assert!(family.needs_refresh(id, "main", &BTreeSet::from(["child".into()]), now));
    assert!(!family.needs_refresh(id, "main", &BTreeSet::from(["another-main".into()]), now));
    assert!(
        family.needs_refresh(CommandId::new(), "main", &BTreeSet::new(), now),
        "A continuation is new work, not a second child"
    );
}

#[test]
fn navigation_deletion_fence_stops_even_native_events_without_erasing_inventory() {
    let id = CommandId::new();
    let now = Instant::now();
    let mut family = Family {
        attempted: Some(id),
        next: Some(now),
        ..Default::default()
    };
    family
        .native
        .insert("child".into(), serde_json::json!({"retained":true}));
    let error = factory_protocol::client::ClientError::Http {
        status: reqwest::StatusCode::CONFLICT,
        code: Some(factory_protocol::ErrorCode::SessionPurging),
        current_revision: None,
        detail: None,
    }
    .into();
    family.failed(&error);
    assert!(family.purging);
    assert_eq!(family.next, None);
    assert!(!family.needs_refresh(
        CommandId::new(),
        "main",
        &BTreeSet::from(["child".into()]),
        now
    ));
    assert_eq!(family.native["child"]["retained"], true);
}

#[test]
fn missing_native_resources_park_but_transient_failures_keep_the_retry() {
    let id = CommandId::new();
    let now = Instant::now();
    let mut family = Family {
        attempted: Some(id),
        next: Some(now),
        ..Default::default()
    };
    family.failed(
        &factory_opencode::RequestFailure {
            status: reqwest::StatusCode::NOT_FOUND,
            method: reqwest::Method::GET,
            operation: "/api/session/main/form".into(),
            validation: vec![],
            rpc_code: None,
        }
        .into(),
    );
    assert_eq!(family.next, None);
    assert!(!family.needs_refresh(id, "main", &BTreeSet::new(), now + Duration::from_secs(60)));
    assert!(family.needs_refresh(id, "main", &BTreeSet::from(["main".into()]), now));
    assert!(family.needs_refresh(CommandId::new(), "main", &BTreeSet::new(), now));
    family.next = Some(now);
    family.failed(
        &factory_protocol::client::ClientError::Transport("connection reset".into()).into(),
    );
    assert_eq!(family.next, Some(now));
}

#[test]
fn historical_navigation_is_bounded_and_round_robin_without_stranding_old_sessions() {
    let now = Instant::now();
    let ids = (0..753)
        .map(|_| {
            let id = CommandId::new();
            (id, id)
        })
        .collect::<Vec<_>>();
    let mut state = State::default();
    let mut visited = BTreeSet::new();
    while visited.len() < ids.len() {
        let selected = state.select(ids.clone(), &BTreeSet::new(), now);
        assert!(!selected.is_empty());
        assert!(selected.len() <= FAMILIES_PER_STEP);
        for (id, root) in selected {
            assert!(
                visited.insert(id),
                "A retry must not starve sessions later in the inventory"
            );
            let family = state.families.get_mut(&root).unwrap();
            family.attempted = Some(id);
            family.next = Some(now + Duration::from_secs(8));
        }
        if visited.len() < ids.len() {
            assert_eq!(state.deadline(), Some(now));
        }
    }
    assert_eq!(state.deadline(), Some(now + Duration::from_secs(8)));
    assert!(state.select(vec![], &BTreeSet::new(), now).is_empty());
    assert!(state.families.is_empty());
}

#[test]
fn deferred_native_events_are_not_lost_at_the_batch_boundary() {
    let now = Instant::now();
    let ids = (0..FAMILIES_PER_STEP + 1)
        .map(|_| {
            let id = CommandId::new();
            (id, id)
        })
        .collect::<Vec<_>>();
    let mut state = State::default();
    for (id, root) in &ids {
        state.families.insert(
            *root,
            Family {
                attempted: Some(*id),
                ..Default::default()
            },
        );
    }
    let dirty = ids
        .iter()
        .map(|(_, root)| agent_session_id(*root))
        .collect();
    assert_eq!(
        state.select(ids.clone(), &dirty, now).len(),
        FAMILIES_PER_STEP
    );
    let selected = state.select(ids.clone(), &BTreeSet::new(), now);
    assert_eq!(selected, vec![*ids.last().unwrap()]);
}
