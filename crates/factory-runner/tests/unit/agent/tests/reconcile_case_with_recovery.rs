async fn reconcile_case_with_recovery(
    automatic_model: bool,
    role: Option<&str>,
    initial_worker: bool,
    recovery_turn: Option<bool>,
) {
    let manual = role.is_some_and(factory_protocol::directs::is_manual_role);
    let reviewer = role.is_some() && !manual && recovery_turn.is_none();
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let stream = StreamId::new();
    let mut command = RunnerCommand {
        intent_key: None,
        id: CommandId::new(),
        stream_id: stream,
        runner_id: runner,
        ownership_epoch: 1,
        kind: CommandKind::RunAgent,
        state: CommandState::Accepted,
        result: None,
        workspace_spec: Some(WorkspaceSpec {
            target_git: None,
            setup: None,
            checkpoint: None,
            project_id: ProjectId::new(),
            branch: format!("factory/{stream}"),
            base_branch: "main".into(),
        }),
        agent_spec: Some(AgentSpec {
            factory_handoff: false,
            user_prompt: None,
            discussion: false,
            defer_publication: false,
            manual_turn: false,
            repo_skills: None,
            factory_skills: Vec::new(),
            local_mcps: Vec::new(),
            remote_mcps: Vec::new(),
            files: vec![],
            role: String::new(),
            images: vec![],
            read_only: false,
            review_of: None,
            review_source: None,
            continuation: None,
            prompt: "Implement it".into(),
            profile: ExecutionProfile {
                provider_id: "openai".into(),
                model_id: "test".into(),
                ..Default::default()
            },
        }),
        agent_progress: None,
        created_unix_ms: 1,
    };
    let mode = Arc::new(AtomicUsize::new(0));
    if let Some(role) = role {
        let spec = command.agent_spec.as_mut().unwrap();
        spec.role = role.into();
        spec.read_only = reviewer;
    }
    if let Some(manual_turn) = recovery_turn {
        let spec = command.agent_spec.as_mut().unwrap();
        spec.manual_turn = manual_turn;
        spec.prompt = INTENT_RECOVERY_PROMPT.into();
        spec.continuation = Some(SessionContinuation {
            root_command_id: CommandId::new(),
            previous_command_id: CommandId::new(),
        });
    }
    let posts = Arc::new(AtomicUsize::new(0));
    let info_reads = Arc::new(AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(api).with_state(Fake {
        command: command.clone(),
        mode: mode.clone(),
        posts: posts.clone(),
        info_reads: info_reads.clone(),
    });
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let registration = dir.path().join("registration.json");
    std::fs::write(
        &registration,
        serde_json::to_vec(&json!({"url":endpoint,"password":"test"})).unwrap(),
    )
    .unwrap();
    let path = dir.path().join("journal.db");
    if automatic_model {
        let profile = &mut command.agent_spec.as_mut().unwrap().profile;
        profile.provider_id.clear();
        profile.model_id.clear();
    }
    let journal = Journal::open(&path, "http://localhost:7432", runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.agent = Some(Execution {
        recovery: None,
        runtime: None,
        model: None,
        previous_assistant: None,
        mcp_retry_after_ms: 0,
        remote_mcp_registration: None,
        idle_without_result_since_ms: None,
        legacy_idle_result_fingerprint: LegacyIdleResultFingerprint::Absent,
        workspace: Workspace {
            path: "/prepared".into(),
            branch: format!("factory/{stream}"),
            base_commit: "a".repeat(40),
        },
        endpoint,
        session_attempted: !manual,
        prompt_attempted: !manual,
        interrupt_attempted: false,
        queued_prompt: None,
        queued_input_prompt: None,
        input_prompt: None,
        input_batches: Default::default(),
        inputs_cleaned: false,
        input_cleanup_after_ms: 0,
    });
    journal.save(&record).unwrap();
    drop(journal);
    let journal = Journal::open(&path, "http://localhost:7432", runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    let args = Args {
        server: "http://localhost:7432".into(),
        opencode_registration: Some(registration),
        journal: Some(path),
        workspace_root: Some(PathBuf::from("/prepared")),
        ..Args::for_test(runner, &[])
    };
    record.command.agent_progress = Some(progress(
        &record.command,
        AgentPhase::Running,
        "Native execution confirmed",
    ));
    journal.save(&record).unwrap();
    if !automatic_model {
        // Same retained command/session for workers, manual chats and
        // read-only controllers. Native claims fence legacy Factory retry
        // even if an old completed assistant is still projected.
        let mut managed = args.clone();
        managed.managed_opencode = Some("unused-settings.json".into());
        let mut recovery_journal = Journal::open(
            &dir.path().join("native-recovery.db"),
            "http://localhost:7432",
            runner,
        )
        .unwrap();
        let mut retained = recovery_journal.receive(record.command.clone()).unwrap();
        retained.agent = record.agent.clone();
        let execution = retained.agent.as_mut().unwrap();
        execution.session_attempted = true;
        execution.prompt_attempted = true;
        execution.idle_without_result_since_ms = Some(1);
        let session = retained.command.session_id();
        let workspace = execution.workspace.clone();
        recovery_journal.save(&retained).unwrap();
        mode.store(49, Ordering::SeqCst);
        for _ in 0..2 {
            let running = step(&recovery_journal, &mut retained, &args, None)
                .await
                .unwrap();
            assert_eq!(running.phase, AgentPhase::Running);
            assert!(retained.agent.as_ref().unwrap().recovery.is_none());
            assert_eq!(retained.command.session_id(), session);
            assert_eq!(retained.agent.as_ref().unwrap().workspace, workspace);
            recovery_journal.save(&retained).unwrap();
            drop(recovery_journal);
            recovery_journal = Journal::open(
                &dir.path().join("native-recovery.db"),
                "http://localhost:7432",
                runner,
            )
            .unwrap();
            retained = recovery_journal.receive(record.command.clone()).unwrap();
        }
        mode.store(53, Ordering::SeqCst);
        capture(&mut retained, &args).await.unwrap();
        assert_eq!(retained.excerpt.as_ref().unwrap().session_id, session);
        let completed = step(&recovery_journal, &mut retained, &args, None)
            .await
            .unwrap();
        assert_eq!(completed.phase, AgentPhase::Succeeded);
        assert_eq!(completed.summary, "Finished and tested");
        assert_eq!(retained.command.session_id(), session);
        assert_eq!(retained.agent.as_ref().unwrap().workspace, workspace);
        assert_eq!(
            retained
                .command
                .agent_spec
                .as_ref()
                .unwrap()
                .profile
                .model_id,
            "test",
            "Completion must not rewrite the original command's model"
        );
        for changed_identity in [50, 51, 52] {
            mode.store(changed_identity, Ordering::SeqCst);
            let rejected = step(&recovery_journal, &mut retained, &args, None)
                .await
                .unwrap();
            assert_eq!(rejected.phase, AgentPhase::Unknown);
        }
        assert_eq!(
            posts.load(Ordering::SeqCst),
            0,
            "A live model switch must neither interrupt tools nor replay prompts"
        );
        mode.store(38, Ordering::SeqCst);
        for _ in 0..2 {
            let recovering = step(&recovery_journal, &mut retained, &managed, None)
                .await
                .unwrap();
            assert_eq!(
                recovering.phase,
                AgentPhase::Finalizing,
                "{role:?}: {}",
                recovering.summary
            );
            assert!(recovering.summary.contains("nativ wieder an"));
            assert!(retained.result.is_none());
            assert!(retained
                .agent
                .as_ref()
                .unwrap()
                .idle_without_result_since_ms
                .is_none());
            retained = serde_json::from_slice(&serde_json::to_vec(&retained).unwrap()).unwrap();
        }
        mode.store(39, Ordering::SeqCst);
        assert_eq!(
            step(&recovery_journal, &mut retained, &managed, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Running
        );
        mode.store(40, Ordering::SeqCst);
        assert_eq!(
            step(&recovery_journal, &mut retained, &managed, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::WaitingInput
        );
        assert_eq!(retained.question_snapshot.as_ref().unwrap().len(), 1);
        mode.store(41, Ordering::SeqCst);
        assert!(step(&recovery_journal, &mut retained, &managed, None)
            .await
            .is_err());
        assert_eq!(retained.command.session_id(), session);
        assert_eq!(retained.agent.as_ref().unwrap().workspace, workspace);
        assert_eq!(
            posts.load(Ordering::SeqCst),
            0,
            "Recovery never submits replacement prompts"
        );
        mode.store(42, Ordering::SeqCst);
        assert!(
            pause(&recovery_journal, &mut retained, &managed)
                .await
                .is_err(),
            "A failed pause dispatch must remain visible and retryable"
        );
        assert!(retained.agent.as_ref().unwrap().interrupt_attempted);
        retained = serde_json::from_slice(&serde_json::to_vec(&retained).unwrap()).unwrap();
        // The held native turn is running again after reconnection/restart.
        mode.store(44, Ordering::SeqCst);
        assert_eq!(
            pause(&recovery_journal, &mut retained, &managed)
                .await
                .unwrap()
                .0,
            PauseState::SessionInterrupted
        );
        assert_eq!(
            pause(&recovery_journal, &mut retained, &managed)
                .await
                .unwrap()
                .0,
            PauseState::SessionInterrupted
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            2,
            "Never interrupt an already settled pause again"
        );
        posts.store(0, Ordering::SeqCst);
        mode.store(0, Ordering::SeqCst);
        info_reads.store(0, Ordering::SeqCst);
    }
    if recovery_turn.is_some() {
        let mut journal = journal;
        assert!(reconciles_prompt_admission(&record.command));
        let session = record.command.session_id();
        let message = agent_message_id(record.command.id);
        let workspace = record.agent.as_ref().unwrap().workspace.clone();
        assert_ne!(
            session,
            agent_session_id(record.command.id),
            "Reuse the original session"
        );
        // A persisted send attempt plus older history is not acceptance of
        // this new input. A failed read and an active turn never authorize a send.
        mode.store(14, Ordering::SeqCst);
        assert!(step(&journal, &mut record, &args, None).await.is_err());
        assert_eq!(posts.load(Ordering::SeqCst), 0);
        mode.store(17, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Starting
        );
        assert_eq!(posts.load(Ordering::SeqCst), 0);
        for (index, native_mode) in [22, 37].into_iter().enumerate() {
            mode.store(native_mode, Ordering::SeqCst);
            let restored = step(&journal, &mut record, &args, None).await.unwrap();
            assert_eq!(restored.phase, AgentPhase::Starting);
            assert_eq!(posts.load(Ordering::SeqCst), index + 1);
            assert!(record.agent.as_ref().unwrap().prompt_attempted);
            assert_eq!(record.command.session_id(), session);
            assert_eq!(agent_message_id(record.command.id), message);
            journal.save(&record).unwrap();
            // Reopen the durable journal after a successful or lost POST
            // receipt. The native message exists; no second POST is allowed.
            drop(journal);
            journal = Journal::open(
                args.journal.as_ref().unwrap(),
                "http://localhost:7432",
                runner,
            )
            .unwrap();
            record = journal.receive(record.command.clone()).unwrap();
            mode.store(15, Ordering::SeqCst);
            assert_eq!(
                step(&journal, &mut record, &args, None)
                    .await
                    .unwrap()
                    .phase,
                AgentPhase::Running
            );
            assert_eq!(posts.load(Ordering::SeqCst), index + 1);
            assert_eq!(record.agent.as_ref().unwrap().workspace, workspace);
            assert!(record.agent.as_ref().unwrap().recovery.is_none());
        }
        assert_recovered_prompt_completes(&journal, &mut record, &args, &mode, &posts).await;
        server.abort();
        return;
    }
    if manual {
        let mut checked = None;
        let startup = crate::startup::Updates::default();
        mode.store(27, Ordering::SeqCst);
        let created = Box::pin(step_with_startup(
            &journal,
            &mut record,
            &args,
            None,
            &startup,
            &mut checked,
        ))
        .await
        .unwrap();
        assert_eq!(created.summary, SESSION_CREATED_WITHOUT_PROMPT);
        let mismatched = Box::pin(step_with_startup(
            &journal,
            &mut record,
            &args,
            None,
            &startup,
            &mut checked,
        ))
        .await
        .unwrap();
        assert!(mismatched.summary.contains("Session identity changed"));
        assert_eq!(
            info_reads.load(Ordering::SeqCst),
            1,
            "session creation and re-validation share one reachability probe"
        );
        assert_eq!(
            posts.swap(0, Ordering::SeqCst),
            1,
            "only session creation was sent"
        );
        assert!(!record.agent.as_ref().unwrap().prompt_attempted);
        assert!(
            checked.is_none(),
            "a failed native pass invalidates readiness"
        );
        record.agent.as_mut().unwrap().prompt_attempted = true;
        for (native_mode, phase) in [
            (24, AgentPhase::Starting),
            (17, AgentPhase::Starting),
            (15, AgentPhase::Running),
        ] {
            mode.store(native_mode, Ordering::SeqCst);
            assert_eq!(
                step(&journal, &mut record, &args, None)
                    .await
                    .unwrap()
                    .phase,
                phase
            );
        }
        assert_eq!(
            info_reads.load(Ordering::SeqCst),
            4,
            "after a failed pass the next attempt checks OpenCode again"
        );
        assert_eq!(posts.load(Ordering::SeqCst), 0);
        let native_chat = role == Some(factory_protocol::directs::ROLE);
        let signal_repairs = if native_chat { 0 } else { 3 };
        for repair_mode in [29, 32, 33] {
            mode.store(repair_mode, Ordering::SeqCst);
            let repaired = step(&journal, &mut record, &args, None).await.unwrap();
            assert_eq!(repaired.phase, if native_chat { AgentPhase::Succeeded } else { AgentPhase::Running },
                "A Chat ends with its native answer; Factory metadata applies only to Factory roles");
            if !native_chat {
                assert!(repaired.summary.contains("automatisch"));
            }
            let completed = step(&journal, &mut record, &args, None).await.unwrap();
            assert_eq!(completed.phase, AgentPhase::Succeeded,
                "A completed response asking for input must release the command, not block archiving");
            assert_eq!(
                completed.summary, "Finished and tested",
                "Attention metadata must not replace the completed answer"
            );
        }
        assert_eq!(posts.load(Ordering::SeqCst), signal_repairs);
        // A legacy/deferred send waits for the current command's final
        // archive. Its completed needs_input turn must not wait for that
        // same send forever. No new OpenCode prompt is posted here.
        let deferred = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let pending = deferred.clone();
        let app = Router::new()
            .route(
                "/v1/runners/{runner}/commands/{command}/interrupt",
                axum::routing::post(|| async { Json(None::<RequestId>) }),
            )
            .route(
                "/v1/runners/{runner}/commands/{command}/prompt-steering",
                axum::routing::post(|| async { Json(None::<RequestId>) }),
            )
            .route(
                "/v1/runners/{runner}/commands/{command}/prompt-delivery",
                axum::routing::post(|| async { Json(Vec::<PromptDeliveryState>::new()) }),
            )
            .route(
                "/v1/runners/{runner}/commands/{command}/prompt-queue",
                axum::routing::post(|| async { Json(None::<QueuedSessionPrompt>) }),
            )
            .route(
                "/v1/runners/{runner}/commands/{command}/waiting-turn",
                axum::routing::post(move |Json(poll): Json<SessionPromptQueuePoll>| {
                    assert!(poll.seal);
                    assert_eq!(poll.ownership_epoch, 1);
                    let settle = pending.load(Ordering::SeqCst);
                    async move { Json(settle) }
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let factory = FactoryClient::new(
            &format!("http://{}", listener.local_addr().unwrap()),
            &"t".repeat(32),
        )
        .unwrap();
        let factory_server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let registration = RegistrationId::new();
        mode.store(30, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut record, &args, Some((&factory, registration)))
                .await
                .unwrap()
                .phase,
            AgentPhase::Succeeded,
            "No user message: archive the completed turn while retaining attention metadata"
        );
        deferred.store(true, Ordering::SeqCst);
        journal.save(&record).unwrap();
        record = journal.receive(record.command.clone()).unwrap();
        let settled = step(&journal, &mut record, &args, Some((&factory, registration)))
            .await
            .unwrap();
        assert_eq!(
            settled.phase,
            AgentPhase::Succeeded,
            "Finalize the old turn to unblock the accepted message"
        );
        assert_eq!(settled.summary, "Finished and tested");
        assert_eq!(
            posts.load(Ordering::SeqCst),
            signal_repairs,
            "Do not replay or invent an OpenCode prompt"
        );
        factory_server.abort();
        mode.store(31, Ordering::SeqCst);
        let idle = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(idle.phase, AgentPhase::Succeeded);
        assert_eq!(
            idle.summary, "Finished and tested",
            "The signal must not alter the original answer"
        );
        assert_eq!(posts.load(Ordering::SeqCst), signal_repairs);
        // Existing runners may have persisted the old, nonterminal
        // WaitingInput projection for this already completed response.
        record.command.agent_progress = Some(progress(
            &record.command,
            AgentPhase::WaitingInput,
            "Offered Intent creation needs approval",
        ));
        journal.save(&record).unwrap();
        let mut restored = journal.receive(record.command.clone()).unwrap();
        mode.store(30, Ordering::SeqCst);
        let completed = step(&journal, &mut restored, &args, None).await.unwrap();
        assert_eq!(
            completed.phase,
            AgentPhase::Succeeded,
            "A previously stuck turn must settle after restart without another prompt"
        );
        assert_eq!(completed.summary, "Finished and tested");
        mode.store(34, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut restored, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Running,
            "Attention metadata must never finish active execution"
        );
        mode.store(35, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut restored, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::WaitingInput,
            "A native form still owns an unfinished turn"
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            signal_repairs,
            "Recovery must not replay prompts, repair valid metadata or invent form answers"
        );
        server.abort();
        return;
    }
    if initial_worker {
        use crate::dispatch::PassState;
        mode.store(18, Ordering::SeqCst);
        let waiting = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(waiting.phase, AgentPhase::Starting);
        assert!(
            matches!(
                PassState::after_observation(waiting.phase, record.agent.as_ref()),
                PassState::RecheckAt(_)
            ),
            "An empty session emits no event when the grace period expires"
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            0,
            "Wait for native projection before retrying"
        );
        record.agent.as_mut().unwrap().idle_without_result_since_ms = Some(1);
        let failed = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(failed.phase, AgentPhase::Unknown);
        assert!(
            matches!(
                PassState::after_observation(failed.phase, record.agent.as_ref()),
                PassState::RecheckAt(_)
            ),
            "A lost POST response requires another observation"
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            1,
            "Fake rejects the same-ID redelivery"
        );
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Starting
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            1,
            "Lost replies must be reconciled before another retry"
        );
        for mode_value in [19, 20, 21, 1, 16, 17] {
            mode.store(mode_value, Ordering::SeqCst);
            record.agent.as_mut().unwrap().idle_without_result_since_ms = Some(1);
            let result = step(&journal, &mut record, &args, None).await;
            if matches!(mode_value, 20 | 21) {
                assert!(result.is_err());
            } else {
                result.unwrap();
            }
            assert_eq!(posts.load(Ordering::SeqCst), 1,
                "Never retry a nonempty log/history, failed read, queued prompt or active session: {mode_value}");
        }
        mode.store(18, Ordering::SeqCst);
        for forbidden in [
            "discussion",
            "manual",
            "continuation",
            "previous",
            "queued",
            "interrupted",
            "used",
            "cleaned",
            "fingerprint",
        ] {
            let mut spec = record.command.agent_spec.clone().unwrap();
            let mut execution = record.agent.clone().unwrap();
            let mut session = json!({"cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}});
            match forbidden {
                "discussion" => spec.discussion = true,
                "manual" => spec.manual_turn = true,
                "continuation" => {
                    spec.continuation = Some(SessionContinuation {
                        root_command_id: CommandId::new(),
                        previous_command_id: CommandId::new(),
                    })
                }
                "previous" => execution.previous_assistant = Some("msg_previous".into()),
                "queued" => {
                    execution.queued_input_prompt = Some((RequestId::new(), "followup".into()))
                }
                "interrupted" => execution.interrupt_attempted = true,
                "used" => session["tokens"]["input"] = json!(1),
                "cleaned" => execution.inputs_cleaned = true,
                "fingerprint" => {
                    execution.legacy_idle_result_fingerprint =
                        LegacyIdleResultFingerprint::Digest("a".repeat(64))
                }
                _ => unreachable!(),
            }
            assert!(!pristine_worker(&spec, &execution, &session), "{forbidden}");
        }
        mode.store(22, Ordering::SeqCst);
        record.agent.as_mut().unwrap().idle_without_result_since_ms = Some(1);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Starting
        );
        assert_eq!(posts.load(Ordering::SeqCst), 2);
        assert!(record.agent.as_ref().unwrap().recovery.is_none());
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(
            posts.load(Ordering::SeqCst),
            2,
            "Confirmed prompt must not be sent again"
        );
        server.abort();
        return;
    }
    if reviewer {
        // A failed observation is never permission to recreate a session.
        mode.store(14, Ordering::SeqCst);
        assert!(step(&journal, &mut record, &args, None).await.is_err());
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        assert_eq!(posts.load(Ordering::SeqCst), 0);
        mode.store(0, Ordering::SeqCst);
        // Fake rejects POST. Attempt boundaries must remain immutable.
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Unknown
        );
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        assert_eq!(posts.load(Ordering::SeqCst), 1);
        assert!(
            journal
                .receive(record.command.clone())
                .unwrap()
                .agent
                .unwrap()
                .prompt_attempted
        );
        // Existing idle session with neither message nor inbox admission.
        record.agent.as_mut().unwrap().prompt_attempted = true;
        record.agent.as_mut().unwrap().idle_without_result_since_ms = None;
        mode.store(1, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Unknown
        );
        assert!(
            record.agent.as_ref().unwrap().prompt_attempted,
            "Grace period avoids racing projection"
        );
        record.agent.as_mut().unwrap().idle_without_result_since_ms = Some(1);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Unknown
        );
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        assert_eq!(posts.load(Ordering::SeqCst), 2);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Unknown
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            2,
            "Observe a lost reply before another retry"
        );
        record.agent.as_mut().unwrap().idle_without_result_since_ms = Some(1);
        mode.store(16, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Starting
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            2,
            "A queued review must never be resubmitted"
        );
        mode.store(17, Ordering::SeqCst);
        assert_eq!(
            step(&journal, &mut record, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Running
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            2,
            "An active review must never be resubmitted"
        );
        let mut spec = record.command.agent_spec.clone().unwrap();
        assert!(restartable_controller(&spec));
        spec.read_only = false;
        assert!(!restartable_controller(&spec));
        spec.read_only = true;
        spec.discussion = true;
        assert!(!restartable_controller(&spec));
        spec.discussion = false;
        spec.continuation = Some(SessionContinuation {
            root_command_id: CommandId::new(),
            previous_command_id: CommandId::new(),
        });
        assert!(!restartable_controller(&spec));
        let unsent_journal = Journal::open(
            &dir.path().join("unsent.db"),
            "http://localhost:7432",
            runner,
        )
        .unwrap();
        let mut unsent_command = record.command.clone();
        unsent_command.agent_spec.as_mut().unwrap().role.clear();
        unsent_command.agent_spec.as_mut().unwrap().read_only = false;
        let mut unsent = unsent_journal.receive(unsent_command).unwrap();
        unsent.agent = record.agent.clone();
        unsent.agent.as_mut().unwrap().prompt_attempted = false;
        unsent_journal.save(&unsent).unwrap();
        mode.store(0, Ordering::SeqCst);
        assert_eq!(
            step(&unsent_journal, &mut unsent, &args, None)
                .await
                .unwrap()
                .phase,
            AgentPhase::Unknown
        );
        assert_eq!(
            posts.load(Ordering::SeqCst),
            3,
            "An empty worker session can be recreated before any prompt was attempted"
        );
        assert!(
            !unsent.agent.as_ref().unwrap().prompt_attempted,
            "Session recovery must not submit the worker prompt"
        );
        assert_eq!(
            unsent.agent.as_ref().unwrap().recovery,
            Some(factory_protocol::AgentRecoveryAction::RestoreSession)
        );
        server.abort();
        return;
    }
    check_observation_recovery(automatic_model, &dir, args, journal, record, mode, posts).await;
    server.abort();
}

include!("observation_recovery.rs");
