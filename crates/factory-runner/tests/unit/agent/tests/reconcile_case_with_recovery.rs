async fn reconcile_case_with_recovery(
    automatic_model: bool, role: Option<&str>, initial_worker: bool, recovery_turn: Option<bool>,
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
        let spec=command.agent_spec.as_mut().unwrap();
        spec.role=role.into();
        spec.read_only=reviewer;
    }
    if let Some(manual_turn)=recovery_turn {
        let spec=command.agent_spec.as_mut().unwrap();
        spec.manual_turn=manual_turn;
        spec.prompt=INTENT_RECOVERY_PROMPT.into();
        spec.continuation=Some(SessionContinuation {
            root_command_id:CommandId::new(),previous_command_id:CommandId::new(),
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
        recovery:None,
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
        no_intents: false,
        instance_id: None,
        control_file: None,
        open_session: None,
        fetch_repository: None,
        session_readiness: false,
        inspect_model: None,
        publish_review: None,
        hosting_config: None,
        archive_source_root: Vec::new(),
        rescan_archive_files: None,
        watch_publications: None,
        publish_result: None,
        record_integrated_snapshot: None,
        review_image: None,
        review_docker_socket: "/var/run/docker.sock".into(),
        containment: None,
        server: "http://localhost:7432".into(),
        id: runner,
        name: "test".into(),
        location: crate::Location::Local,
        opencode_registration: Some(registration),
        managed_opencode: None,
        replace_managed_opencode: false,
        journal: Some(path),
        repositories: None,
        workspace_root: Some(PathBuf::from("/prepared")),
    };
    record.command.agent_progress=Some(progress(&record.command,AgentPhase::Running,"Native execution confirmed"));
    journal.save(&record).unwrap();
    if !automatic_model {
        // Same retained command/session for workers, manual chats and
        // read-only controllers. Native claims fence legacy Factory retry
        // even if an old completed assistant is still projected.
        let mut managed = args.clone();
        managed.managed_opencode = Some("unused-settings.json".into());
        let recovery_journal = Journal::open(&dir.path().join("native-recovery.db"),
            "http://localhost:7432",runner).unwrap();
        let mut retained = recovery_journal.receive(record.command.clone()).unwrap();
        retained.agent = record.agent.clone();
        let execution = retained.agent.as_mut().unwrap();
        execution.session_attempted = true;
        execution.prompt_attempted = true;
        execution.idle_without_result_since_ms = Some(1);
        let session = retained.command.session_id();
        let workspace = execution.workspace.clone();
        recovery_journal.save(&retained).unwrap();
        mode.store(38,Ordering::SeqCst);
        for _ in 0..2 {
            let recovering = step(&recovery_journal,&mut retained,&managed,None).await.unwrap();
            assert_eq!(recovering.phase,AgentPhase::Finalizing,"{role:?}: {}",recovering.summary);
            assert!(recovering.summary.contains("nativ wieder an"));
            assert!(retained.result.is_none());
            assert!(retained.agent.as_ref().unwrap().idle_without_result_since_ms.is_none());
            retained = serde_json::from_slice(&serde_json::to_vec(&retained).unwrap()).unwrap();
        }
        mode.store(39,Ordering::SeqCst);
        assert_eq!(step(&recovery_journal,&mut retained,&managed,None).await.unwrap().phase,AgentPhase::Running);
        mode.store(40,Ordering::SeqCst);
        assert_eq!(step(&recovery_journal,&mut retained,&managed,None).await.unwrap().phase,AgentPhase::WaitingInput);
        assert_eq!(retained.question_snapshot.as_ref().unwrap().len(),1);
        mode.store(41,Ordering::SeqCst);
        assert!(step(&recovery_journal,&mut retained,&managed,None).await.is_err());
        assert_eq!(retained.command.session_id(),session);
        assert_eq!(retained.agent.as_ref().unwrap().workspace,workspace);
        assert_eq!(posts.load(Ordering::SeqCst),0,"Recovery never submits replacement prompts");
        mode.store(42,Ordering::SeqCst);
        assert!(pause(&recovery_journal,&mut retained,&managed).await.is_err(),
            "A failed pause dispatch must remain visible and retryable");
        assert!(retained.agent.as_ref().unwrap().interrupt_attempted);
        retained = serde_json::from_slice(&serde_json::to_vec(&retained).unwrap()).unwrap();
        // The held native turn is running again after reconnection/restart.
        mode.store(44,Ordering::SeqCst);
        assert_eq!(pause(&recovery_journal,&mut retained,&managed).await.unwrap().0,PauseState::SessionInterrupted);
        assert_eq!(pause(&recovery_journal,&mut retained,&managed).await.unwrap().0,PauseState::SessionInterrupted);
        assert_eq!(posts.load(Ordering::SeqCst),2,"Never interrupt an already settled pause again");
        posts.store(0,Ordering::SeqCst);
        mode.store(0,Ordering::SeqCst);
        info_reads.store(0,Ordering::SeqCst);
    }
    if recovery_turn.is_some() {
        let mut journal=journal;
        assert!(reconciles_prompt_admission(&record.command));
        let session=record.command.session_id();
        let message=agent_message_id(record.command.id);
        let workspace=record.agent.as_ref().unwrap().workspace.clone();
        assert_ne!(session,agent_session_id(record.command.id),"Reuse the original session");
        // A persisted send attempt plus older history is not acceptance of
        // this new input. A failed read and an active turn never authorize a send.
        mode.store(14,Ordering::SeqCst);
        assert!(step(&journal,&mut record,&args,None).await.is_err());
        assert_eq!(posts.load(Ordering::SeqCst),0);
        mode.store(17,Ordering::SeqCst);
        assert_eq!(step(&journal,&mut record,&args,None).await.unwrap().phase,AgentPhase::Starting);
        assert_eq!(posts.load(Ordering::SeqCst),0);
        for (index,native_mode) in [22,37].into_iter().enumerate() {
            mode.store(native_mode,Ordering::SeqCst);
            let restored=step(&journal,&mut record,&args,None).await.unwrap();
            assert_eq!(restored.phase,AgentPhase::Starting);
            assert_eq!(posts.load(Ordering::SeqCst),index+1);
            assert!(record.agent.as_ref().unwrap().prompt_attempted);
            assert_eq!(record.command.session_id(),session);
            assert_eq!(agent_message_id(record.command.id),message);
            journal.save(&record).unwrap();
            // Reopen the durable journal after a successful or lost POST
            // receipt. The native message exists; no second POST is allowed.
            drop(journal);
            journal=Journal::open(args.journal.as_ref().unwrap(),"http://localhost:7432",runner).unwrap();
            record=journal.receive(record.command.clone()).unwrap();
            mode.store(15,Ordering::SeqCst);
            assert_eq!(step(&journal,&mut record,&args,None).await.unwrap().phase,AgentPhase::Running);
            assert_eq!(posts.load(Ordering::SeqCst),index+1);
            assert_eq!(record.agent.as_ref().unwrap().workspace,workspace);
            assert!(record.agent.as_ref().unwrap().recovery.is_none());
        }
        server.abort();
        return;
    }
    if manual {
        let mut checked = None;
        let startup = crate::startup::Updates::default();
        mode.store(27, Ordering::SeqCst);
        let created = Box::pin(step_with_startup(&journal, &mut record, &args, None, &startup, &mut checked)).await.unwrap();
        assert_eq!(created.summary, SESSION_CREATED_WITHOUT_PROMPT);
        let mismatched = Box::pin(step_with_startup(&journal, &mut record, &args, None, &startup, &mut checked)).await.unwrap();
        assert!(mismatched.summary.contains("Session identity changed"));
        assert_eq!(info_reads.load(Ordering::SeqCst), 1, "session creation and re-validation share one reachability probe");
        assert_eq!(posts.swap(0, Ordering::SeqCst), 1, "only session creation was sent");
        assert!(!record.agent.as_ref().unwrap().prompt_attempted);
        assert!(checked.is_none(), "a failed native pass invalidates readiness");
        record.agent.as_mut().unwrap().prompt_attempted = true;
        for (native_mode, phase) in [(24, AgentPhase::Starting), (17, AgentPhase::Starting), (15, AgentPhase::Running)] {
            mode.store(native_mode, Ordering::SeqCst);
            assert_eq!(step(&journal, &mut record, &args, None).await.unwrap().phase, phase);
        }
        assert_eq!(info_reads.load(Ordering::SeqCst), 4, "after a failed pass the next attempt checks OpenCode again");
        assert_eq!(posts.load(Ordering::SeqCst), 0);
        let native_chat = role == Some(factory_protocol::directs::ROLE);
        let signal_repairs = if native_chat { 0 } else { 3 };
        for repair_mode in [29, 32, 33] {
            mode.store(repair_mode, Ordering::SeqCst);
            let repaired = step(&journal, &mut record, &args, None).await.unwrap();
            assert_eq!(repaired.phase, if native_chat { AgentPhase::Succeeded } else { AgentPhase::Running },
                "A Chat ends with its native answer; Factory metadata applies only to Factory roles");
            if !native_chat { assert!(repaired.summary.contains("automatisch")); }
            let completed = step(&journal, &mut record, &args, None).await.unwrap();
            assert_eq!(completed.phase, AgentPhase::Succeeded,
                "A completed response asking for input must release the command, not block archiving");
            assert_eq!(completed.summary, "Finished and tested",
                "Attention metadata must not replace the completed answer");
        }
        assert_eq!(posts.load(Ordering::SeqCst), signal_repairs);
        // A legacy/deferred send waits for the current command's final
        // archive. Its completed needs_input turn must not wait for that
        // same send forever. No new OpenCode prompt is posted here.
        let deferred = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let pending = deferred.clone();
        let app = Router::new()
            .route("/v1/runners/{runner}/commands/{command}/interrupt",
                axum::routing::post(|| async { Json(None::<RequestId>) }))
            .route("/v1/runners/{runner}/commands/{command}/prompt-steering",
                axum::routing::post(|| async { Json(None::<RequestId>) }))
            .route("/v1/runners/{runner}/commands/{command}/prompt-delivery",
                axum::routing::post(|| async { Json(Vec::<PromptDeliveryState>::new()) }))
            .route("/v1/runners/{runner}/commands/{command}/prompt-queue",
                axum::routing::post(|| async { Json(None::<QueuedSessionPrompt>) }))
            .route("/v1/runners/{runner}/commands/{command}/waiting-turn",
                axum::routing::post(move |Json(poll): Json<SessionPromptQueuePoll>| {
                    assert!(poll.seal);
                    assert_eq!(poll.ownership_epoch, 1);
                    let settle = pending.load(Ordering::SeqCst);
                    async move { Json(settle) }
                }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let factory = FactoryClient::new(&format!("http://{}", listener.local_addr().unwrap()), &"t".repeat(32)).unwrap();
        let factory_server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let registration = RegistrationId::new();
        mode.store(30, Ordering::SeqCst);
        assert_eq!(step(&journal, &mut record, &args, Some((&factory, registration))).await.unwrap().phase,
            AgentPhase::Succeeded, "No user message: archive the completed turn while retaining attention metadata");
        deferred.store(true, Ordering::SeqCst);
        journal.save(&record).unwrap();
        record = journal.receive(record.command.clone()).unwrap();
        let settled = step(&journal, &mut record, &args, Some((&factory, registration))).await.unwrap();
        assert_eq!(settled.phase, AgentPhase::Succeeded, "Finalize the old turn to unblock the accepted message");
        assert_eq!(settled.summary, "Finished and tested");
        assert_eq!(posts.load(Ordering::SeqCst), signal_repairs, "Do not replay or invent an OpenCode prompt");
        factory_server.abort();
        mode.store(31, Ordering::SeqCst);
        let idle = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(idle.phase, AgentPhase::Succeeded);
        assert_eq!(idle.summary, "Finished and tested", "The signal must not alter the original answer");
        assert_eq!(posts.load(Ordering::SeqCst), signal_repairs);
        // Existing runners may have persisted the old, nonterminal
        // WaitingInput projection for this already completed response.
        record.command.agent_progress = Some(progress(&record.command,
            AgentPhase::WaitingInput, "Offered Intent creation needs approval"));
        journal.save(&record).unwrap();
        let mut restored = journal.receive(record.command.clone()).unwrap();
        mode.store(30, Ordering::SeqCst);
        let completed = step(&journal, &mut restored, &args, None).await.unwrap();
        assert_eq!(completed.phase, AgentPhase::Succeeded,
            "A previously stuck turn must settle after restart without another prompt");
        assert_eq!(completed.summary, "Finished and tested");
        mode.store(34, Ordering::SeqCst);
        assert_eq!(step(&journal, &mut restored, &args, None).await.unwrap().phase,
            AgentPhase::Running, "Attention metadata must never finish active execution");
        mode.store(35, Ordering::SeqCst);
        assert_eq!(step(&journal, &mut restored, &args, None).await.unwrap().phase,
            AgentPhase::WaitingInput, "A native form still owns an unfinished turn");
        assert_eq!(posts.load(Ordering::SeqCst), signal_repairs,
            "Recovery must not replay prompts, repair valid metadata or invent form answers");
        server.abort();
        return;
    }
    if initial_worker {
        use crate::dispatch::PassState;
        mode.store(18, Ordering::SeqCst);
        let waiting = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(waiting.phase, AgentPhase::Starting);
        assert!(matches!(PassState::after_observation(waiting.phase, record.agent.as_ref()),
            PassState::RecheckAt(_)), "An empty session emits no event when the grace period expires");
        assert_eq!(posts.load(Ordering::SeqCst), 0, "Wait for native projection before retrying");
        record.agent.as_mut().unwrap().idle_without_result_since_ms=Some(1);
        let failed = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(failed.phase, AgentPhase::Unknown);
        assert!(matches!(PassState::after_observation(failed.phase, record.agent.as_ref()),
            PassState::RecheckAt(_)), "A lost POST response requires another observation");
        assert_eq!(posts.load(Ordering::SeqCst), 1, "Fake rejects the same-ID redelivery");
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        assert_eq!(step(&journal, &mut record, &args, None).await.unwrap().phase, AgentPhase::Starting);
        assert_eq!(posts.load(Ordering::SeqCst), 1, "Lost replies must be reconciled before another retry");
        for mode_value in [19, 20, 21, 1, 16, 17] {
            mode.store(mode_value, Ordering::SeqCst);
            record.agent.as_mut().unwrap().idle_without_result_since_ms=Some(1);
            let result = step(&journal, &mut record, &args, None).await;
            if matches!(mode_value, 20 | 21) { assert!(result.is_err()); }
            else { result.unwrap(); }
            assert_eq!(posts.load(Ordering::SeqCst), 1,
                "Never retry a nonempty log/history, failed read, queued prompt or active session: {mode_value}");
        }
        mode.store(18, Ordering::SeqCst);
        for forbidden in ["discussion", "manual", "continuation", "previous", "queued", "interrupted", "used", "cleaned", "fingerprint"] {
            let mut spec=record.command.agent_spec.clone().unwrap();
            let mut execution=record.agent.clone().unwrap();
            let mut session=json!({"cost":0,"tokens":{"input":0,"output":0,"reasoning":0,"cache":{"read":0,"write":0}}});
            match forbidden {
                "discussion" => spec.discussion=true,
                "manual" => spec.manual_turn=true,
                "continuation" => spec.continuation=Some(SessionContinuation {root_command_id:CommandId::new(),previous_command_id:CommandId::new()}),
                "previous" => execution.previous_assistant=Some("msg_previous".into()),
                "queued" => execution.queued_input_prompt=Some((RequestId::new(),"followup".into())),
                "interrupted" => execution.interrupt_attempted=true,
                "used" => session["tokens"]["input"]=json!(1),
                "cleaned" => execution.inputs_cleaned=true,
                "fingerprint" => execution.legacy_idle_result_fingerprint=LegacyIdleResultFingerprint::Digest("a".repeat(64)),
                _ => unreachable!(),
            }
            assert!(!pristine_worker(&spec, &execution, &session), "{forbidden}");
        }
        mode.store(22, Ordering::SeqCst);
        record.agent.as_mut().unwrap().idle_without_result_since_ms=Some(1);
        assert_eq!(step(&journal, &mut record, &args, None).await.unwrap().phase, AgentPhase::Starting);
        assert_eq!(posts.load(Ordering::SeqCst), 2);
        assert!(record.agent.as_ref().unwrap().recovery.is_none());
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(posts.load(Ordering::SeqCst), 2, "Confirmed prompt must not be sent again");
        server.abort();
        return;
    }
    if reviewer {
        // A failed observation is never permission to recreate a session.
        mode.store(14,Ordering::SeqCst);
        assert!(step(&journal,&mut record,&args,None).await.is_err());
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        assert_eq!(posts.load(Ordering::SeqCst),0);
        mode.store(0,Ordering::SeqCst);
        // Fake rejects POST. Attempt boundaries must remain immutable.
        assert_eq!(step(&journal,&mut record,&args,None).await.unwrap().phase,AgentPhase::Unknown);
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        assert_eq!(posts.load(Ordering::SeqCst),1);
        assert!(journal.receive(record.command.clone()).unwrap().agent.unwrap().prompt_attempted);
        // Existing idle session with neither message nor inbox admission.
        record.agent.as_mut().unwrap().prompt_attempted=true;
        record.agent.as_mut().unwrap().idle_without_result_since_ms=None;
        mode.store(1,Ordering::SeqCst);
        assert_eq!(step(&journal,&mut record,&args,None).await.unwrap().phase,AgentPhase::Unknown);
        assert!(record.agent.as_ref().unwrap().prompt_attempted,"Grace period avoids racing projection");
        record.agent.as_mut().unwrap().idle_without_result_since_ms=Some(1);
        assert_eq!(step(&journal,&mut record,&args,None).await.unwrap().phase,AgentPhase::Unknown);
        assert!(record.agent.as_ref().unwrap().prompt_attempted);
        assert_eq!(posts.load(Ordering::SeqCst),2);
        assert_eq!(step(&journal,&mut record,&args,None).await.unwrap().phase,AgentPhase::Unknown);
        assert_eq!(posts.load(Ordering::SeqCst),2,"Observe a lost reply before another retry");
        record.agent.as_mut().unwrap().idle_without_result_since_ms=Some(1);
        mode.store(16,Ordering::SeqCst);
        assert_eq!(step(&journal,&mut record,&args,None).await.unwrap().phase,AgentPhase::Starting);
        assert_eq!(posts.load(Ordering::SeqCst),2,"A queued review must never be resubmitted");
        mode.store(17,Ordering::SeqCst);
        assert_eq!(step(&journal,&mut record,&args,None).await.unwrap().phase,AgentPhase::Running);
        assert_eq!(posts.load(Ordering::SeqCst),2,"An active review must never be resubmitted");
        let mut spec=record.command.agent_spec.clone().unwrap();
        assert!(restartable_controller(&spec));
        spec.read_only=false;
        assert!(!restartable_controller(&spec));
        spec.read_only=true;
        spec.discussion=true;
        assert!(!restartable_controller(&spec));
        spec.discussion=false;
        spec.continuation=Some(SessionContinuation {root_command_id:CommandId::new(),previous_command_id:CommandId::new()});
        assert!(!restartable_controller(&spec));
        let unsent_journal=Journal::open(&dir.path().join("unsent.db"),"http://localhost:7432",runner).unwrap();
        let mut unsent_command=record.command.clone();
        unsent_command.agent_spec.as_mut().unwrap().role.clear();
        unsent_command.agent_spec.as_mut().unwrap().read_only=false;
        let mut unsent=unsent_journal.receive(unsent_command).unwrap();
        unsent.agent=record.agent.clone();
        unsent.agent.as_mut().unwrap().prompt_attempted=false;
        unsent_journal.save(&unsent).unwrap();
        mode.store(0,Ordering::SeqCst);
        assert_eq!(step(&unsent_journal,&mut unsent,&args,None).await.unwrap().phase,AgentPhase::Unknown);
        assert_eq!(posts.load(Ordering::SeqCst),3,"An empty worker session can be recreated before any prompt was attempted");
        assert!(!unsent.agent.as_ref().unwrap().prompt_attempted,"Session recovery must not submit the worker prompt");
        assert_eq!(unsent.agent.as_ref().unwrap().recovery,Some(factory_protocol::AgentRecoveryAction::RestoreSession));
        server.abort();
        return;
    }
    let before=serde_json::to_value(&record.command.agent_progress).unwrap();
    let registration = args.opencode_registration.as_ref().unwrap();
    let credentials = std::fs::read(registration).unwrap();
    std::fs::write(registration, br#"{"url":"http://127.0.0.1:0","password":"test"}"#).unwrap();
    let error = step(&journal, &mut record, &args, None).await.unwrap_err();
    assert!(error.downcast_ref::<factory_opencode::ObservationReadFailed>().is_some());
    assert_eq!(serde_json::to_value(&record.command.agent_progress).unwrap(), before);
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    std::fs::write(registration, credentials).unwrap();
    // An incompatible API is a concrete upgrade failure, not a transient read
    // outage. Keep the retained execution intact and never try another API.
    mode.store(12,Ordering::SeqCst);
    let incompatible_execution=serde_json::to_value(&record.agent).unwrap();
    let incompatible=step(&journal,&mut record,&args,None).await.unwrap();
    assert_eq!(incompatible.phase,AgentPhase::Failed);
    assert!(incompatible.summary.contains("9.0.0") && incompatible.summary.contains("aktualisieren")
        && incompatible.summary.contains(factory_opencode::distribution::VERSION));
    assert_eq!(serde_json::to_value(&record.agent).unwrap(),incompatible_execution);
    assert_eq!(serde_json::to_value(&record.command.agent_progress).unwrap(),before);
    assert_eq!(posts.load(Ordering::SeqCst),0,"Version rejection must not send a prompt or reconstruct a session");
    for failed_health in [11,13].into_iter().chain((!automatic_model).then_some(14)) {
        mode.store(failed_health,Ordering::SeqCst);
        let error = step(&journal, &mut record, &args, None).await.unwrap_err();
        assert!(error.downcast_ref::<factory_opencode::ObservationReadFailed>().is_some(),
            "The polling loop must recognize the observation failure without restarting the runner");
        assert_eq!(serde_json::to_value(&record.command.agent_progress).unwrap(),before);
        let restored=journal.receive(record.command.clone()).unwrap();
        assert_eq!(serde_json::to_value(&restored.command.agent_progress).unwrap(),before);
        assert_eq!(posts.load(Ordering::SeqCst),0,"Failed health reads cannot trigger any external write");
    }
    if !automatic_model {
        mode.store(15, Ordering::SeqCst);
        assert_eq!(step(&journal, &mut record, &args, None).await.unwrap().phase,
            AgentPhase::Running, "The same native session is observed again automatically after recovery");
        assert_eq!(posts.load(Ordering::SeqCst), 0, "Recovery must not replay the prompt");
    }
    if !automatic_model {
        let mut managed = args.clone();
        managed.managed_opencode = Some(dir.path().join("managed.json"));
        for native_mode in [46, 47] {
            mode.store(native_mode, Ordering::SeqCst);
            assert_eq!(step(&journal, &mut record, &managed, None).await.unwrap().phase,
                AgentPhase::Finalizing, "An active native claim fences replacement even without a session projection");
        }
        mode.store(48, Ordering::SeqCst);
        assert!(step(&journal, &mut record, &managed, None).await.is_err(),
            "Unreadable recovery claims never authorize replacement");
        assert_eq!(posts.load(Ordering::SeqCst), 0);
    }
    mode.store(0,Ordering::SeqCst);
    for _ in 0..3 {
        let missing = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(missing.phase, if automatic_model { AgentPhase::Unknown } else { AgentPhase::Failed });
        if !automatic_model {
            assert_eq!(missing.summary, WORKER_SESSION_LOST);
            assert!(record.agent.as_ref().unwrap().prompt_attempted);
            assert!(record.agent.as_ref().unwrap().session_attempted);
            journal.save(&record).unwrap();
            record = journal.receive(record.command.clone()).unwrap();
            assert_eq!(posts.load(Ordering::SeqCst), 0,
                "Repeated missing-session observations never create or resend a worker");
        }
    }
    mode.store(1, Ordering::SeqCst);
    assert_eq!(
        step(&journal, &mut record, &args, None).await.unwrap().phase,
        AgentPhase::Unknown
    );
    mode.store(3, Ordering::SeqCst);
    assert_eq!(
        step(&journal, &mut record, &args, None).await.unwrap().phase,
        AgentPhase::Unknown
    );
    mode.store(4, Ordering::SeqCst);
    assert_eq!(
        step(&journal, &mut record, &args, None).await.unwrap().phase,
        if automatic_model { AgentPhase::Unknown } else { AgentPhase::Finalizing }
    );
    if !automatic_model {
        record.agent.as_mut().unwrap().idle_without_result_since_ms = Some(1);
        let stopped = step(&journal, &mut record, &args, None).await.unwrap();
        assert_eq!(stopped.phase, AgentPhase::Failed);
        assert!(stopped.summary.contains("worktree retained"));
        assert_eq!(posts.load(Ordering::SeqCst), 0);

        mode.store(9, Ordering::SeqCst);
        assert_eq!(step(&journal, &mut record, &args, None).await.unwrap().phase, AgentPhase::WaitingInput);
        assert_eq!(record.question_snapshot.as_ref().unwrap().len(), 1);
        journal.save(&record).unwrap();
        let mut restored = journal.receive(record.command.clone()).unwrap();
        mode.store(4, Ordering::SeqCst); // OpenCode restarted; its native form waiter is gone.
        for _ in 0..3 {
            restored.agent.as_mut().unwrap().idle_without_result_since_ms = Some(1);
            assert_eq!(step(&journal, &mut restored, &args, None).await.unwrap().phase, AgentPhase::WaitingInput,
                "A durable question never expires into a failed/stopped turn");
            assert_eq!(restored.question_snapshot.as_ref().unwrap().len(), 1);
            assert!(restored.agent.as_ref().unwrap().idle_without_result_since_ms.is_none());
        }
        assert_eq!(posts.load(Ordering::SeqCst), 0, "Waiting must not invent an answer or repost a prompt");
        mode.store(10, Ordering::SeqCst); // Explicit native answer settles the durable question.
        assert_eq!(step(&journal, &mut restored, &args, None).await.unwrap().phase, AgentPhase::Succeeded);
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
        server.abort();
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
    assert_eq!(posts.load(Ordering::SeqCst), 0,"An idle session does not need another interrupt");
    let command = record.command.clone();
    drop(journal);
    let journal = Journal::open(args.journal.as_ref().unwrap(), &args.server, runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    assert_eq!(record.excerpt, Some(excerpt));
    let original=record.command.agent_spec.as_ref().unwrap().role.clone();
    record.command.agent_spec.as_mut().unwrap().role=factory_protocol::directs::ROLE.into();
    for (state,expected) in [(2,PauseState::SessionInterrupted),(7,PauseState::InterruptUnverified),
        (8,PauseState::SessionInterrupted)] {
        mode.store(state,Ordering::SeqCst);
        assert_eq!(pause(&journal,&mut record,&args).await.unwrap().0,expected);
    }
    record.command.agent_spec.as_mut().unwrap().role=original;
    mode.store(2,Ordering::SeqCst);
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
    record.agent.as_mut().unwrap().input_prompt=Some(format!("{}\nFactory handoff instructions",
        record.command.agent_spec.as_ref().unwrap().prompt));
    mode.store(36,Ordering::SeqCst);
    assert_eq!(pause(&journal,&mut record,&args).await.unwrap().0,PauseState::SessionInterrupted,
        "Pause reconciliation must compare the exact journalled handoff/file-enriched prompt");
    assert_eq!(posts.load(Ordering::SeqCst),1,"Reconciliation never sends another interrupt");
    let mut managed=args.clone();
    managed.managed_opencode=Some(dir.path().join("managed.json"));
    for missing in [46,47,48] {
        mode.store(missing,Ordering::SeqCst);
        assert!(pause(&journal,&mut record,&managed).await.is_err(),
            "Missing sessions must not settle a stop while execution/recovery remains active or unreadable");
    }
    mode.store(45,Ordering::SeqCst);
    for _ in 0..2 {
        let stopped=pause(&journal,&mut record,&managed).await.unwrap();
        assert_eq!(stopped.0,PauseState::SessionInterrupted);
        assert!(stopped.1.contains("nicht mehr vorhanden"));
        assert!(!stopped.2,"Missing sessions must not trigger compaction or transcript reads");
    }
    assert_eq!(posts.load(Ordering::SeqCst),1,"An absent idle session never triggers a write or prompt replay");
    record.agent.as_mut().unwrap().prompt_attempted = false;
    assert_eq!(
        pause(&journal, &mut record, &args).await.unwrap().0,
        PauseState::HeldBeforeExecution
    );
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    server.abort();
}
