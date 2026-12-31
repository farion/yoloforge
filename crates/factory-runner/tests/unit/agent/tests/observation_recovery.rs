async fn check_observation_recovery(
    automatic_model: bool,
    dir: &tempfile::TempDir,
    args: Args,
    journal: Journal,
    mut record: Record,
    mode: Arc<AtomicUsize>,
    posts: Arc<AtomicUsize>,
) {
    let runner = args.id;
    let before = serde_json::to_value(&record.command.agent_progress).unwrap();
    let registration = args.opencode_registration.as_ref().unwrap();
    let credentials = std::fs::read(registration).unwrap();
    std::fs::write(
        registration,
        br#"{"url":"http://127.0.0.1:0","password":"test"}"#,
    )
    .unwrap();
    let error = step(&journal, &mut record, &args, None).await.unwrap_err();
    assert!(error
        .downcast_ref::<factory_opencode::ObservationReadFailed>()
        .is_some());
    assert_eq!(
        serde_json::to_value(&record.command.agent_progress).unwrap(),
        before
    );
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    std::fs::write(registration, credentials).unwrap();
    // An incompatible API is a concrete upgrade failure, not a transient read
    // outage. Keep the retained execution intact and never try another API.
    mode.store(12, Ordering::SeqCst);
    let incompatible_execution = serde_json::to_value(&record.agent).unwrap();
    let incompatible = step(&journal, &mut record, &args, None).await.unwrap();
    assert_eq!(incompatible.phase, AgentPhase::Failed);
    assert!(
        incompatible.summary.contains("9.0.0")
            && incompatible.summary.contains("aktualisieren")
            && incompatible
                .summary
                .contains(factory_opencode::distribution::VERSION)
    );
    assert_eq!(
        serde_json::to_value(&record.agent).unwrap(),
        incompatible_execution
    );
    assert_eq!(
        serde_json::to_value(&record.command.agent_progress).unwrap(),
        before
    );
    assert_eq!(
        posts.load(Ordering::SeqCst),
        0,
        "Version rejection must not send a prompt or reconstruct a session"
    );
    for failed_health in [11, 13].into_iter().chain((!automatic_model).then_some(14)) {
        mode.store(failed_health, Ordering::SeqCst);
        let error = step(&journal, &mut record, &args, None).await.unwrap_err();
        assert!(
            error
                .downcast_ref::<factory_opencode::ObservationReadFailed>()
                .is_some(),
            "The polling loop must recognize the observation failure without restarting the runner"
        );
        assert_eq!(
            serde_json::to_value(&record.command.agent_progress).unwrap(),
            before
        );
        let restored = journal.receive(record.command.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&restored.command.agent_progress).unwrap(),
            before
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            0,
            "Failed health reads cannot trigger any external write"
        );
    }
    if !automatic_model {
        mode.store(15, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Running,
            "The same native session is observed again automatically after recovery"
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            0,
            "Recovery must not replay the prompt"
        );
    }
    if !automatic_model {
        let mut managed = args.clone();
        managed.managed_opencode = Some(dir.path().join("managed.json"));
        for native_mode in [46, 47] {
            mode.store(native_mode, Ordering::SeqCst);
            assert_eq!(
                step(&journal, &mut record, &managed, None)
                    .await
                    .unwrap()
                    .phase,
                AgentPhase::Finalizing,
                "An active native claim fences replacement even without a session projection"
            );
        }
        mode.store(48, Ordering::SeqCst);
        assert!(
            step(&journal, &mut record, &managed, None).await.is_err(),
            "Unreadable recovery claims never authorize replacement"
        );
        assert_eq!(posts.load(Ordering::SeqCst), 0);
    }
    mode.store(0, Ordering::SeqCst);
    for _ in 0..3 {
        let missing = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(
            missing.phase,
            if automatic_model {
                AgentPhase::Unknown
            } else {
                AgentPhase::Failed
            }
        );
        if !automatic_model {
            assert_eq!(missing.summary, WORKER_SESSION_LOST);
            assert!(record.agent.as_ref().unwrap().prompt_attempted);
            assert!(record.agent.as_ref().unwrap().session_attempted);
            journal.save(&record).unwrap();
            record = journal.receive(record.command.clone()).unwrap();
            assert_eq!(
                posts.load(Ordering::SeqCst),
                0,
                "Repeated missing-session observations never create or resend a worker"
            );
        }
    }
    mode.store(1, Ordering::SeqCst);
    assert_eq!(
        step(&journal, &mut record, &args, None)
            .await
            .unwrap()
            .phase,
        AgentPhase::Unknown
    );
    mode.store(3, Ordering::SeqCst);
    assert_eq!(
        step(&journal, &mut record, &args, None)
            .await
            .unwrap()
            .phase,
        AgentPhase::Unknown
    );
    mode.store(4, Ordering::SeqCst);
    assert_eq!(
        step(&journal, &mut record, &args, None)
            .await
            .unwrap()
            .phase,
        if automatic_model {
            AgentPhase::Unknown
        } else {
            AgentPhase::Finalizing
        }
    );
    if !automatic_model {
        record.agent.as_mut().unwrap().idle_without_result_since_ms = Some(1);
        let stopped = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(stopped.phase, AgentPhase::Failed);
        assert!(stopped.summary.contains("worktree retained"));
        assert_eq!(posts.load(Ordering::SeqCst), 0);

        mode.store(9, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::WaitingInput
        );
        assert_eq!(record.question_snapshot.as_ref().unwrap().len(), 1);
        journal.save(&record).unwrap();
        let mut restored = journal.receive(record.command.clone()).unwrap();
        mode.store(4, Ordering::SeqCst); // OpenCode restarted; its native form waiter is gone.
        for _ in 0..3 {
            restored
                .agent
                .as_mut()
                .unwrap()
                .idle_without_result_since_ms = Some(1);
            assert_eq!(
                step(&journal, &mut restored, &args, None)
                    .await
                    .unwrap()
                    .phase,
                AgentPhase::WaitingInput,
                "A durable question never expires into a failed/stopped turn"
            );
            assert_eq!(restored.question_snapshot.as_ref().unwrap().len(), 1);
            assert!(restored
                .agent
                .as_ref()
                .unwrap()
                .idle_without_result_since_ms
                .is_none());
        }
        assert_eq!(
            posts.load(Ordering::SeqCst),
            0,
            "Waiting must not invent an answer or repost a prompt"
        );
        mode.store(10, Ordering::SeqCst); // Explicit native answer settles the durable question.
        assert_eq!(
            step(&journal, &mut restored, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Succeeded
        );
        assert!(restored.question_snapshot.as_ref().unwrap().is_empty());
        record = restored;
    }
    mode.store(2, Ordering::SeqCst);
    let result = step(&journal, &mut record, &args, None).await.unwrap();
    if automatic_model {
        assert_eq!(result.phase, AgentPhase::Unknown);
        assert!(result
            .summary
            .contains("Explicit project provider and model required"));
        assert!(record.agent.as_ref().unwrap().model.is_none());
        assert_eq!(posts.load(Ordering::SeqCst), 0);
        return;
    }
    assert_eq!(result.phase, AgentPhase::Succeeded);
    assert_eq!(result.summary, "Finished and tested");
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    capture(&mut record, &args).await.unwrap();
    let excerpt = record.excerpt.clone().unwrap();
    assert_eq!(
        excerpt.session_title.as_deref(),
        Some("OpenCode: Implement archive capture")
    );
    assert_eq!(excerpt.messages[0].text, "durable output\n");
    journal.save(&record).unwrap();
    mode.store(5, Ordering::SeqCst);
    assert!(capture(&mut record, &args).await.is_err());
    assert_eq!(record.excerpt, Some(excerpt.clone()));
    mode.store(2, Ordering::SeqCst);
    assert_eq!(
        pause(&journal, &mut record, &args).await.unwrap().0,
        PauseState::InterruptUnverified
    );
    assert_eq!(
        posts.load(Ordering::SeqCst),
        0,
        "An idle session does not need another interrupt"
    );
    let command = record.command.clone();
    drop(journal);
    let journal = Journal::open(args.journal.as_ref().unwrap(), &args.server, runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    assert_eq!(record.excerpt, Some(excerpt));
    let original = record.command.agent_spec.as_ref().unwrap().role.clone();
    record.command.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
    for (state, expected) in [
        (2, PauseState::SessionInterrupted),
        (7, PauseState::InterruptUnverified),
        (8, PauseState::SessionInterrupted),
    ] {
        mode.store(state, Ordering::SeqCst);
        assert_eq!(
            pause(&journal, &mut record, &args).await.unwrap().0,
            expected
        );
    }
    record.command.agent_spec.as_mut().unwrap().role = original;
    mode.store(2, Ordering::SeqCst);
    assert_eq!(
        pause(&journal, &mut record, &args).await.unwrap().0,
        PauseState::InterruptUnverified
    );
    assert_eq!(
        posts.load(Ordering::SeqCst),
        0,
        "An idle session remains untouched after restart"
    );
    for blocked in [6, 7, 8] {
        mode.store(blocked, Ordering::SeqCst);
        assert_eq!(
            pause(&journal, &mut record, &args).await.unwrap().0,
            PauseState::InterruptUnverified
        );
    }
    mode.store(4, Ordering::SeqCst);
    assert_eq!(
        pause(&journal, &mut record, &args).await.unwrap().0,
        PauseState::SessionInterrupted,
        "inactive interrupted session reconciles the lost response after restart"
    );
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    record.agent.as_mut().unwrap().input_prompt = Some(format!(
        "{}\nFactory handoff instructions",
        record.command.agent_spec.as_ref().unwrap().prompt
    ));
    mode.store(36, Ordering::SeqCst);
    assert_eq!(
        pause(&journal, &mut record, &args).await.unwrap().0,
        PauseState::SessionInterrupted,
        "Pause reconciliation must compare the exact journalled handoff/file-enriched prompt"
    );
    assert_eq!(
        posts.load(Ordering::SeqCst),
        1,
        "Reconciliation never sends another interrupt"
    );
    let mut managed = args.clone();
    managed.managed_opencode = Some(dir.path().join("managed.json"));
    for missing in [46, 47, 48] {
        mode.store(missing, Ordering::SeqCst);
        assert!(pause(&journal,&mut record,&managed).await.is_err(),
            "Missing sessions must not settle a stop while execution/recovery remains active or unreadable");
    }
    mode.store(45, Ordering::SeqCst);
    for _ in 0..2 {
        let stopped = pause(&journal, &mut record, &managed).await.unwrap();
        assert_eq!(stopped.0, PauseState::SessionInterrupted);
        assert!(stopped.1.contains("nicht mehr vorhanden"));
        assert!(
            !stopped.2,
            "Missing sessions must not trigger compaction or transcript reads"
        );
    }
    assert_eq!(
        posts.load(Ordering::SeqCst),
        1,
        "An absent idle session never triggers a write or prompt replay"
    );
    record.agent.as_mut().unwrap().prompt_attempted = false;
    assert_eq!(
        pause(&journal, &mut record, &args).await.unwrap().0,
        PauseState::HeldBeforeExecution
    );
    assert_eq!(posts.load(Ordering::SeqCst), 1);
}
