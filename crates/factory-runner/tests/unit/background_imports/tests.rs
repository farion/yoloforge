use super::*;

#[tokio::test]
async fn an_idle_import_lane_has_no_sampling_deadline_and_can_be_cancelled() {
    let (stop, stopped) = oneshot::channel::<()>();
    let task = tokio::spawn(async move {
        tokio::select! {_=stopped=>42,_=wait_until(None)=>panic!("Idle imports must never wake on a clock")}
    });
    tokio::task::yield_now().await;
    assert!(!task.is_finished());
    drop(stop);
    assert_eq!(task.await.unwrap(), 42);
}

#[tokio::test]
async fn only_a_durable_due_time_or_concrete_failure_creates_a_timer() {
    assert!(deadline(None).is_none());
    let now = crate::startup::unix_ms();
    let due = deadline(Some(now + 60_000)).unwrap();
    assert!(due > Instant::now() + Duration::from_secs(59));
    wait_until(deadline(Some(now.saturating_sub(1)))).await;
    assert_eq!(RETRY, Duration::from_secs(30));
}

#[test]
fn import_notifications_ignore_own_sqlite_commits_but_see_other_lanes() {
    let directory = tempfile::tempdir().unwrap();
    let journal = Journal::open(
        &directory.path().join("runner.sqlite3"),
        "http://factory",
        factory_core::RunnerId::new(),
    )
    .unwrap();
    let lane = journal.maintenance_lane().unwrap();
    let before = journal.import_version().unwrap();
    assert_eq!(journal.archive_backfill_deadline().unwrap(), None);
    assert_eq!(journal.statistics_deadline().unwrap(), None);
    journal
        .db
        .execute(
            "UPDATE statistics_discovery SET after_rowid=after_rowid+1",
            [],
        )
        .unwrap();
    assert_eq!(
        journal.import_version().unwrap(),
        before,
        "Own cursor writes cannot trigger a feedback loop"
    );
    lane.db
        .execute(
            "UPDATE statistics_discovery SET after_rowid=after_rowid+1",
            [],
        )
        .unwrap();
    assert_ne!(journal.import_version().unwrap(), before);
}

#[test]
fn caught_up_statistics_park_until_an_input_changes_without_retiring_their_cursor() {
    use factory_core::*;
    let directory = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let journal = Journal::open(
        &directory.path().join("runner.sqlite3"),
        "http://factory",
        runner,
    )
    .unwrap();
    let command = RunnerCommand {
        id: CommandId::new(),
        stream_id: StreamId::new(),
        runner_id: runner,
        ownership_epoch: 1,
        kind: CommandKind::CheckOpenCode,
        state: CommandState::Pending,
        created_unix_ms: 1,
        intent_key: None,
        result: None,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
    };
    let record = journal.receive(command.clone()).unwrap();
    journal.statistics_discover().unwrap();
    journal
        .statistics_enqueue_source(&command, "session", None)
        .unwrap();
    let session = journal.statistics_session(1).unwrap().unwrap();
    journal
        .statistics_progress(
            &session,
            &record,
            7,
            crate::journal::statistics::PARKED,
            &[],
            None,
            1,
        )
        .unwrap();
    assert!(journal.statistics_session(1000).unwrap().is_none());
    assert_eq!(journal.statistics_deadline().unwrap(), None);
    journal
        .statistics_enqueue_source(&command, "unrelated", None)
        .unwrap();
    let unrelated = journal.statistics_session(1000).unwrap().unwrap();
    journal
        .statistics_progress(
            &unrelated,
            &record,
            11,
            crate::journal::statistics::PARKED,
            &[],
            None,
            1,
        )
        .unwrap();
    let other_lane = journal.maintenance_lane().unwrap();
    other_lane.save(&record).unwrap();
    assert!(
        journal.statistics_session(1000).unwrap().is_none(),
        "Unchanged command receipts on another lane must not wake parked historical sources"
    );
    journal.wake_statistics_finalizations().unwrap();
    assert!(
        journal.statistics_session(1000).unwrap().is_none(),
        "Factory revisions must not rescan sources without a pending publication finalization"
    );
    let active = std::collections::BTreeSet::from(["session".into()]);
    for now in [1000, 1200, 1800, 2999] {
        journal.wake_statistics_sources(&active, now).unwrap();
        assert!(journal.statistics_session(now).unwrap().is_none());
        assert_eq!(journal.statistics_deadline().unwrap(), Some(3000));
    }
    let session = journal.statistics_session(3000).unwrap().unwrap();
    assert_eq!(session.after, 7);
    journal.statistics_retired("session").unwrap();
    journal.wake_statistics_sources(&active, 4000).unwrap();
    assert!(journal.statistics_session(u64::MAX-2).unwrap().is_none(),
        "Retired sources stay retired and another session's native event leaves unrelated history parked");
    let mut published = record.clone();
    published.publication_notice = Some(PublicationNotice {
        unix_ms: 2,
        outcome: PublicationOutcome::NotPublished,
    });
    journal.save(&published).unwrap();
    assert_eq!(
        journal.statistics_session(1000).unwrap().unwrap().id,
        "unrelated",
        "A genuinely changed publication boundary must wake its pending statistics"
    );
}

#[test]
fn historical_discovery_drains_existing_commands_without_an_idle_timer_or_native_history_reads() {
    use clap::Parser;
    let directory = tempfile::tempdir().unwrap();
    let runner = factory_core::RunnerId::new();
    let journal = Journal::open(
        &directory.path().join("runner.sqlite3"),
        "http://factory",
        runner,
    )
    .unwrap();
    let args = Args::parse_from([
        "runner",
        "--id",
        &runner.to_string(),
        "--name",
        "test",
        "--server",
        "http://factory",
    ]);
    assert!(journal.import_registrations(&args).unwrap().is_empty());
    assert!(journal.archive_backfill_deadline().unwrap().is_none());
    for _ in 0..17 {
        let command=serde_json::from_value(serde_json::json!({
            "id":factory_core::CommandId::new(),"stream_id":factory_core::StreamId::new(),
            "runner_id":runner,"ownership_epoch":1,"kind":"check_open_code","state":"pending","created_unix_ms":1
        })).unwrap();
        journal.receive(command).unwrap();
    }
    assert_eq!(journal.statistics_deadline().unwrap(), Some(0));
    journal.statistics_discover().unwrap();
    assert_eq!(
        journal.statistics_deadline().unwrap(),
        Some(0),
        "Existing commands beyond the first page must not be stranded"
    );
    journal.statistics_discover().unwrap();
    assert_eq!(journal.statistics_deadline().unwrap(), None);
    assert!(
        journal.import_registrations(&args).unwrap().is_empty(),
        "Control commands do not create native history subscriptions"
    );
}
